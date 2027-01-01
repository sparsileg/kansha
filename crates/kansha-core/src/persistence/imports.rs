//! Import batches (MIG-040, MIG-080, MIG-170). A batch is staged before
//! its rows are written, so every row can carry the batch's ID (origin
//! `Import`), then marked committed in the same transaction as the rows.
//! A QIF import stages its batch inside that same transaction
//! ([`super::Db::write_import`]), so a failed one leaves nothing behind.

use std::collections::{BTreeSet, HashMap};

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::Tx;
use super::audit::{self, AuditAction, AuditEntity};
use crate::date::Timestamp;
use crate::error::{Error, Result};
use crate::ledger::TxnId;
use crate::text_enum::text_enum;

text_enum! {
    /// Source file format of an import.
    pub enum ImportFormat {
        Qif = "qif",
        Qxf = "qxf",
        Csv = "csv",
        Ofx = "ofx",
        Qfx = "qfx",
    }
}

text_enum! {
    pub enum BatchStatus {
        Staged = "staged",
        Committed = "committed",
        RolledBack = "rolled_back",
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ImportBatch {
    pub id: i64,
    pub source_file: String,
    pub format: ImportFormat,
    pub status: BatchStatus,
    pub created_at: Timestamp,
    pub committed_at: Option<Timestamp>,
    pub rolled_back_at: Option<Timestamp>,
    /// SHA-256 of the file, hex.
    pub source_sha256: Option<String>,
    /// The file's copy in the import archive (MIG-170): a name in the
    /// book's archive folder.
    pub archive_path: Option<String>,
    /// Transactions it created that still exist; for a card download
    /// (MIG-207), those approved from its entries.
    pub txns: i64,
    /// A card download's entries still waiting in the review list.
    pub in_review: i64,
    /// A card download's rows matched to register entries typed by hand
    /// (#107).
    pub matched: i64,
    /// A card download (MIG-207), its rows sent to the review list; a
    /// Vanguard QFX (MIG-208) shares its format but not this.
    pub card: bool,
    /// Committed, and no import committed after it that touches the same
    /// accounts is still in place (MIG-080).
    pub can_roll_back: bool,
    /// The newest such import, when there is one: roll that back first.
    pub blocked_by: Option<RollbackBlocker>,
}

/// A newer import still in place that shares accounts (or a download's
/// account id) with an older one, so the older cannot be rolled back
/// under it (MIG-080).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RollbackBlocker {
    pub batch: i64,
    pub source_file: String,
    pub committed_at: Option<Timestamp>,
    /// An account both imported into; `None` when they share only a
    /// download's account id, or the newer one wrote nothing traceable.
    pub account: Option<String>,
}

/// A batch to stage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBatch {
    pub source_file: String,
    pub format: ImportFormat,
    pub sha256: Option<String>,
    pub archive_path: Option<String>,
}

const SELECT: &str = "SELECT b.id, b.source_file, b.format, b.status, b.created_at,
        b.committed_at, b.rolled_back_at, b.source_sha256, b.archive_path,
        (SELECT count(*) FROM txn t WHERE t.import_batch_id = b.id)
            + (SELECT count(*) FROM pending_entry e JOIN entry_file f ON f.id = e.file_id
               WHERE f.import_batch_id = b.id AND e.txn_id IS NOT NULL
                 AND e.match_cleared IS NULL),
        b.status = 'committed',
        (SELECT count(*) FROM pending_entry e JOIN entry_file f ON f.id = e.file_id
         WHERE f.import_batch_id = b.id AND e.status = 'pending'),
        (SELECT count(*) FROM pending_entry e JOIN entry_file f ON f.id = e.file_id
         WHERE f.import_batch_id = b.id AND e.match_cleared IS NOT NULL),
        EXISTS (SELECT 1 FROM entry_file f WHERE f.import_batch_id = b.id)
     FROM import_batch b";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ImportBatch> {
    Ok(ImportBatch {
        id: r.get(0)?,
        source_file: r.get(1)?,
        format: r.get(2)?,
        status: r.get(3)?,
        created_at: r.get(4)?,
        committed_at: r.get(5)?,
        rolled_back_at: r.get(6)?,
        source_sha256: r.get(7)?,
        archive_path: r.get(8)?,
        txns: r.get(9)?,
        // Committed for now; [`with_blockers`] settles it.
        can_roll_back: r.get(10)?,
        in_review: r.get(11)?,
        matched: r.get(12)?,
        card: r.get(13)?,
        blocked_by: None,
    })
}

