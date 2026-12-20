//! Register aids the settings switch on: warnings before a save
//! (REG-130, REG-140, REG-160) and forgetting payees not used for a while
//! (REG-120). Money from a retirement account to a donor advised fund is
//! always warned of (INV-076).

use rusqlite::Connection;
use serde::Serialize;

use super::{Entry, Target, TxnId};
use crate::accounts::{AccountId, AccountType};
use crate::date::Date;
use crate::error::Result;
use crate::invest::{InvAction, InvInput};
use crate::persistence::{accounts, categories, ledger as repo};
use crate::settings;

/// Something to confirm before an entry is saved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum EntryWarning {
    /// Dated more than 30 days before or after today.
    OutOfDate,
    /// The check number is on another transaction in the account.
    CheckReused,
    /// A line, split lines included, is in the top-level Uncategorized
    /// category.
    Uncategorized,
    /// Money from an IRA, 401(k), HSA, or Roth IRA to a donor advised
    /// fund: a taxable distribution, and never a QCD (INV-076).
    RetirementToDaf,
}

/// The warnings `entry` earns, for those the settings leave on. `txn` is
/// the transaction being edited, if any: its own check number is not a
/// reuse.
pub fn entry_warnings(
    conn: &Connection,
    today: Date,
    entry: &Entry,
    txn: Option<TxnId>,
) -> Result<Vec<EntryWarning>> {
    let s = settings::load(conn)?;
    let mut out = Vec::new();
    if s.warn_out_of_date && is_out_of_date(today, entry.date) {
        out.push(EntryWarning::OutOfDate);
    }
    let num = entry.check_num.trim();
    if s.warn_check_reuse
        && !num.is_empty()
        && !NOT_CHECK_NUMBERS
            .iter()
            .any(|w| num.eq_ignore_ascii_case(w))
        && repo::check_num_in_use(conn, entry.account, num, txn)?
    {
        out.push(EntryWarning::CheckReused);
    }
    if s.warn_uncategorized {
        for line in &entry.lines {
            if let Target::Category(id) = line.target {
                let c = categories::get(conn, id)?;
                if c.fields.parent.is_none() && c.fields.name == UNCATEGORIZED {
                    out.push(EntryWarning::Uncategorized);
                    break;
                }
            }
        }
    }
    for line in &entry.lines {
        if let Target::Account(other) = line.target {
            // Same sign as the entry: negative leaves this account.
            let (from, to) = if line.amount.is_negative() {
                (entry.account, other)
            } else {
                (other, entry.account)
            };
            if !line.amount.is_zero() && retirement_to_daf(conn, from, to)? {
                out.push(EntryWarning::RetirementToDaf);
                break;
            }
        }
    }
    Ok(out)
}

/// The warnings an investment transaction earns before it is saved
/// (INV-076): money or shares from a retirement account to a donor
/// advised fund.
pub fn investment_warnings(conn: &Connection, i: &InvInput) -> Result<Vec<EntryWarning>> {
    let moves = match (i.action, i.counterpart, i.to_account) {
        (InvAction::CashOut | InvAction::SharesRemoved, Some(Target::Account(to)), _) => {
            Some((i.account, to))
        }
        (InvAction::CashIn, Some(Target::Account(from)), _) => Some((from, i.account)),
        (InvAction::TransferShares, _, Some(to)) => Some((i.account, to)),
        _ => None,
    };
    let mut out = Vec::new();
    if let Some((from, to)) = moves
        && retirement_to_daf(conn, from, to)?
    {
        out.push(EntryWarning::RetirementToDaf);
    }
    Ok(out)
}

/// What an account is, for INV-076: a retirement account or a donor
/// advised fund, or a cash account linked only to such accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Retirement,
    Daf,
    Other,
}

fn kind_of_type(t: AccountType) -> Kind {
    match t {
        AccountType::TraditionalIra
        | AccountType::RothIra
        | AccountType::Retirement401k
        | AccountType::Hsa => Kind::Retirement,
        AccountType::DonorAdvisedFund => Kind::Daf,
        _ => Kind::Other,
    }
}

fn kind(conn: &Connection, id: AccountId) -> Result<Kind> {
    let a = accounts::get(conn, id)?;
    if a.fields.account_type.is_investment() {
        return Ok(kind_of_type(a.fields.account_type));
    }
    let mut owners = accounts::list(conn)?
        .into_iter()
        .filter(|o| {
            o.fields
                .investment
                .as_ref()
                .and_then(|i| i.linked_cash_account)
                == Some(id)
        })
        .map(|o| kind_of_type(o.fields.account_type));
    let Some(first) = owners.next() else {
        return Ok(Kind::Other);
    };
    Ok(if owners.all(|k| k == first) {
        first
    } else {
        Kind::Other
    })
}

fn retirement_to_daf(conn: &Connection, from: AccountId, to: AccountId) -> Result<bool> {
    Ok(kind(conn, from)? == Kind::Retirement && kind(conn, to)? == Kind::Daf)
}

/// The category the import puts lines without one in (the Needs
/// attention card counts the same one).
const UNCATEGORIZED: &str = "Uncategorized";

/// Num field words that repeat by design: not check numbers (REG-140).
const NOT_CHECK_NUMBERS: [&str; 2] = ["ATM", "DEP"];

/// Days before today a date may be without a warning (REG-130).
const PAST_DAYS: i64 = 30;
/// Days after today a date may be without a warning (REG-130).
const FUTURE_DAYS: i64 = 30;

/// More than `PAST_DAYS` before today, or more than `FUTURE_DAYS` after.
fn is_out_of_date(today: Date, date: Date) -> bool {
    let days = (date.naive() - today.naive()).num_days();
    !(-PAST_DAYS..=FUTURE_DAYS).contains(&days)
}
