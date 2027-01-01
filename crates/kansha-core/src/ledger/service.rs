//! Ledger writes. Each function validates against current rows, then
//! makes one audited repository change inside the caller's [`Tx`], so a
//! multi-posting change commits or rolls back as a whole (INT-020).

use std::collections::HashSet;

use rusqlite::Connection;

use super::{
    Cleared, Entry, PostingInput, Target, Txn, TxnId, TxnInput, TxnSource, TxnStatus, checked_sum,
};
use crate::accounts::{Account, AccountId, AccountStatus, AccountType};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::persistence::{Origin, Tx, accounts, categories, invest, ledger as repo, payees};

/// Create a transaction. Its source follows the write's origin: UI →
/// manual, import → that batch, system → system. Scheduled entries go
/// through the scheduler (Phase 4).
pub fn create(tx: &Tx<'_>, input: &TxnInput) -> Result<Txn> {
    let source = match tx.origin() {
        Origin::Ui => TxnSource::Manual,
        Origin::Import(batch) => TxnSource::Import { batch },
        Origin::System => TxnSource::System,
        Origin::Scheduler => {
            return Err(Error::Invalid(
                "scheduled transactions are entered through their schedule".into(),
            ));
        }
    };
    create_with_source(tx, source, input)
}

/// Create a transaction with an explicit source (scheduler, reconciliation).
pub(crate) fn create_with_source(tx: &Tx<'_>, source: TxnSource, input: &TxnInput) -> Result<Txn> {
    validate(
        tx.conn(),
        input,
        None,
        matches!(source, TxnSource::Import { .. }),
        false,
    )?;
    repo::insert(tx, source, input)
}

/// A copied book's opening balance (UI-085): stored reconciled without a
/// reconciliation, as an imported reconciled entry is (MIG-090); in a
/// closed account too.
pub(crate) fn create_carried(tx: &Tx<'_>, entry: &Entry) -> Result<Txn> {
    let input = entry.to_input()?;
    validate(tx.conn(), &input, None, true, true)?;
    repo::insert(tx, TxnSource::System, &input)
}

/// Create a transaction from a register entry.
pub fn create_entry(tx: &Tx<'_>, entry: &Entry) -> Result<Txn> {
    create(tx, &entry.to_input()?)
}

/// Replace a transaction's header and postings (TXN-030: from either side
/// of a transfer). A reconciled transaction needs `confirmed` (TXN-050);
/// the audit entry keeps before and after.
pub fn update(tx: &Tx<'_>, id: TxnId, input: &TxnInput, confirmed: bool) -> Result<Txn> {
    let before = repo::get(tx.conn(), id)?;
    if before.status == TxnStatus::Void {
        return Err(Error::Invalid("a void transaction cannot be edited".into()));
    }
    check_changeable(tx.conn(), &before, "Change", confirmed)?;
    let importing = matches!(tx.origin(), Origin::Import(_));
    validate(tx.conn(), input, Some(&before), importing, false)?;
    let after = repo::update(tx, id, input)?;
    // One a schedule entered moves its average (REC-065).
    crate::schedule::txn_changed(tx, id)?;
    Ok(after)
}

/// Replace a transaction from a register entry.
pub fn update_entry(tx: &Tx<'_>, id: TxnId, entry: &Entry, confirmed: bool) -> Result<Txn> {
    update(tx, id, &entry.to_input()?, confirmed)
}

/// Void a transaction: amounts become zero, postings and the record stay
/// (TXN-040). A reconciled transaction needs `confirmed`.
pub fn void(tx: &Tx<'_>, id: TxnId, confirmed: bool) -> Result<Txn> {
    let before = repo::get(tx.conn(), id)?;
    if before.status == TxnStatus::Void {
        return Err(Error::Invalid("transaction is already void".into()));
    }
    check_changeable(tx.conn(), &before, "Void", confirmed)?;
    let after = repo::void(tx, id)?;
    crate::schedule::txn_changed(tx, id)?;
    Ok(after)
}

