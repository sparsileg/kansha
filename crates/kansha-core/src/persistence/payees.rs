//! Payee repository (PAY-010 … PAY-030).

use rusqlite::{Connection, OptionalExtension, Row, named_params};

use super::Tx;
use super::accounts::{in_use_or, taken_or};
use super::audit::{self, AuditAction, AuditEntity};
use super::{ledger, payee_rules, reports};
use crate::categories::{
    CategoryId, MergeRecord, Merged, Payee, PayeeFields, PayeeId, TagId, Usage,
};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::reports::FilterList;

const COLUMNS: &str = "id, name, default_category_id, default_tag_id, default_memo, \
                       default_amount, hidden, created_at";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Payee> {
    Ok(Payee {
        id: r.get("id")?,
        fields: PayeeFields {
            name: r.get("name")?,
            default_category: r.get("default_category_id")?,
            default_tag: r.get("default_tag_id")?,
            default_memo: r.get("default_memo")?,
            default_amount: r.get("default_amount")?,
            hidden: r.get("hidden")?,
        },
        created_at: r.get("created_at")?,
    })
}

/// A payee's last use: its newest normal, non-investment transaction.
const LAST_TXN: &str = "SELECT t.id FROM txn t
     WHERE t.payee_id = payee.id AND t.status = 'normal'
       AND NOT EXISTS (SELECT 1 FROM posting s
                       WHERE s.txn_id = t.id AND s.security_id IS NOT NULL)
     ORDER BY t.txn_date DESC, t.id DESC LIMIT 1";

/// A read of payees for the UI and QuickFill: a memorized payee (one with
/// stored defaults) shows the category, tag, memo, and amount of its last
/// use, not the first-use values stored when it was memorized (PAY-020).
/// The category is the last use's when that was one category taking the
/// whole amount, else none (a split or a transfer). A payee with no usable
/// transaction keeps its stored defaults. `x` is worked out once
/// (MATERIALIZED): merged into the outer query, SQLite looked each last
/// use up again at every place it is used (NFR-050).
fn last_use_select(filter: &str, tail: &str) -> String {
    format!(
        "WITH x AS MATERIALIZED (
             SELECT payee.*,
                    (default_category_id IS NOT NULL OR default_tag_id IS NOT NULL
                     OR default_memo <> '' OR default_amount IS NOT NULL) AS memorized,
                    ({LAST_TXN}) AS last_id
             FROM payee {filter})
         SELECT id, name, hidden, created_at,
            CASE WHEN last_id IS NULL OR NOT memorized THEN default_category_id
                 WHEN (SELECT count(*) FROM posting WHERE txn_id = last_id) = 2
                 THEN (SELECT category_id FROM posting
                       WHERE txn_id = last_id AND category_id IS NOT NULL) END
                AS default_category_id,
            CASE WHEN last_id IS NULL OR NOT memorized THEN default_tag_id
                 ELSE (SELECT pt.tag_id FROM posting p
                       JOIN posting_tag pt ON pt.posting_id = p.id
                       WHERE p.txn_id = last_id AND p.account_id IS NOT NULL
                       ORDER BY p.line_no, pt.tag_id LIMIT 1) END AS default_tag_id,
            CASE WHEN last_id IS NULL OR NOT memorized THEN default_memo
                 ELSE (SELECT memo FROM txn WHERE id = last_id) END AS default_memo,
            CASE WHEN last_id IS NULL OR NOT memorized THEN default_amount
                 ELSE (SELECT amount FROM posting
                       WHERE txn_id = last_id AND account_id IS NOT NULL
                       ORDER BY line_no LIMIT 1) END AS default_amount
         FROM x
         {tail}"
    )
}

fn validate(f: &PayeeFields) -> Result<()> {
    if f.name.trim().is_empty() {
        return Err(Error::Invalid("payee name is required".into()));
    }
    Ok(())
}

/// Create a payee.
pub fn insert(tx: &Tx<'_>, f: &PayeeFields) -> Result<Payee> {
    validate(f)?;
    tx.conn()
        .execute(
            "INSERT INTO payee (name, default_category_id, default_tag_id, default_memo,
             default_amount, hidden, created_at)
         VALUES (:name, :cat, :tag, :memo, :amount, :hidden, :created_at)",
            named_params! {
                ":name": f.name.trim(),
                ":cat": f.default_category,
                ":tag": f.default_tag,
                ":memo": f.default_memo,
                ":amount": f.default_amount,
                ":hidden": f.hidden,
                ":created_at": tx.now(),
            },
        )
        .map_err(|e| taken_or(e, "payee", &f.name))?;
    let payee = get(tx.conn(), PayeeId(tx.conn().last_insert_rowid()))?;
    audit::record::<(), _>(
        tx,
        AuditEntity::Payee,
        payee.id.0,
        AuditAction::Create,
        None,
        Some(&payee),
    )?;
    Ok(payee)
}

