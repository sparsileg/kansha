//! The download beside the register (RCN-090): the rows of an account's
//! bank or card downloads (MIG-207) for the statement being reconciled,
//! each next to the transaction it was matched to or approved as, with
//! what is only in one of the two flagged. The rows take the place of a
//! paper statement to look at; nothing here changes a figure.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde::Serialize;

use super::{Item, Session, Sign};
use crate::date::Date;
use crate::error::Result;
use crate::import::bank::book_match_days;
use crate::ledger::{Cleared, TxnId, TxnStatus};
use crate::money::Money;
use crate::persistence::entries::{self, DownloadRow, PendingStatus};
use crate::persistence::reconcile as repo;
use crate::text_enum::text_enum;

text_enum! {
    /// How a line of the download and one of the register agree.
    pub enum CompareState {
        /// In both, for the same amount.
        Matched = "matched",
        /// In both, for different amounts.
        AmountDiffers = "amount_differs",
        /// In both, but the bank posted it after the statement date: it
        /// belongs to the next statement.
        PostedAfter = "posted_after",
        /// Register only, on days the downloads cover.
        NotInDownload = "not_in_download",
        /// Register only, on days the downloads do not cover: they
        /// cannot tell.
        NotCovered = "not_covered",
        /// Download only: it waits in Review entries.
        InReview = "in_review",
        /// Download only: rejected in Review entries.
        Rejected = "rejected",
        /// Download only: its transaction was deleted since.
        Deleted = "deleted",
        /// Download only: its transaction is void.
        Voided = "voided",
        /// Its transaction is dated after the statement date, so it is
        /// not listed to check.
        DatedAfter = "dated_after",
        /// Its transaction is no longer in this account.
        Moved = "moved",
    }
}

/// A row as the bank gave it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankLine {
    pub date: Date,
    pub name: String,
    pub check_num: String,
    /// Statement sign.
    pub amount: Money,
}

/// One line: the bank's side, the register's, or both.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CompareRow {
    /// The download's row; `None` when only the register has it.
    pub bank: Option<BankLine>,
    /// The session's [`Item`]; `None` when only the download has it, and
    /// then there is nothing to check.
    pub txn_id: Option<TxnId>,
    pub state: CompareState,
}

/// The account's downloads against the session's items.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Download {
    /// By the bank's date, else the transaction's.
    pub rows: Vec<CompareRow>,
    /// The first and last dates of any row downloaded for the account. A
    /// file's own period is not kept, so quiet days at either end count
    /// as not covered.
    pub first: Date,
    pub last: Date,
    /// The statement before, when `first` leaves days after it uncovered.
    pub starts_after: Option<Date>,
    /// `last` is before the statement date.
    pub ends_early: bool,
}

/// Work out `s` (in ledger sign) against the account's downloads; `None`
/// when no downloaded row bears on the statement.
pub(super) fn compare(conn: &Connection, s: &Session, sign: Sign) -> Result<Option<Download>> {
    let account = s.reconciliation.account;
    let as_of = s.reconciliation.statement_date;
    let Some((first, last)) = entries::download_span(conn, account)? else {
        return Ok(None);
    };
    let since = repo::last_finished(conn, account)?.map(|r| r.statement_date);
    let items: HashMap<TxnId, &Item> = s
        .payments
        .iter()
        .chain(&s.deposits)
        .map(|i| (i.txn_id, i))
        .collect();

    let mut lines: Vec<(Date, CompareRow)> = Vec::new();
    let mut paired: HashSet<TxnId> = HashSet::new();
    for r in entries::download_rows(conn, account, since, as_of)? {
        let item = r.txn_id.and_then(|t| items.get(&t));
        let state = match item {
            Some(i) => {
                paired.insert(i.txn_id);
                if r.date > as_of {
                    CompareState::PostedAfter
                } else if i.amount != r.amount {
                    CompareState::AmountDiffers
                } else {
                    CompareState::Matched
                }
            }
            None if r.date > as_of || since.is_some_and(|d| r.date <= d) => continue,
            None => match unlisted(&r, as_of) {
                Some(state) => state,
                None => continue,
            },
        };
        lines.push((
            r.date,
            CompareRow {
                txn_id: item.map(|i| i.txn_id),
                state,
                bank: Some(BankLine {
                    date: r.date,
                    name: r.name,
                    check_num: r.check_num,
                    amount: sign.apply(r.amount)?,
                }),
            },
        ));
    }
    if lines.is_empty() {
        return Ok(None);
    }
    // The bank may post an entry some days after it was typed, so one a
    // little before the first row should have come with it.
    let days = i64::from(book_match_days(conn)?);
    let from = first.add_days(-days).unwrap_or(first);
    for i in s.payments.iter().chain(&s.deposits) {
        if paired.contains(&i.txn_id) {
            continue;
        }
        let state = if i.date >= from && i.date <= last {
            CompareState::NotInDownload
        } else {
            CompareState::NotCovered
        };
        lines.push((
            i.date,
            CompareRow {
                bank: None,
                txn_id: Some(i.txn_id),
                state,
            },
        ));
    }
    lines.sort_by_key(|(date, _)| *date);
    let starts_after = since.filter(|d| first.days_since(*d) > 1);
    Ok(Some(Download {
        rows: lines.into_iter().map(|(_, r)| r).collect(),
        first,
        last,
        starts_after,
        ends_early: last < as_of,
    }))
}

/// Why a row of the statement's dates has no item to check; `None` when
/// it is settled: an earlier statement reconciled its transaction.
fn unlisted(r: &DownloadRow, as_of: Date) -> Option<CompareState> {
    match r.status {
        PendingStatus::Pending => return Some(CompareState::InReview),
        PendingStatus::Rejected => return Some(CompareState::Rejected),
        PendingStatus::Approved => {}
    }
    let Some(txn) = &r.txn else {
        return Some(CompareState::Deleted);
    };
    if txn.status == TxnStatus::Void {
        return Some(CompareState::Voided);
    }
    match txn.cleared {
        Some(Cleared::Reconciled) => None,
        Some(_) if txn.date > as_of => Some(CompareState::DatedAfter),
        _ => Some(CompareState::Moved),
    }
}