/// Delete a transaction, both sides of a transfer included (TXN-030). A
/// reconciled transaction needs `confirmed` (TXN-050). One entered from a
/// schedule gives its occurrence back first (back in Due, or skipped;
/// `schedule::release_txn`).
pub fn delete(tx: &Tx<'_>, id: TxnId, confirmed: bool) -> Result<()> {
    let before = repo::get(tx.conn(), id)?;
    check_changeable(tx.conn(), &before, "Delete", confirmed)?;
    crate::schedule::release_txn(tx, id)?;
    repo::delete(tx, id)
}

/// Account types a transaction can be moved between (REG-085).
pub fn is_movable_type(t: AccountType) -> bool {
    matches!(
        t,
        AccountType::Checking | AccountType::Savings | AccountType::Cash | AccountType::CreditCard
    )
}

/// Move a transaction from `from` to `to` (REG-085): the posting to
/// `from` becomes a posting to `to`, unmarked; date, payee, memo, check
/// number, the other lines, and the other side of a transfer stay. Both
/// accounts are open checking, savings, cash, or credit card accounts.
/// A void transaction, one reconciled in `from`, and a move to the
/// transfer's other side are refused. Another side reconciled needs
/// `confirmed` (TXN-050), as any edit does.
pub fn move_txn(
    tx: &Tx<'_>,
    id: TxnId,
    from: AccountId,
    to: AccountId,
    confirmed: bool,
) -> Result<Txn> {
    let before = repo::get(tx.conn(), id)?;
    if before.status == TxnStatus::Void {
        return Err(Error::Invalid("a void transaction cannot be moved".into()));
    }
    for a in [from, to] {
        let acct = check_account_open(tx.conn(), a)?;
        if !is_movable_type(acct.fields.account_type) {
            return Err(Error::Invalid(format!(
                "account {:?}: transactions move only between checking, savings, cash, or credit card accounts",
                acct.fields.name
            )));
        }
    }
    if from == to {
        return Err(Error::Invalid(
            "the transaction is already in that account".into(),
        ));
    }
    let posting = before
        .posting_for(from)
        .ok_or_else(|| Error::Invalid("the transaction has no line in that account".into()))?;
    if posting.cleared == Cleared::Reconciled {
        return Err(Error::Invalid(
            "the transaction is reconciled; unreconcile it first".into(),
        ));
    }
    if before.posting_for(to).is_some() {
        return Err(Error::Invalid(
            "that account is the other side of this transfer".into(),
        ));
    }
    let input = TxnInput {
        date: before.date,
        payee: before.payee,
        check_num: before.check_num.clone(),
        memo: before.memo.clone(),
        notes: before.notes.clone(),
        postings: before
            .postings
            .iter()
            .map(|p| {
                let moved = p.target == Target::Account(from);
                PostingInput {
                    target: if moved { Target::Account(to) } else { p.target },
                    amount: p.amount,
                    memo: p.memo.clone(),
                    cleared: if moved { Cleared::Unmarked } else { p.cleared },
                    tags: p.tags.clone(),
                    security: p.security,
                }
            })
            .collect(),
    };
    update(tx, id, &input, confirmed)
}

/// Mark the posting to `account` unmarked or cleared (register Clr
/// column). Only reconciliation sets `Reconciled`; taking a posting out of
/// `Reconciled` is an edit of a reconciled transaction and needs
/// `confirmed` (TXN-050).
pub fn set_cleared(
    tx: &Tx<'_>,
    id: TxnId,
    account: AccountId,
    cleared: Cleared,
    confirmed: bool,
) -> Result<Txn> {
    if cleared == Cleared::Reconciled {
        return Err(Error::Invalid(
            "transactions become reconciled only by reconciling the account".into(),
        ));
    }
    let before = repo::get(tx.conn(), id)?;
    let posting = before
        .posting_for(account)
        .ok_or_else(|| Error::Invalid("the transaction has no line in that account".into()))?;
    if posting.cleared == Cleared::Reconciled && !confirmed {
        return Err(Error::ConfirmationRequired(format!(
            "This transaction ({}) is reconciled. Take its reconciled mark off anyway?",
            describe(tx.conn(), &before, Some(account))?
        )));
    }
    check_account_open(tx.conn(), account)?;
    repo::set_cleared(tx, id, account, cleared)
}

