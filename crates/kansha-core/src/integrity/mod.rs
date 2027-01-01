//! Integrity check v1 (INT-030, INT-040, SECU-050).
//!
//! Read-only. Every issue names the failing check and the specific
//! record; nothing is repaired. Investment checks (Phase 6): share
//! balances equal open lots, lot basis is conserved, lots are never
//! overdrawn.
//!
//! "Both sides of every transfer exist and match" holds by construction:
//! a transfer is one transaction with a posting in each account, so it is
//! covered by the balance check.

use rusqlite::Connection;
use serde::Serialize;

use crate::date::Timestamp;
use crate::error::Result;
use crate::persistence::integrity as repo;

/// Which invariant failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Check {
    /// `PRAGMA integrity_check` reported a problem.
    SqliteIntegrity,
    /// A table, index, view, or trigger is missing, changed, or not
    /// Kansha's: figures can then change by themselves, or a fault stay
    /// unseen.
    Schema,
    /// `PRAGMA foreign_key_check` found a dangling reference.
    ForeignKeys,
    /// A transaction's postings do not sum to zero.
    Unbalanced,
    /// A transaction has no posting to an account, so no register shows it.
    NoAccountPosting,
    /// One transaction posts to the same account twice (not a holding).
    DuplicateAccountPosting,
    /// An account's amounts are too large to add up, or a check's
    /// figures are.
    TotalOverflow,
    /// A voided transaction has a non-zero posting.
    VoidWithAmount,
    /// A closed account has a posting dated after its closing date.
    PostingAfterClose,
    /// A posting links to a reconciliation that is not finished.
    UnfinishedReconciliation,
    /// An account's reconciled postings no longer add up to its last
    /// finished statement's ending balance.
    ReconciledBalanceMismatch,
    /// Following parents from a category leads back to it.
    CategoryCycle,
    /// A subcategory's kind differs from its parent's.
    CategoryKindMismatch,
    /// A lot's open shares or basis is below zero, or it has basis left
    /// with no shares.
    LotOverdrawn,
    /// A holding's shares from its transactions (bought, sold, split,
    /// moved) differ from the sum of its open lots (POS-050).
    ShareBalanceMismatch,
    /// A holding's cost basis in the ledger (its postings) differs from
    /// the sum of its open lots' basis (INT-030 lot basis totals).
    LotBasisMismatch,
    /// A transaction's shares differ from the lots it created or the
    /// shares it took out of lots.
    LotQuantityMismatch,
    /// A return of capital recorded as a gain while a lot open then had
    /// basis left, which should have gone down first (LOT-130).
    ReturnOfCapitalGain,
}

/// One failed invariant on one record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Issue {
    pub check: Check,
    /// Table of the offending record (`txn`, `posting`, `category`, ...).
    pub table: String,
    /// Its row ID, when there is one.
    pub id: Option<i64>,
    pub detail: String,
}

/// Result of an integrity check.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct IntegrityReport {
    pub issues: Vec<Issue>,
    /// How much of the book the change history takes (AUD-010).
    pub size: HistorySize,
}

/// Bytes on disk: the whole book, and the change history (`audit_log` and
/// its indexes) within it. Shown to judge whether the history
/// is worth trimming; nothing acts on it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HistorySize {
    pub book_bytes: i64,
    pub history_bytes: i64,
    /// Number of history entries.
    pub entries: i64,
}

impl IntegrityReport {
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }
}

/// When the integrity check last ran on the open book and how many
/// problems it found: what the Needs attention card shows (CARD-030).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IntegrityStatus {
    pub checked_at: Timestamp,
    pub issues: usize,
}

/// What differs from the schema Kansha makes, alone (tests).
#[doc(hidden)]
pub fn schema_differences(conn: &Connection) -> Result<Vec<Issue>> {
    repo::schema(conn)
}

/// Run every check.
pub fn check(conn: &Connection) -> Result<IntegrityReport> {
    Ok(IntegrityReport {
        issues: repo::run_all(conn)?,
        size: repo::history_size(conn)?,
    })
}