/// One payee by ID.
pub fn get(conn: &Connection, id: PayeeId) -> Result<Payee> {
    let sql = format!("SELECT {COLUMNS} FROM payee WHERE id = ?1");
    conn.prepare_cached(&sql)?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound {
            entity: "payee",
            id: id.0,
        })
}

/// A payee by name, ignoring case (register QuickFill, PAY-020).
pub fn find_by_name(conn: &Connection, name: &str) -> Result<Option<Payee>> {
    let sql = format!("SELECT {COLUMNS} FROM payee WHERE name = ?1");
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([name.trim()], from_row)
        .optional()?)
}

/// All payees by name, memorized ones with their last use's values.
pub fn list(conn: &Connection) -> Result<Vec<Payee>> {
    let sql = last_use_select("", "ORDER BY name, id");
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Replace a payee's fields (rename, memorized defaults, hide).
pub fn update(tx: &Tx<'_>, id: PayeeId, f: &PayeeFields) -> Result<Payee> {
    validate(f)?;
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute(
            "UPDATE payee SET name = :name, default_category_id = :cat, default_tag_id = :tag,
             default_memo = :memo, default_amount = :amount, hidden = :hidden
         WHERE id = :id",
            named_params! {
                ":id": id,
                ":name": f.name.trim(),
                ":cat": f.default_category,
                ":tag": f.default_tag,
                ":memo": f.default_memo,
                ":amount": f.default_amount,
                ":hidden": f.hidden,
            },
        )
        .map_err(|e| taken_or(e, "payee", &f.name))?;
    let after = get(tx.conn(), id)?;
    if after != before {
        audit::record(
            tx,
            AuditEntity::Payee,
            id.0,
            AuditAction::Update,
            Some(&before),
            Some(&after),
        )?;
    }
    Ok(after)
}

/// Delete a payee no transaction or schedule uses.
pub fn delete(tx: &Tx<'_>, id: PayeeId) -> Result<()> {
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute("DELETE FROM payee WHERE id = ?1", [id])
        .map_err(|e| in_use_or(e.into(), "payee", &before.fields.name))?;
    reports::saved_replace_id(tx, FilterList::Payees, id.0, None)?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::Payee,
        id.0,
        AuditAction::Delete,
        Some(&before),
        None,
    )?;
    Ok(())
}

/// Each payee's uses: transactions, schedules, loans it lends (PAY-025),
/// and renaming rules that give it (#110). Payees nothing uses are left
/// out.
pub fn usage(conn: &Connection) -> Result<Vec<Usage>> {
    usage_counts(
        conn,
        "SELECT id, SUM(n) FROM (
             SELECT payee_id AS id, COUNT(*) AS n FROM txn
              WHERE payee_id IS NOT NULL GROUP BY payee_id
             UNION ALL
             SELECT payee_id, COUNT(*) FROM schedule
              WHERE payee_id IS NOT NULL GROUP BY payee_id
             UNION ALL
             SELECT lender_id, COUNT(*) FROM loan
              WHERE lender_id IS NOT NULL GROUP BY lender_id
             UNION ALL
             SELECT payee_id, COUNT(*) FROM payee_rule GROUP BY payee_id)
         GROUP BY id ORDER BY id",
    )
}