/// Close an account as of `date` (ACCT-210). No transaction may be dated
/// after `date`, no reconciliation may be in progress, and it may not be
/// the linked cash account of an open investment account. A non-zero
/// balance, for an investment account cash or shares still held, and
/// active schedules that use the account need `confirmed`; those
/// schedules then end. Closed accounts take no new or changed
/// transactions until reopened.
pub fn close_account(
    tx: &Tx<'_>,
    account: AccountId,
    date: Date,
    confirmed: bool,
) -> Result<Account> {
    let acct = accounts::get(tx.conn(), account)?;
    if acct.status == AccountStatus::Closed {
        return Err(Error::Invalid(format!(
            "account {:?} is already closed",
            acct.fields.name
        )));
    }
    if let Some(last) = repo::last_posting_date(tx.conn(), account)?
        && last > date
    {
        return Err(Error::Invalid(format!(
            "account {:?} has transactions after {date} (latest {last})",
            acct.fields.name
        )));
    }
    if crate::persistence::reconcile::find_open(tx.conn(), account)?.is_some() {
        return Err(Error::Invalid(format!(
            "account {:?} has a reconciliation in progress; resume or abandon it first",
            acct.fields.name
        )));
    }
    // Its investment account's cash would have nowhere to post.
    let linked_from = accounts::list(tx.conn())?.into_iter().find(|a| {
        a.status == AccountStatus::Open
            && a.fields
                .investment
                .as_ref()
                .is_some_and(|i| i.linked_cash_account == Some(account))
    });
    if let Some(inv) = linked_from {
        return Err(Error::Invalid(format!(
            "account {:?} is the linked cash account of {:?}; close that account first",
            acct.fields.name, inv.fields.name
        )));
    }
    let holds = if acct.fields.account_type.is_investment() {
        let cash = invest::cash_balance(tx.conn(), account, None)?;
        let held = invest::open_position_count(tx.conn(), account, date)?;
        match (cash.is_zero(), held) {
            (true, 0) => None,
            (false, 0) => Some(format!("{cash} in cash")),
            (none, n) => Some(format!(
                "{n} securit{}{}",
                if n == 1 { "y" } else { "ies" },
                if none {
                    String::new()
                } else {
                    format!(" and {cash} in cash")
                }
            )),
        }
        .map(|h| format!("It still holds {h}."))
    } else {
        let balance = repo::account_balance(tx.conn(), account, None, false)?;
        (!balance.is_zero()).then(|| format!("It has a balance of {balance}."))
    };
    let schedules = crate::schedule::active_with(tx.conn(), account)?;
    if !confirmed && (holds.is_some() || !schedules.is_empty()) {
        let mut ask = format!("Close account {:?}?", acct.fields.name);
        if let Some(h) = holds {
            ask = format!("{ask} {h}");
        }
        if !schedules.is_empty() {
            let names: Vec<&str> = schedules.iter().map(|(_, n)| n.as_str()).collect();
            ask = format!(
                "{ask} Scheduled transactions that use it end with it: {}.",
                names.join("; ")
            );
        }
        return Err(Error::ConfirmationRequired(ask));
    }
    for (id, _) in schedules {
        crate::schedule::end(tx, id)?;
    }
    accounts::close(tx, account, date)
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

/// A transaction as a message names it: "2026-06-12 Safeway 45.10", the
/// amount as in `account`'s register, or the first account's. The UI
/// shows the date in the chosen format.
pub(crate) fn describe(conn: &Connection, txn: &Txn, account: Option<AccountId>) -> Result<String> {
    let mut out = txn.date.to_string();
    if let Some(p) = txn.payee {
        out = format!("{out} {}", payees::get(conn, p)?.fields.name);
    }
    let posting = match account {
        Some(a) => txn.posting_for(a),
        None => txn
            .postings
            .iter()
            .find(|p| matches!(p.target, Target::Account(_)) && p.security.is_none()),
    };
    if let Some(p) = posting {
        let shown = p.amount.checked_neg().filter(|_| p.amount.is_negative());
        out = format!("{out} {}", shown.unwrap_or(p.amount));
    }
    Ok(out)
}

/// Rules for changing an existing transaction (edit, void, delete):
/// `what` starts the question asked for a reconciled one.
fn check_changeable(conn: &Connection, txn: &Txn, what: &str, confirmed: bool) -> Result<()> {
    if repo::is_investment_txn(conn, txn.id)? {
        return Err(Error::Invalid(
            "investment transactions are changed from the investment register".into(),
        ));
    }
    for account in txn.accounts() {
        check_account_open(conn, account)?;
    }
    if txn.is_reconciled() && !confirmed {
        return Err(Error::ConfirmationRequired(format!(
            "This transaction ({}) is reconciled. {what} it anyway?",
            describe(conn, txn, None)?
        )));
    }
    Ok(())
}

fn check_account_open(conn: &Connection, account: AccountId) -> Result<Account> {
    let acct = accounts::get(conn, account)?;
    if acct.status == AccountStatus::Closed {
        return Err(Error::Invalid(format!(
            "account {:?} is closed; reopen it to change its transactions",
            acct.fields.name
        )));
    }
    Ok(acct)
}

/// Posting rules (spec §18, TXN-020, TXN-030, ACCT-210):
/// - postings sum to zero, and at least one is to an account;
/// - each account appears at most once, is open, and is not an
///   investment account (the investments engine owns those, Phase 6);
/// - category postings are unmarked;
/// - `Reconciled` only on an import, or where the account's posting was
///   already reconciled before this edit;
/// - a new book's carried opening balance may be in a closed account.
fn validate(
    conn: &Connection,
    input: &TxnInput,
    before: Option<&Txn>,
    importing: bool,
    carried: bool,
) -> Result<()> {
    if input.postings.is_empty() {
        return Err(Error::Invalid(
            "a transaction needs at least one line".into(),
        ));
    }
    let total = checked_sum(input.postings.iter().map(|p| p.amount))?;
    if !total.is_zero() {
        return Err(Error::Invalid(format!(
            "the lines do not balance: they sum to {total}"
        )));
    }
    let mut seen = HashSet::new();
    for p in &input.postings {
        // One already in the transaction may stay.
        let kept = before.is_some_and(|b| b.postings.iter().any(|old| old.amount == p.amount));
        if !carried && !kept {
            p.amount.within_limit()?;
        }
        if p.security.is_some() {
            return Err(Error::Invalid(
                "holdings change only through investment transactions".into(),
            ));
        }
        match p.target {
            Target::Account(a) => {
                if !seen.insert(a) {
                    return Err(Error::Invalid(format!(
                        "account {:?} appears more than once in the transaction",
                        accounts::get(conn, a)?.fields.name
                    )));
                }
                let acct = if carried {
                    accounts::get(conn, a)?
                } else {
                    check_account_open(conn, a)?
                };
                if acct.fields.account_type.is_investment() {
                    return Err(Error::Invalid(format!(
                        "{:?} is an investment account; use the investment register",
                        acct.fields.name
                    )));
                }
                let was_reconciled = before
                    .and_then(|b| b.posting_for(a))
                    .is_some_and(|old| old.cleared == Cleared::Reconciled);
                if p.cleared == Cleared::Reconciled && !was_reconciled && !importing {
                    return Err(Error::Invalid(
                        "transactions become reconciled only by reconciling the account".into(),
                    ));
                }
            }
            Target::Category(c) => {
                categories::get(conn, c)?;
                if p.cleared != Cleared::Unmarked {
                    return Err(Error::Invalid(
                        "category lines have no cleared status".into(),
                    ));
                }
            }
        }
    }
    if seen.is_empty() {
        return Err(Error::Invalid(
            "a transaction needs a line in at least one account".into(),
        ));
    }
    Ok(())
}
