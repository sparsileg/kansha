//! Entries received from the command line and files, kept outside the
//! ledger until reviewed (CLI-040, D-180). Each entry's changes are
//! audited as entity `pending_entry`; receiving runs with origin
//! `system`, approving and rejecting with origin `ui` (CLI-070).

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use super::Tx;
use super::audit::{self, AuditAction, AuditEntity};
use crate::accounts::AccountId;
use crate::date::{Date, Timestamp};
use crate::error::{Error, Result};
use crate::ledger::{Cleared, TxnId, TxnStatus};
use crate::money::Money;
use crate::text_enum::text_enum;

text_enum! {
    /// How a file of entries came in.
    pub enum EntrySource {
        /// `kansha add` or `kansha run`, through the inbox.
        Cli = "cli",
        /// File > Import > Entries…, or a file dropped in the inbox.
        File = "file",
        /// A bank or card download (MIG-207): an import batch's rows.
        Ofx = "ofx",
    }
}

text_enum! {
    pub enum PendingStatus {
        Pending = "pending",
        Approved = "approved",
        Rejected = "rejected",
    }
}

/// A file of entries to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntryFile {
    pub file_name: String,
    pub sha256: String,
    pub sender: String,
    pub source: EntrySource,
    /// The encrypted copy's name in the import archive (MIG-170).
    pub archive_path: Option<String>,
    pub entry_count: i64,
    /// The import of a bank or card download (MIG-207).
    pub import_batch_id: Option<i64>,
}

/// One entry as received, before review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPending {
    pub line_no: i64,
    pub uid: String,
    pub date: Date,
    pub payee: String,
    pub amount: Money,
    pub account_name: String,
    /// `None` for a split; `""` for a category not chosen yet.
    pub category_name: Option<String>,
    pub memo: String,
    pub splits: Vec<PendingSplit>,
    /// The check number the bank gave (#131); empty when none.
    pub check_num: String,
    /// A download's row: its account key and the bank's id (MIG-207).
    pub bank_row: Option<BankRow>,
}

/// Where a pending entry came from in a bank or card download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankRow {
    /// The bank and the account id, as the download names them.
    pub key: String,
    /// The bank's id of the row (`FITID`), kept to look a row up; it
    /// does not tell whether a row was received before (#118).
    pub fitid: String,
    /// The row's name as the bank spelled it, kept when a renaming rule
    /// changed the payee (#110). `None` for rows received before rules.
    pub name: Option<String>,
}

/// A split line of a pending entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingSplit {
    pub line_no: i64,
    pub amount: Money,
    pub category_name: String,
    pub memo: String,
}

/// A stored entry with its file's details.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingEntry {
    pub id: i64,
    pub file_id: i64,
    pub file_name: String,
    pub sender: String,
    pub source: EntrySource,
    pub received_at: Timestamp,
    pub line_no: i64,
    pub uid: String,
    pub date: Date,
    pub payee: String,
    pub amount: Money,
    pub account_name: String,
    pub category_name: Option<String>,
    pub memo: String,
    pub status: PendingStatus,
    pub txn_id: Option<TxnId>,
    pub decided_at: Option<Timestamp>,
    pub splits: Vec<PendingSplit>,
    /// The check number the bank gave (#131); empty when none.
    pub check_num: String,
    pub bank_row: Option<BankRow>,
    /// The account whose register a download's row stands in since it
    /// was matched or approved (#131).
    pub bank_account: Option<AccountId>,
    /// A download's row matched to a transaction already in the register
    /// (#107): the account whose posting the match marked cleared, and
    /// that posting's cleared status before.
    pub matched: Option<(AccountId, Cleared)>,
    /// A match that changed the entry's amount to the bank's (#107):
    /// its posting to the account before (ledger sign).
    pub match_amount_was: Option<Money>,
}

const SELECT: &str = "SELECT e.id, e.file_id, f.file_name, f.sender, f.source, f.received_at,
        e.line_no, e.uid, e.txn_date, e.payee, e.amount, e.account_name, e.category_name,
        e.memo, e.status, e.txn_id, e.decided_at, e.ofx_key, e.fitid,
        e.match_account_id, e.match_cleared, e.match_amount_was, e.bank_name,
        e.check_num, e.bank_account_id
     FROM pending_entry e JOIN entry_file f ON f.id = e.file_id";