/// Rows of `(id, count)` from `sql` as [`Usage`].
pub(super) fn usage_counts(conn: &Connection, sql: &str) -> Result<Vec<Usage>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(Usage {
            id: r.get(0)?,
            used: u32::try_from(r.get::<_, i64>(1)?).unwrap_or(u32::MAX),
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Payees no transaction, schedule, loan, or renaming rule uses, hidden
/// ones too, by name (Edit > Data Cleanup, PAY-035).
pub fn unused(conn: &Connection) -> Result<Vec<Payee>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM payee
         WHERE NOT EXISTS (SELECT 1 FROM txn t WHERE t.payee_id = payee.id)
           AND NOT EXISTS (SELECT 1 FROM schedule s WHERE s.payee_id = payee.id)
           AND NOT EXISTS (SELECT 1 FROM loan l WHERE l.lender_id = payee.id)
           AND NOT EXISTS (SELECT 1 FROM payee_rule r WHERE r.payee_id = payee.id)
         ORDER BY name COLLATE NOCASE, id"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Delete every [`unused`] payee in one write, each audited and dropped
/// from saved report filters as [`delete`] does (PAY-035). Returns how
/// many were deleted.
pub fn delete_unused(tx: &Tx<'_>) -> Result<usize> {
    let gone = unused(tx.conn())?;
    for p in &gone {
        delete(tx, p.id)?;
    }
    Ok(gone.len())
}

/// Drop `category` (or `tag`) from every payee's memorized defaults,
/// with an audit entry on each payee changed. Called before deleting the
/// category or tag; a refused delete rolls this back with it.
pub(super) fn forget_default(
    tx: &Tx<'_>,
    category: Option<CategoryId>,
    tag: Option<TagId>,
) -> Result<()> {
    let ids: Vec<PayeeId> = tx
        .conn()
        .prepare_cached(
            "SELECT id FROM payee WHERE default_category_id = ?1 OR default_tag_id = ?2
             ORDER BY id",
        )?
        .query_map(rusqlite::params![category, tag], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    for id in ids {
        let mut f = get(tx.conn(), id)?.fields;
        if category.is_some() && f.default_category == category {
            f.default_category = None;
        }
        if tag.is_some() && f.default_tag == tag {
            f.default_tag = None;
        }
        update(tx, id, &f)?;
    }
    Ok(())
}

/// The payee with this name (ignoring case), created if new (PAY-010:
/// the payee list builds from entered transactions).
pub fn find_or_insert(tx: &Tx<'_>, name: &str) -> Result<Payee> {
    match find_by_name(tx.conn(), name)? {
        Some(p) => Ok(p),
        None => insert(tx, &PayeeFields::new(name)),
    }
}

/// The payee typed as `name`, made if new, its name as the setting wants
/// it (REG-110); `None` for a blank name. Every place a payee is typed
/// goes through here.
pub fn find_or_make(tx: &Tx<'_>, name: &str) -> Result<Option<Payee>> {
    if name.trim().is_empty() {
        return Ok(None);
    }
    let name = crate::settings::tidy_name(tx.conn(), name)?;
    find_or_insert(tx, &name).map(Some)
}

/// Merge `source` into `target` (PAY-030): transactions, schedules,
/// renaming rules (#110), and saved report filters move to `target`;
/// `source` is deleted.
pub fn merge(tx: &Tx<'_>, source: PayeeId, target: PayeeId) -> Result<Merged> {
    let conn = tx.conn();
    if source == target {
        return Err(Error::Invalid(
            "a payee cannot be merged into itself".into(),
        ));
    }
    let src = get(conn, source)?;
    get(conn, target)?;
    // Which records move, before they do.
    let ids = |sql: &str| audit::ids(conn, sql, source.0);
    let mut record = MergeRecord {
        schedule_ids: ids("SELECT id FROM schedule WHERE payee_id = ?1 ORDER BY id")?,
        loan_ids: ids("SELECT account_id FROM loan WHERE lender_id = ?1 ORDER BY 1")?,
        ..MergeRecord::default()
    };
    let moved = ledger::audited_merge(
        tx,
        "SELECT id FROM txn WHERE payee_id = ?1",
        source.0,
        || {
            Ok(Merged {
                into: target.0,
                txns: conn.execute(
                    "UPDATE txn SET payee_id = ?2 WHERE payee_id = ?1",
                    [source, target],
                )?,
                schedules: conn.execute(
                    "UPDATE schedule SET payee_id = ?2 WHERE payee_id = ?1",
                    [source, target],
                )? + conn.execute(
                    "UPDATE loan SET lender_id = ?2 WHERE lender_id = ?1",
                    [source, target],
                )?,
                ..Merged::default()
            })
        },
    )?;
    payee_rules::move_payee(tx, source, target)?;
    record.moved = moved;
    conn.execute("DELETE FROM payee WHERE id = ?1", [source])?;
    reports::saved_replace_id(tx, FilterList::Payees, source.0, Some(target.0))?;
    audit::record(
        tx,
        AuditEntity::Payee,
        source.0,
        AuditAction::Merge,
        Some(&src),
        Some(&record),
    )?;
    Ok(record.moved)
}

/// Visible payees whose name starts with `prefix`, ignoring case, by name
/// (register payee completion, PAY-020). An empty prefix lists the first
/// `limit`. Only payees a transaction, schedule, or loan uses are offered:
/// one Find/Replace moved every transaction off is not. With `since`, a
/// payee used only by transactions must be used or added on or after that
/// date (REG-120).
pub fn search(
    conn: &Connection,
    prefix: &str,
    limit: i64,
    since: Option<Date>,
) -> Result<Vec<Payee>> {
    let sql = last_use_select(
        "WHERE hidden = 0 AND substr(name, 1, length(?1)) = ?1 COLLATE NOCASE
           AND (EXISTS (SELECT 1 FROM schedule s WHERE s.payee_id = payee.id)
                OR EXISTS (SELECT 1 FROM loan l WHERE l.lender_id = payee.id)
                OR (EXISTS (SELECT 1 FROM txn t WHERE t.payee_id = payee.id)
                    AND (?3 IS NULL OR substr(created_at, 1, 10) >= ?3
                         OR EXISTS (SELECT 1 FROM txn t
                                    WHERE t.payee_id = payee.id AND t.txn_date >= ?3))))",
        "ORDER BY name COLLATE NOCASE, id LIMIT ?2",
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(
        rusqlite::params![prefix.trim_start(), limit, since],
        from_row,
    )?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}