/// The batch as stored, `can_roll_back` meaning only "committed".
fn stored(conn: &Connection, id: i64) -> Result<ImportBatch> {
    conn.prepare_cached(&format!("{SELECT} WHERE b.id = ?1"))?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound {
            entity: "import_batch",
            id,
        })
}

/// The batch for its audit copies: rollback state left out, since it
/// depends on other batches.
fn fetch(conn: &Connection, id: i64) -> Result<ImportBatch> {
    Ok(ImportBatch {
        can_roll_back: false,
        ..stored(conn, id)?
    })
}

pub fn get(conn: &Connection, id: i64) -> Result<ImportBatch> {
    with_blockers(conn, vec![stored(conn, id)?])?
        .pop()
        .ok_or(Error::NotFound {
            entity: "import_batch",
            id,
        })
}

/// Every batch, newest first.
pub fn list(conn: &Connection) -> Result<Vec<ImportBatch>> {
    let mut stmt = conn.prepare_cached(&format!("{SELECT} ORDER BY b.id DESC"))?;
    let rows = stmt.query_map([], from_row)?;
    with_blockers(conn, rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// The latest committed batch of a file with this SHA-256.
pub fn find_committed_by_sha(conn: &Connection, sha256: &str) -> Result<Option<ImportBatch>> {
    let b = conn
        .prepare_cached(&format!(
            "{SELECT} WHERE b.source_sha256 = ?1 AND b.status = 'committed' ORDER BY b.id DESC LIMIT 1"
        ))?
        .query_row([sha256], from_row)
        .optional()?;
    Ok(with_blockers(conn, b.into_iter().collect())?.pop())
}

/// What each committed batch touches (MIG-080): `a:<id>` for an account
/// it imported into, created, or changed an entry in (both sides of a
/// transfer, an investment account's cash and holdings), `k:<key>` for a
/// download's account id whose rows it recorded (a card's without the
/// bank, which an OFX may leave out, #118). A later import's
/// duplicate checks rest on what an earlier one left in the same
/// accounts, so only batches that share one depend on each other.
fn touched(conn: &Connection) -> Result<HashMap<i64, BTreeSet<String>>> {
    let mut stmt = conn.prepare_cached(
        "WITH b AS (SELECT id FROM import_batch WHERE status = 'committed'),
              cf AS (SELECT f.import_batch_id AS batch, e.ofx_key, e.match_account_id,
                            e.account_name, e.txn_id
                     FROM pending_entry e JOIN entry_file f ON f.id = e.file_id
                     WHERE f.import_batch_id IN b)
         SELECT t.import_batch_id, 'a:' || p.account_id
             FROM txn t JOIN posting p ON p.txn_id = t.id
             WHERE t.import_batch_id IN b AND p.account_id IS NOT NULL
         UNION SELECT l.import_batch_id, 'a:' || p.account_id
             FROM audit_log l JOIN posting p ON p.txn_id = l.entity_id
             WHERE l.import_batch_id IN b AND l.entity = 'txn' AND l.action = 'update'
               AND p.account_id IS NOT NULL
         UNION SELECT import_batch_id, 'a:' || entity_id FROM audit_log
             WHERE import_batch_id IN b AND entity = 'account' AND action = 'create'
         UNION SELECT import_batch_id, 'k:' || ofx_key FROM import_fitid
             WHERE import_batch_id IN b
         UNION SELECT batch, 'k:' || substr(ofx_key, instr(ofx_key, '|') + 1) FROM cf
             WHERE ofx_key IS NOT NULL
         UNION SELECT batch, 'a:' || match_account_id FROM cf
             WHERE match_account_id IS NOT NULL
         UNION SELECT cf.batch, 'a:' || a.id FROM cf JOIN account a ON a.name = cf.account_name
         UNION SELECT cf.batch, 'a:' || p.account_id FROM cf JOIN posting p ON p.txn_id = cf.txn_id
             WHERE p.account_id IS NOT NULL",
    )?;
    let mut out: HashMap<i64, BTreeSet<String>> = HashMap::new();
    let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
    for row in rows {
        let (batch, what) = row?;
        out.entry(batch).or_default().insert(what);
    }
    Ok(out)
}

/// Settle `can_roll_back` and `blocked_by` (MIG-080): a committed batch
/// can be rolled back unless a newer committed one touches any of its
/// accounts; then the newest such one is named.
fn with_blockers(conn: &Connection, mut batches: Vec<ImportBatch>) -> Result<Vec<ImportBatch>> {
    if !batches.iter().any(|b| b.can_roll_back) {
        return Ok(batches);
    }
    let touched = touched(conn)?;
    let mut committed: Vec<(i64, String, Option<Timestamp>)> = conn
        .prepare_cached(
            "SELECT id, source_file, committed_at FROM import_batch WHERE status = 'committed'",
        )?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    committed.sort_by_key(|c| std::cmp::Reverse(c.0));
    let none = BTreeSet::new();
    for b in batches.iter_mut().filter(|b| b.can_roll_back) {
        let mine = touched.get(&b.id).unwrap_or(&none);
        // A newer batch that wrote nothing it can be traced by (every
        // row left out as already there) may rest on any older one.
        let newer = committed.iter().filter(|c| c.0 > b.id).find_map(|c| {
            let theirs = touched.get(&c.0).unwrap_or(&none);
            let shared: Vec<&String> = mine.intersection(theirs).collect();
            (theirs.is_empty() || !shared.is_empty()).then_some((c, shared))
        });
        let Some(((id, file, at), shared)) = newer else {
            continue;
        };
        let account = match shared.iter().find_map(|s| s.strip_prefix("a:")) {
            Some(a) => conn
                .prepare_cached("SELECT name FROM account WHERE id = ?1")?
                .query_row([a], |r| r.get(0))
                .optional()?,
            None => None,
        };
        b.can_roll_back = false;
        b.blocked_by = Some(RollbackBlocker {
            batch: *id,
            source_file: file.clone(),
            committed_at: *at,
            account,
        });
    }
    Ok(batches)
}

/// Insert a staged batch row; no audit entry (the caller records it once
/// the transaction's origin names the batch).
pub(super) fn insert_row(conn: &Connection, new: &NewBatch, now: Timestamp) -> Result<i64> {
    let name = new.source_file.trim();
    if name.is_empty() {
        return Err(Error::Invalid("an import needs its file name".into()));
    }
    conn.execute(
        "INSERT INTO import_batch (source_file, source_sha256, archive_path, format, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![name, new.sha256, new.archive_path, new.format, now],
    )?;
    Ok(conn.last_insert_rowid())
}

/// The audit entry for a batch just inserted.
pub(super) fn record_staged(tx: &Tx<'_>, id: i64) -> Result<ImportBatch> {
    let batch = fetch(tx.conn(), id)?;
    audit::record::<(), _>(
        tx,
        AuditEntity::ImportBatch,
        batch.id,
        AuditAction::Create,
        None,
        Some(&batch),
    )?;
    Ok(batch)
}

/// Stage a batch for `source_file`.
pub fn stage(tx: &Tx<'_>, source_file: &str, format: ImportFormat) -> Result<ImportBatch> {
    let new = NewBatch {
        source_file: source_file.to_string(),
        format,
        sha256: None,
        archive_path: None,
    };
    let id = insert_row(tx.conn(), &new, tx.now())?;
    record_staged(tx, id)
}

/// Mark a staged batch committed.
pub fn commit(tx: &Tx<'_>, id: i64) -> Result<ImportBatch> {
    let before = fetch(tx.conn(), id)?;
    if before.status != BatchStatus::Staged {
        return Err(Error::Invalid(format!(
            "import {id} is {}, not staged",
            before.status
        )));
    }
    tx.conn().execute(
        "UPDATE import_batch SET status = 'committed', committed_at = ?2 WHERE id = ?1",
        params![id, tx.now()],
    )?;
    let after = fetch(tx.conn(), id)?;
    audit::record(
        tx,
        AuditEntity::ImportBatch,
        id,
        AuditAction::Update,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}

/// Mark a committed batch rolled back (MIG-080), after its rows are gone.
pub fn mark_rolled_back(tx: &Tx<'_>, id: i64) -> Result<ImportBatch> {
    let before = fetch(tx.conn(), id)?;
    if before.status != BatchStatus::Committed {
        return Err(Error::Invalid(format!(
            "import {id} is {}; only a committed import can be rolled back",
            before.status
        )));
    }
    tx.conn().execute(
        "UPDATE import_batch SET status = 'rolled_back', rolled_back_at = ?2 WHERE id = ?1",
        params![id, tx.now()],
    )?;
    let after = fetch(tx.conn(), id)?;
    audit::record(
        tx,
        AuditEntity::ImportBatch,
        id,
        AuditAction::Rollback,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}

/// A batch's transactions, newest first (date, then entry order), with
/// whether each is an investment transaction.
pub fn txns_newest_first(conn: &Connection, id: i64) -> Result<Vec<(TxnId, bool)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, EXISTS (SELECT 1 FROM investment_txn i WHERE i.txn_id = t.id)
         FROM txn t WHERE t.import_batch_id = ?1
         ORDER BY t.txn_date DESC, t.id DESC",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One change to a transaction: its ID, and before and after (JSON).
pub type TxnChange = (TxnId, Option<String>, Option<String>);

/// Changes a batch made to transactions it did not create (#101), in
/// the order made.
pub fn txn_updates(conn: &Connection, id: i64) -> Result<Vec<TxnChange>> {
    let mut stmt = conn.prepare_cached(
        "SELECT entity_id, before_json, after_json FROM audit_log
         WHERE import_batch_id = ?1 AND entity = 'txn' AND action = 'update'
           AND entity_id NOT IN (SELECT entity_id FROM audit_log
               WHERE import_batch_id = ?1 AND entity = 'txn' AND action = 'create')
         ORDER BY id",
    )?;
    let rows = stmt.query_map([id], |r| Ok((TxnId(r.get(0)?), r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Postings of a batch's transactions reconciled in Kansha since (linked
/// to a reconciliation; imported reconciled status has no link).
pub fn reconciled_in_kansha(conn: &Connection, id: i64) -> Result<i64> {
    Ok(conn
        .prepare_cached(
            "SELECT count(*) FROM posting p JOIN txn t ON t.id = p.txn_id
             WHERE t.import_batch_id = ?1 AND p.reconciliation_id IS NOT NULL",
        )?
        .query_row([id], |r| r.get(0))?)
}

/// Accounts, categories, payees, tags, and securities a batch created,
/// newest first (so subcategories come before their parents).
pub fn created(conn: &Connection, id: i64) -> Result<Vec<(AuditEntity, i64)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT entity, entity_id FROM audit_log
         WHERE import_batch_id = ?1 AND action = 'create'
           AND entity IN ('account', 'category', 'payee', 'tag', 'security')
         ORDER BY id DESC",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Changes made by hand (not by an import, a rollback included) to a
/// batch's transactions since they were written (#113): its own, and a
/// card download's approved entries. Per transaction, oldest first: the
/// figures before the first such change and after the last.
pub fn hand_edits(conn: &Connection, id: i64) -> Result<Vec<TxnChange>> {
    let mut stmt = conn.prepare_cached(
        "WITH t AS (
             SELECT id FROM txn WHERE import_batch_id = ?1
             UNION SELECT e.txn_id FROM pending_entry e JOIN entry_file f ON f.id = e.file_id
                 WHERE f.import_batch_id = ?1 AND e.txn_id IS NOT NULL
                   AND e.match_cleared IS NULL),
         h AS (
             SELECT l.id, l.entity_id, l.before_json, l.after_json FROM audit_log l
             WHERE l.entity = 'txn' AND l.entity_id IN t AND l.action IN ('update', 'void')
               AND l.origin <> 'import'
               AND l.id > coalesce((SELECT max(c.id) FROM audit_log c
                   WHERE c.entity = 'txn' AND c.entity_id = l.entity_id
                     AND c.action = 'create'), 0))
         SELECT entity_id,
                (SELECT before_json FROM h f WHERE f.entity_id = h.entity_id ORDER BY f.id LIMIT 1),
                (SELECT after_json FROM h z WHERE z.entity_id = h.entity_id
                     ORDER BY z.id DESC LIMIT 1)
         FROM h GROUP BY entity_id ORDER BY entity_id",
    )?;
    let rows = stmt.query_map([id], |r| Ok((TxnId(r.get(0)?), r.get(1)?, r.get(2)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// A transaction as the rollback question lists it: date, payee (empty
/// when none), and its first account.
pub fn txn_label(conn: &Connection, id: TxnId) -> Result<(crate::date::Date, String, String)> {
    Ok(conn
        .prepare_cached(
            "SELECT t.txn_date, coalesce(py.name, ''),
                    coalesce((SELECT a.name FROM posting p JOIN account a ON a.id = p.account_id
                              WHERE p.txn_id = t.id ORDER BY p.line_no LIMIT 1), '')
             FROM txn t LEFT JOIN payee py ON py.id = t.payee_id WHERE t.id = ?1",
        )?
        .query_row([id.0], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?)
}
