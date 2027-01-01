//! FITIDs of investment downloads (MIG-208, #109): which rows of a QFX
//! or OFX download an import took, so a later download of the same days
//! leaves them out.

use std::collections::HashMap;

use rusqlite::{Connection, params};
use serde::Serialize;

use super::Tx;
use super::audit::{self, AuditAction, AuditEntity};
use crate::error::Result;
use crate::ledger::TxnId;

/// One row taken: its broker and account (`BROKERID|ACCTID`), its FITID,
/// and the register entry it went to.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
pub struct Taken {
    pub ofx_key: String,
    pub fitid: String,
    pub txn: Option<TxnId>,
}

/// The FITIDs among `wanted` that an import still in place took, each
/// with the register entry it went to (`None` once that was deleted).
pub fn recorded(
    conn: &Connection,
    wanted: &[(String, String)],
) -> Result<HashMap<(String, String), Option<TxnId>>> {
    let mut out = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT f.txn_id FROM import_fitid f
         JOIN import_batch b ON b.id = f.import_batch_id
         WHERE f.ofx_key = ?1 AND f.fitid = ?2 AND b.status = 'committed'
         ORDER BY f.txn_id IS NULL, f.id DESC
         LIMIT 1",
    )?;
    for (key, fitid) in wanted {
        if out.contains_key(&(key.clone(), fitid.clone())) {
            continue;
        }
        let mut rows = stmt.query(params![key, fitid])?;
        if let Some(r) = rows.next()? {
            let txn: Option<i64> = r.get(0)?;
            out.insert((key.clone(), fitid.clone()), txn.map(TxnId));
        }
    }
    Ok(out)
}

#[derive(Serialize)]
struct Fitids<'a> {
    fitids: &'a [Taken],
}

/// Keep the rows import `batch` took, with one audit entry on the batch.
pub fn record(tx: &Tx<'_>, batch: i64, taken: &[Taken]) -> Result<()> {
    if taken.is_empty() {
        return Ok(());
    }
    let mut stmt = tx.conn().prepare_cached(
        "INSERT INTO import_fitid (ofx_key, fitid, import_batch_id, txn_id)
         VALUES (?1, ?2, ?3, ?4)",
    )?;
    for t in taken {
        stmt.execute(params![t.ofx_key, t.fitid, batch, t.txn.map(|t| t.0)])?;
    }
    audit::record(
        tx,
        AuditEntity::ImportBatch,
        batch,
        AuditAction::Update,
        Some(&Fitids { fitids: &[] }),
        Some(&Fitids { fitids: taken }),
    )?;
    Ok(())
}

/// Forget the rows import `batch` took, when it is rolled back.
pub fn delete_of_batch(tx: &Tx<'_>, batch: i64) -> Result<usize> {
    Ok(tx.conn().execute(
        "DELETE FROM import_fitid WHERE import_batch_id = ?1",
        [batch],
    )?)
}