fn from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PendingEntry> {
    Ok(PendingEntry {
        id: r.get(0)?,
        file_id: r.get(1)?,
        file_name: r.get(2)?,
        sender: r.get(3)?,
        source: r.get(4)?,
        received_at: r.get(5)?,
        line_no: r.get(6)?,
        uid: r.get(7)?,
        date: r.get(8)?,
        payee: r.get(9)?,
        amount: r.get(10)?,
        account_name: r.get(11)?,
        category_name: r.get(12)?,
        memo: r.get(13)?,
        status: r.get(14)?,
        txn_id: r.get(15)?,
        decided_at: r.get(16)?,
        splits: Vec::new(),
        bank_row: match (r.get(17)?, r.get(18)?) {
            (Some(key), Some(fitid)) => Some(BankRow {
                key,
                fitid,
                name: r.get(22)?,
            }),
            _ => None,
        },
        matched: match (r.get(19)?, r.get(20)?) {
            (Some(account), Some(cleared)) => Some((account, cleared)),
            _ => None,
        },
        match_amount_was: r.get(21)?,
        check_num: r.get(23)?,
        bank_account: r.get(24)?,
    })
}

fn splits(conn: &Connection, id: i64) -> Result<Vec<PendingSplit>> {
    let mut stmt = conn.prepare_cached(
        "SELECT line_no, amount, category_name, memo FROM pending_split
         WHERE entry_id = ?1 ORDER BY line_no",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(PendingSplit {
            line_no: r.get(0)?,
            amount: r.get(1)?,
            category_name: r.get(2)?,
            memo: r.get(3)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

fn with_splits(conn: &Connection, mut e: PendingEntry) -> Result<PendingEntry> {
    e.splits = splits(conn, e.id)?;
    Ok(e)
}

pub fn get(conn: &Connection, id: i64) -> Result<PendingEntry> {
    let e = conn
        .prepare_cached(&format!("{SELECT} WHERE e.id = ?1"))?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound {
            entity: "pending_entry",
            id,
        })?;
    with_splits(conn, e)
}

/// Entries waiting for review, oldest first.
pub fn pending(conn: &Connection) -> Result<Vec<PendingEntry>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE e.status = 'pending' ORDER BY e.id"
    ))?;
    let rows = stmt
        .query_map([], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|e| with_splits(conn, e)).collect()
}

/// How many entries wait for review.
pub fn pending_count(conn: &Connection) -> Result<i64> {
    Ok(conn
        .prepare_cached("SELECT count(*) FROM pending_entry WHERE status = 'pending'")?
        .query_row([], |r| r.get(0))?)
}

/// An entry with this id was received before (CLI-040).
pub fn uid_seen(conn: &Connection, uid: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM pending_entry WHERE uid = ?1)")?
        .query_row([uid], |r| r.get(0))?)
}

/// A download's row received before, as its entry keeps it (MIG-207).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldRow {
    pub id: i64,
    /// The download it came in.
    pub file_id: i64,
    pub status: PendingStatus,
    pub txn_id: Option<TxnId>,
    /// The bank's date and `TRNAMT`, whatever was edited since.
    pub date: Date,
    pub amount: Money,
    /// The bank's name for it; `None` when it was not kept (before
    /// migration 0032).
    pub name: Option<String>,
    pub payee: String,
}

