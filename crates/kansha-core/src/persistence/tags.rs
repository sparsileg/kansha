//! Tag repository (TAG-010 … TAG-030).

use rusqlite::{Connection, OptionalExtension, Row, named_params};

use super::Tx;
use super::accounts::{in_use_or, taken_or};
use super::audit::{self, AuditAction, AuditEntity};
use super::{ledger, reports};
use crate::categories::{MergeRecord, Merged, Tag, TagFields, TagId, Usage};
use crate::error::{Error, Result};
use crate::reports::FilterList;

const COLUMNS: &str = "id, name, hidden, created_at";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Tag> {
    Ok(Tag {
        id: r.get("id")?,
        fields: TagFields {
            name: r.get("name")?,
            hidden: r.get("hidden")?,
        },
        created_at: r.get("created_at")?,
    })
}

fn validate(f: &TagFields) -> Result<()> {
    if f.name.trim().is_empty() {
        return Err(Error::Invalid("tag name is required".into()));
    }
    Ok(())
}

/// Create a tag.
pub fn insert(tx: &Tx<'_>, f: &TagFields) -> Result<Tag> {
    validate(f)?;
    tx.conn()
        .execute(
            "INSERT INTO tag (name, hidden, created_at) VALUES (:name, :hidden, :created_at)",
            named_params! {
                ":name": f.name.trim(),
                ":hidden": f.hidden,
                ":created_at": tx.now(),
            },
        )
        .map_err(|e| taken_or(e, "tag", &f.name))?;
    let tag = get(tx.conn(), TagId(tx.conn().last_insert_rowid()))?;
    audit::record::<(), _>(
        tx,
        AuditEntity::Tag,
        tag.id.0,
        AuditAction::Create,
        None,
        Some(&tag),
    )?;
    Ok(tag)
}

/// One tag by ID.
pub fn get(conn: &Connection, id: TagId) -> Result<Tag> {
    let sql = format!("SELECT {COLUMNS} FROM tag WHERE id = ?1");
    conn.prepare_cached(&sql)?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound {
            entity: "tag",
            id: id.0,
        })
}

/// All tags by name.
pub fn list(conn: &Connection) -> Result<Vec<Tag>> {
    let sql = format!("SELECT {COLUMNS} FROM tag ORDER BY name, id");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Rename or hide a tag (TAG-020).
pub fn update(tx: &Tx<'_>, id: TagId, f: &TagFields) -> Result<Tag> {
    validate(f)?;
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute(
            "UPDATE tag SET name = ?2, hidden = ?3 WHERE id = ?1",
            rusqlite::params![id, f.name.trim(), f.hidden],
        )
        .map_err(|e| taken_or(e, "tag", &f.name))?;
    let after = get(tx.conn(), id)?;
    if after != before {
        audit::record(
            tx,
            AuditEntity::Tag,
            id.0,
            AuditAction::Update,
            Some(&before),
            Some(&after),
        )?;
    }
    Ok(after)
}

/// Delete a tag no posting, schedule line, or payee uses.
/// Each tag's uses (TAG-020): transactions with a line carrying it, once
/// each however many lines, and schedules with a line carrying it.
/// Tags nothing uses are left out.
pub fn usage(conn: &Connection) -> Result<Vec<Usage>> {
    super::payees::usage_counts(
        conn,
        "SELECT id, SUM(n) FROM (
             SELECT pt.tag_id AS id, COUNT(DISTINCT p.txn_id) AS n
               FROM posting_tag pt JOIN posting p ON p.id = pt.posting_id
              GROUP BY pt.tag_id
             UNION ALL
             SELECT tag_id, COUNT(DISTINCT schedule_id) FROM schedule_line
              WHERE tag_id IS NOT NULL GROUP BY tag_id)
         GROUP BY id ORDER BY id",
    )
}

pub fn delete(tx: &Tx<'_>, id: TagId) -> Result<()> {
    let before = get(tx.conn(), id)?;
    // A payee's memorized default doesn't keep a tag alive.
    super::payees::forget_default(tx, None, Some(id))?;
    tx.conn()
        .execute("DELETE FROM tag WHERE id = ?1", [id])
        .map_err(|e| in_use_or(e.into(), "tag", &before.fields.name))?;
    reports::saved_replace_id(tx, FilterList::Tags, id.0, None)?;
    super::spending::replace_id(tx, FilterList::Tags, id.0, None)?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::Tag,
        id.0,
        AuditAction::Delete,
        Some(&before),
        None,
    )?;
    Ok(())
}

/// Merge `source` into `target` (TAG-020): tagged postings, schedule
/// lines, payee defaults, spending cards, and saved report filters move to `target`;
/// `source` is deleted. A posting that had both keeps one.
pub fn merge(tx: &Tx<'_>, source: TagId, target: TagId) -> Result<Merged> {
    let conn = tx.conn();
    if source == target {
        return Err(Error::Invalid("a tag cannot be merged into itself".into()));
    }
    let src = get(conn, source)?;
    get(conn, target)?;
    // Which records move, before they do.
    let ids = |sql: &str| audit::ids(conn, sql, source.0);
    let mut record = MergeRecord {
        payee_ids: ids("SELECT id FROM payee WHERE default_tag_id = ?1 ORDER BY id")?,
        schedule_ids: ids(
            "SELECT DISTINCT schedule_id FROM schedule_line WHERE tag_id = ?1 ORDER BY 1",
        )?,
        ..MergeRecord::default()
    };
    let postings = ledger::audited_merge(
        tx,
        "SELECT DISTINCT p.txn_id FROM posting_tag pt JOIN posting p ON p.id = pt.posting_id
         WHERE pt.tag_id = ?1",
        source.0,
        || {
            let n = conn.execute(
                "INSERT OR IGNORE INTO posting_tag (posting_id, tag_id)
                 SELECT posting_id, ?2 FROM posting_tag WHERE tag_id = ?1",
                [source, target],
            )?;
            conn.execute("DELETE FROM posting_tag WHERE tag_id = ?1", [source])?;
            Ok(n)
        },
    )?;
    let moved = Merged {
        into: target.0,
        postings,
        schedule_lines: conn.execute(
            "UPDATE schedule_line SET tag_id = ?2 WHERE tag_id = ?1",
            [source, target],
        )?,
        payee_defaults: conn.execute(
            "UPDATE payee SET default_tag_id = ?2 WHERE default_tag_id = ?1",
            [source, target],
        )?,
        ..Merged::default()
    };
    record.moved = moved;
    conn.execute("DELETE FROM tag WHERE id = ?1", [source])?;
    reports::saved_replace_id(tx, FilterList::Tags, source.0, Some(target.0))?;
    super::spending::replace_id(tx, FilterList::Tags, source.0, Some(target.0))?;
    audit::record(
        tx,
        AuditEntity::Tag,
        source.0,
        AuditAction::Merge,
        Some(&src),
        Some(&record),
    )?;
    Ok(record.moved)
}