/// The rows received before for the statement account id `acct` dated
/// `from` through `to` (MIG-207, #118), oldest entry first. The bank is
/// not compared: one card's OFX and QFX may name it by different ids
/// (`BANKID`, `FID`), or not at all.
pub fn held_rows(conn: &Connection, acct: &str, from: Date, to: Date) -> Result<Vec<HeldRow>> {
    let mut stmt = conn.prepare_cached(
        "SELECT id, file_id, status, txn_id, bank_date, bank_amount, bank_name, payee
         FROM pending_entry
         WHERE bank_date BETWEEN ?2 AND ?3 AND bank_amount IS NOT NULL
           AND fitid IS NOT NULL
           AND substr(ofx_key, instr(ofx_key, '|') + 1) = ?1
         ORDER BY id",
    )?;
    let rows = stmt.query_map(params![acct, from, to], |r| {
        Ok(HeldRow {
            id: r.get(0)?,
            file_id: r.get(1)?,
            status: r.get(2)?,
            txn_id: r.get(3)?,
            date: r.get(4)?,
            amount: r.get(5)?,
            name: r.get(6)?,
            payee: r.get(7)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// A downloaded row of an account, for Reconcile (RCN-090).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadRow {
    pub status: PendingStatus,
    pub txn_id: Option<TxnId>,
    /// The bank's date, `TRNAMT` (ledger sign) and name.
    pub date: Date,
    pub amount: Money,
    pub name: String,
    pub check_num: String,
    /// Its transaction; `None` once deleted, or before approval.
    pub txn: Option<DownloadTxn>,
}

/// The transaction of a [`DownloadRow`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadTxn {
    pub date: Date,
    pub status: TxnStatus,
    /// Its posting's status in the account; `None` when it has none there.
    pub cleared: Option<Cleared>,
}

/// Rows `e` of a download that belong to account `?1`: where the row
/// stands since it was decided, else the account its entry names, else
/// (renamed since) where the statement's other rows stand.
const OF_ACCOUNT: &str = "e.fitid IS NOT NULL AND e.bank_date IS NOT NULL
     AND e.bank_amount IS NOT NULL
     AND coalesce(e.bank_account_id,
            (SELECT a.id FROM account a WHERE a.name = e.account_name COLLATE NOCASE LIMIT 1),
            (SELECT o.bank_account_id FROM pending_entry o
             WHERE o.ofx_key = e.ofx_key AND o.bank_account_id IS NOT NULL
             ORDER BY o.id DESC LIMIT 1)) = ?1";

/// The first and last bank dates of the account's downloaded rows.
pub fn download_span(conn: &Connection, account: AccountId) -> Result<Option<(Date, Date)>> {
    let (first, last): (Option<Date>, Option<Date>) = conn
        .prepare_cached(&format!(
            "SELECT min(e.bank_date), max(e.bank_date) FROM pending_entry e WHERE {OF_ACCOUNT}"
        ))?
        .query_row([account], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(first.zip(last))
}

/// The account's downloaded rows dated after `since` through `as_of`, and
/// those of any date whose transaction there is dated by `as_of` and not
/// reconciled. Oldest first.
pub fn download_rows(
    conn: &Connection,
    account: AccountId,
    since: Option<Date>,
    as_of: Date,
) -> Result<Vec<DownloadRow>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT e.status, e.txn_id, e.bank_date, e.bank_amount, coalesce(e.bank_name, e.payee),
                e.check_num, t.txn_date, t.status,
                (SELECT p.cleared FROM posting p
                 WHERE p.txn_id = t.id AND p.account_id = ?1 AND p.security_id IS NULL LIMIT 1)
         FROM pending_entry e LEFT JOIN txn t ON t.id = e.txn_id
         WHERE {OF_ACCOUNT}
           AND ((e.bank_date <= ?3 AND (?2 IS NULL OR e.bank_date > ?2))
                OR (t.txn_date <= ?3 AND EXISTS (
                    SELECT 1 FROM posting p
                    WHERE p.txn_id = t.id AND p.account_id = ?1 AND p.security_id IS NULL
                      AND p.cleared <> 'reconciled')))
         ORDER BY e.bank_date, e.id"
    ))?;
    let rows = stmt.query_map(params![account, since, as_of], |r| {
        let txn = match (r.get(6)?, r.get(7)?) {
            (Some(date), Some(status)) => Some(DownloadTxn {
                date,
                status,
                cleared: r.get(8)?,
            }),
            _ => None,
        };
        Ok(DownloadRow {
            status: r.get(0)?,
            txn_id: r.get(1)?,
            date: r.get(2)?,
            amount: r.get(3)?,
            name: r.get(4)?,
            check_num: r.get(5)?,
            txn,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// An approved entry whose transaction was since deleted gives up its
/// download row (#116), audited: the row can go to review again. The
/// entry stays, as it was decided.
pub fn release_bank_row(tx: &Tx<'_>, id: i64) -> Result<()> {
    let before = get(tx.conn(), id)?;
    if before.status != PendingStatus::Approved || before.txn_id.is_some() {
        return Err(Error::Invalid(format!(
            "entry {id} is not approved with its transaction deleted"
        )));
    }
    tx.conn()
        .execute("UPDATE pending_entry SET fitid = NULL WHERE id = ?1", [id])?;
    let after = get(tx.conn(), id)?;
    audit::record(
        tx,
        AuditEntity::PendingEntry,
        id,
        AuditAction::Update,
        Some(&before),
        Some(&after),
    )?;
    Ok(())
}

/// Remove one entry still pending, audited: a download's row that now
/// matched an entry typed by hand (#107) takes its place.
pub fn delete_pending(tx: &Tx<'_>, id: i64) -> Result<()> {
    let e = get(tx.conn(), id)?;
    if e.status != PendingStatus::Pending {
        return Err(Error::Invalid(format!("entry {id} is not pending")));
    }
    tx.conn()
        .execute("DELETE FROM pending_entry WHERE id = ?1", [id])?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::PendingEntry,
        id,
        AuditAction::Delete,
        Some(&e),
        None,
    )?;
    Ok(())
}

/// A register entry a download's row may match (#107).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MatchCandidate {
    pub txn: TxnId,
    pub date: Date,
    pub payee: String,
    /// The transaction's postings to the account, summed (ledger sign):
    /// a split entry is its total.
    pub amount: Money,
    pub cleared: Cleared,
    /// Postings of the whole transaction: more than two is a split.
    pub lines: i64,
    pub check_num: String,
}

/// Transactions in `account` dated `from` through `to` that a download's
/// row may match (#107): not void, and not tied already (matched, or
/// approved from review) to a row of this account's downloads. A transfer
/// tied to a row of its other account only may still take one of this
/// account's (#131). Date, then entry order.
pub fn match_candidates(
    conn: &Connection,
    account: AccountId,
    from: Date,
    to: Date,
) -> Result<Vec<MatchCandidate>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.id, t.txn_date, coalesce(py.name, ''), sum(p.amount),
             CASE WHEN max(p.cleared = 'reconciled') THEN 'reconciled'
                  WHEN max(p.cleared = 'cleared') THEN 'cleared' ELSE 'unmarked' END,
             (SELECT count(*) FROM posting q WHERE q.txn_id = t.id), t.check_num
         FROM posting p
         JOIN txn t ON t.id = p.txn_id
         LEFT JOIN payee py ON py.id = t.payee_id
         WHERE p.account_id = ?1 AND p.security_id IS NULL
           AND t.txn_date BETWEEN ?2 AND ?3 AND t.status = 'normal'
           AND NOT EXISTS (SELECT 1 FROM pending_entry e
                           WHERE e.txn_id = t.id AND e.fitid IS NOT NULL
                             AND (e.bank_account_id IS NULL OR e.bank_account_id = ?1))
         GROUP BY t.id
         ORDER BY t.txn_date, t.id",
    )?;
    let rows = stmt.query_map(params![account, from, to], |r| {
        Ok(MatchCandidate {
            txn: r.get(0)?,
            date: r.get(1)?,
            payee: r.get(2)?,
            amount: r.get(3)?,
            cleared: r.get(4)?,
            lines: r.get(5)?,
            check_num: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Record a download's row as matched to `txn` (#107), audited: an
/// approved entry tied to the transaction, keeping the posting's cleared
/// status from before, and its amount before when the match changed it
/// to the bank's. The caller marks the posting cleared.
pub fn insert_match(
    tx: &Tx<'_>,
    file_id: i64,
    e: &NewPending,
    txn: TxnId,
    account: AccountId,
    before: Cleared,
    amount_was: Option<Money>,
) -> Result<PendingEntry> {
    let conn = tx.conn();
    conn.execute(
        "INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount, account_name,
             category_name, memo, ofx_key, fitid, status, txn_id, decided_at,
             match_account_id, match_cleared, match_amount_was, bank_name, bank_date, bank_amount,
             check_num, bank_account_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'approved', ?12, ?13, ?14, ?15,
                 ?16, ?17, iif(?10 IS NULL, NULL, ?4), iif(?10 IS NULL, NULL, -?6), ?18, ?14)",
        params![
            file_id,
            e.line_no,
            e.uid,
            e.date,
            e.payee,
            e.amount,
            e.account_name,
            e.category_name,
            e.memo,
            e.bank_row.as_ref().map(|b| &b.key),
            e.bank_row.as_ref().map(|b| &b.fitid),
            txn,
            tx.now(),
            account,
            before,
            amount_was,
            e.bank_row.as_ref().and_then(|b| b.name.as_ref()),
            e.check_num
        ],
    )?;
    let id = conn.last_insert_rowid();
    let row = get(conn, id)?;
    audit::record::<(), _>(
        tx,
        AuditEntity::PendingEntry,
        id,
        AuditAction::Create,
        None,
        Some(&row),
    )?;
    Ok(row)
}

/// Every entry of an import's download, pending or decided.
pub fn of_batch(conn: &Connection, batch: i64) -> Result<Vec<PendingEntry>> {
    let mut stmt = conn.prepare_cached(&format!(
        "{SELECT} WHERE f.import_batch_id = ?1 ORDER BY e.id"
    ))?;
    let rows = stmt
        .query_map([batch], from_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|e| with_splits(conn, e)).collect()
}

/// Transactions approved from an import's download that were
/// reconciled in Kansha since.
pub fn reconciled_of_batch(conn: &Connection, batch: i64) -> Result<i64> {
    Ok(conn
        .prepare_cached(
            "SELECT count(DISTINCT p.txn_id) FROM posting p
             JOIN pending_entry e ON e.txn_id = p.txn_id
             JOIN entry_file f ON f.id = e.file_id
             WHERE f.import_batch_id = ?1 AND p.reconciliation_id IS NOT NULL
               AND e.match_cleared IS NULL",
        )?
        .query_row([batch], |r| r.get(0))?)
}

/// Remove an import's download: its entries (audited) and file rows
/// (MIG-080 rollback). Their transactions go first, by the caller.
pub fn delete_batch(tx: &Tx<'_>, batch: i64) -> Result<i64> {
    let entries = of_batch(tx.conn(), batch)?;
    for e in &entries {
        tx.conn()
            .execute("DELETE FROM pending_entry WHERE id = ?1", [e.id])?;
        audit::record::<_, ()>(
            tx,
            AuditEntity::PendingEntry,
            e.id,
            AuditAction::Delete,
            Some(e),
            None,
        )?;
    }
    tx.conn()
        .execute("DELETE FROM entry_file WHERE import_batch_id = ?1", [batch])?;
    Ok(i64::try_from(entries.len()).unwrap_or(i64::MAX))
}

/// Record a file; its entries follow with [`insert`].
pub fn insert_file(tx: &Tx<'_>, f: &NewEntryFile) -> Result<i64> {
    tx.conn().execute(
        "INSERT INTO entry_file (file_name, sha256, sender, source, received_at, archive_path,
             entry_count, import_batch_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            f.file_name,
            f.sha256,
            f.sender,
            f.source,
            tx.now(),
            f.archive_path,
            f.entry_count,
            f.import_batch_id
        ],
    )?;
    Ok(tx.conn().last_insert_rowid())
}

/// Insert one received entry, audited. A download's row is received
/// with the bank's date and amount, kept apart from later edits (#118).
pub fn insert(tx: &Tx<'_>, file_id: i64, e: &NewPending) -> Result<PendingEntry> {
    let conn = tx.conn();
    conn.execute(
        "INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount, account_name,
             category_name, memo, ofx_key, fitid, bank_name, bank_date, bank_amount,
             check_num)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12,
                 iif(?10 IS NULL, NULL, ?4), iif(?10 IS NULL, NULL, -?6), ?13)",
        params![
            file_id,
            e.line_no,
            e.uid,
            e.date,
            e.payee,
            e.amount,
            e.account_name,
            e.category_name,
            e.memo,
            e.bank_row.as_ref().map(|b| &b.key),
            e.bank_row.as_ref().map(|b| &b.fitid),
            e.bank_row.as_ref().and_then(|b| b.name.as_ref()),
            e.check_num
        ],
    )?;
    let id = conn.last_insert_rowid();
    insert_splits(conn, id, &e.splits)?;
    let row = get(conn, id)?;
    audit::record::<(), _>(
        tx,
        AuditEntity::PendingEntry,
        id,
        AuditAction::Create,
        None,
        Some(&row),
    )?;
    Ok(row)
}

fn insert_splits(conn: &Connection, id: i64, lines: &[PendingSplit]) -> Result<()> {
    for s in lines {
        conn.execute(
            "INSERT INTO pending_split (entry_id, line_no, amount, category_name, memo)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![id, s.line_no, s.amount, s.category_name, s.memo],
        )?;
    }
    Ok(())
}

/// Fields of a pending entry the review can change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingFields {
    pub date: Date,
    pub payee: String,
    pub amount: Money,
    pub account_name: String,
    pub category_name: Option<String>,
    pub memo: String,
    /// The split's lines, in place of those before; empty when not a
    /// split.
    pub splits: Vec<PendingSplit>,
}

/// Change a pending entry before it is approved, audited.
pub fn update(tx: &Tx<'_>, id: i64, f: &PendingFields) -> Result<PendingEntry> {
    let conn = tx.conn();
    let before = get(conn, id)?;
    conn.execute(
        "UPDATE pending_entry SET txn_date = ?2, payee = ?3, amount = ?4, account_name = ?5,
             category_name = ?6, memo = ?7
         WHERE id = ?1",
        params![
            id,
            f.date,
            f.payee,
            f.amount,
            f.account_name,
            f.category_name,
            f.memo
        ],
    )?;
    if f.splits != before.splits {
        conn.execute("DELETE FROM pending_split WHERE entry_id = ?1", [id])?;
        insert_splits(conn, id, &f.splits)?;
    }
    let after = get(conn, id)?;
    audit::record(
        tx,
        AuditEntity::PendingEntry,
        id,
        AuditAction::Update,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}

/// Set an entry's status without a transaction, audited: rejected, or
/// back to pending, which clears what approving had set.
pub fn set_status(tx: &Tx<'_>, id: i64, status: PendingStatus) -> Result<PendingEntry> {
    let decided = (status != PendingStatus::Pending).then(|| tx.now());
    audited(tx, id, |conn| {
        conn.execute(
            "UPDATE pending_entry SET status = ?2, txn_id = NULL, decided_at = ?3,
                 bank_account_id = NULL, match_account_id = NULL, match_cleared = NULL,
                 match_amount_was = NULL
             WHERE id = ?1",
            params![id, status, decided],
        )
    })
}

/// Approve an entry as transaction `txn`, audited; `account` is where a
/// download's row then stands. With `matched`, the transaction was in
/// the register already (#131): its posting's cleared status before.
pub fn set_approved(
    tx: &Tx<'_>,
    id: i64,
    txn: TxnId,
    account: AccountId,
    matched: Option<Cleared>,
) -> Result<PendingEntry> {
    audited(tx, id, |conn| {
        conn.execute(
            "UPDATE pending_entry SET status = 'approved', txn_id = ?2, decided_at = ?3,
                 bank_account_id = iif(fitid IS NULL, NULL, ?4),
                 match_account_id = iif(?5 IS NULL, NULL, ?4), match_cleared = ?5
             WHERE id = ?1",
            params![id, txn, tx.now(), account, matched],
        )
    })
}

/// Entries of other imports matched to `txn` (#131): the other side of a
/// transfer an import approved.
pub fn matched_elsewhere(conn: &Connection, txn: TxnId, batch: i64) -> Result<Vec<i64>> {
    let mut stmt = conn.prepare_cached(
        "SELECT e.id FROM pending_entry e JOIN entry_file f ON f.id = e.file_id
         WHERE e.txn_id = ?1 AND e.match_cleared IS NOT NULL AND f.import_batch_id <> ?2
         ORDER BY e.id",
    )?;
    let rows = stmt.query_map(params![txn, batch], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Make a matched entry the one its transaction came from, audited: the
/// import that made the transfer is rolled back, and this one's download
/// still holds it (#131). Rolling this one back then deletes it.
pub fn take_over(tx: &Tx<'_>, id: i64) -> Result<PendingEntry> {
    audited(tx, id, |conn| {
        conn.execute(
            "UPDATE pending_entry SET match_account_id = NULL, match_cleared = NULL,
                 match_amount_was = NULL
             WHERE id = ?1",
            [id],
        )
    })
}

/// Change one entry, with its audit entry.
fn audited(
    tx: &Tx<'_>,
    id: i64,
    change: impl FnOnce(&Connection) -> rusqlite::Result<usize>,
) -> Result<PendingEntry> {
    let conn = tx.conn();
    let before = get(conn, id)?;
    change(conn)?;
    let after = get(conn, id)?;
    audit::record(
        tx,
        AuditEntity::PendingEntry,
        id,
        AuditAction::Update,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}
