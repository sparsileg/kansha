//! Investment writes: validate an [`InvInput`], work out its postings and
//! lot records (a [`Plan`]), and store them in one audited change inside
//! the caller's [`Tx`] (INT-020).

use std::collections::HashMap;

use rusqlite::Connection;

use super::lots::{self, OpenLot, Take};
use super::{
    Adjustment, AdjustmentKind, DisposalKind, InvAction, InvInput, InvTxn, LotId, Term,
    investment_account,
};
use crate::accounts::{Account, AccountId, AccountStatus, CashMode, LotMethod, MmfMode};
use crate::categories::SystemCategory;
use crate::date::Date;
use crate::error::{Error, Result};
use crate::ledger::{Cleared, PostingInput, Target, TxnId, TxnInput, TxnSource};
use crate::money::{Money, Price, Quantity, extended_value};
use crate::persistence::{Origin, Tx, accounts, categories, invest as repo, securities};
use crate::securities::{PricePoint, PriceSource, Security, SecurityId, SecurityType};

/// A new lot to record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannedLot {
    pub account: AccountId,
    pub security: SecurityId,
    pub acquired: Date,
    pub quantity: Quantity,
    pub basis: Money,
    pub source: Option<LotId>,
}

/// Shares to take out of an existing lot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct PlannedDisposal {
    pub lot: LotId,
    pub kind: DisposalKind,
    pub quantity: Quantity,
    pub basis: Money,
    pub proceeds: Option<Money>,
    pub term: Option<Term>,
}

/// Everything one investment transaction writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Plan {
    pub txn: TxnInput,
    pub input: InvInput,
    /// The method used to choose lots (disposals only).
    pub lot_method: Option<LotMethod>,
    pub lots: Vec<PlannedLot>,
    pub disposals: Vec<PlannedDisposal>,
    pub adjustments: Vec<Adjustment>,
}

/// Create an investment transaction. Its source follows the write's
/// origin, as for ledger transactions.
pub fn create(tx: &Tx<'_>, input: &InvInput) -> Result<InvTxn> {
    create_with_source(tx, source(tx)?, input)
}

/// A new investment transaction's source, from the write's origin.
pub(crate) fn source(tx: &Tx<'_>) -> Result<TxnSource> {
    Ok(match tx.origin() {
        Origin::Ui => TxnSource::Manual,
        Origin::Import(batch) => TxnSource::Import { batch },
        Origin::System => TxnSource::System,
        Origin::Scheduler => {
            return Err(Error::Invalid(
                "investment transactions are not scheduled".into(),
            ));
        }
    })
}

/// Create a new book's opening cash or carried lot (UI-085), in a closed
/// account too.
pub(crate) fn create_carried(tx: &Tx<'_>, input: &InvInput) -> Result<InvTxn> {
    let plan = plan_with(tx.conn(), input, None, true)?;
    repo::insert(tx, TxnSource::System, &plan)
}

/// Create an investment transaction with an explicit source: a schedule's
/// cash in or cash out (REC-110).
pub(crate) fn create_with_source(
    tx: &Tx<'_>,
    source: TxnSource,
    input: &InvInput,
) -> Result<InvTxn> {
    check_limit(input, None)?;
    let plan = plan(tx.conn(), input, None)?;
    let created = repo::insert(tx, source, &plan)?;
    record_price(tx, None, &created)?;
    Ok(created)
}

/// A trade's security, date, and price per share, when it has a price
/// above zero: buys, sells, and reinvestments.
fn traded(t: &InvTxn) -> Option<(SecurityId, Date, Price)> {
    let trade = matches!(
        t.action,
        InvAction::Buy
            | InvAction::Sell
            | InvAction::ReinvestDividend
            | InvAction::ReinvestCgShort
            | InvAction::ReinvestCgLong
    );
    let price = t.price.filter(|p| *p > Price::from_raw(0))?;
    trade.then_some((t.security?, t.txn.date, price))
}

/// Add a trade's price to the price history of a security with no ticker,
/// whose prices cannot be downloaded (PRC-070). A price already on the
/// date stays, unless it is the one this trade had `before` the change.
fn record_price(tx: &Tx<'_>, before: Option<&InvTxn>, after: &InvTxn) -> Result<()> {
    let Some((security, date, price)) = traded(after) else {
        return Ok(());
    };
    let old = before.and_then(traded);
    if old == Some((security, date, price))
        || securities::get(tx.conn(), security)?
            .fields
            .ticker
            .is_some()
    {
        return Ok(());
    }
    if let Some(stored) = securities::find_price(tx.conn(), security, date)? {
        let own =
            stored.source == PriceSource::Manual && old == Some((security, date, stored.price));
        if !own {
            return Ok(());
        }
    }
    securities::set_price(
        tx,
        &PricePoint {
            security,
            date,
            price,
            source: PriceSource::Manual,
        },
    )?;
    Ok(())
}

/// No single amount above the largest taken; one `before` had may stay.
fn check_limit(i: &InvInput, before: Option<&InvInput>) -> Result<()> {
    fn amounts(i: &InvInput) -> impl Iterator<Item = Money> {
        let worth = match (i.amount, i.quantity, i.price) {
            (None, Some(q), Some(p)) => extended_value(q, p).ok(),
            (amount, _, _) => amount,
        };
        let tax = i.conversion.as_ref();
        [
            worth,
            Some(i.commission),
            tax.map(|c| c.nontaxable),
            tax.map(|c| c.withheld_federal),
            tax.map(|c| c.withheld_state),
        ]
        .into_iter()
        .flatten()
    }
    for a in amounts(i) {
        if !before.is_some_and(|b| amounts(b).any(|old| old == a)) {
            a.within_limit()?;
        }
    }
    Ok(())
}

/// Replace an investment transaction. Memo and settlement date can always
/// change. A change to lots takes out its holdings' later lot events
/// first and puts them back in after it, each choosing its lots again by
/// its own method (as a true-up does, MIG-115); one that cannot be put
/// back stops the change and nothing changes. A reconciled cash posting
/// needs `confirmed` and keeps its reconciliation when its account stays.
/// A cash in or out a schedule entered moves its average (REC-065).
pub fn update(tx: &Tx<'_>, id: TxnId, input: &InvInput, confirmed: bool) -> Result<InvTxn> {
    let before = repo::get(tx.conn(), id)?;
    let changed = change(tx, id, input, confirmed)?;
    record_price(tx, Some(&before), &changed)?;
    crate::schedule::txn_changed(tx, id)?;
    Ok(changed)
}

fn change(tx: &Tx<'_>, id: TxnId, input: &InvInput, confirmed: bool) -> Result<InvTxn> {
    let conn = tx.conn();
    let before = repo::get(conn, id)?;
    check_changeable(conn, &before, "Change", confirmed)?;
    let mut same = before.to_input();
    same.memo.clone_from(&input.memo);
    same.settle_date = input.settle_date;
    if same == *input {
        check_settle(input)?;
        return repo::update_header(tx, &before, &input.memo, input.settle_date);
    }
    if before.action == InvAction::TrueUp {
        return Err(Error::Invalid(
            "a lot true-up cannot be changed, only its memo; delete it and true up again".into(),
        ));
    }
    check_limit(input, Some(&before.to_input()))?;
    if !before.action.affects_lots() && !input.action.affects_lots() {
        repo::clear_effects(tx, id)?;
        let plan = plan(tx.conn(), input, Some(&before))?;
        return rewrite(tx, &before, plan);
    }
    // Later events of the old and the new holdings, from the earlier of
    // the two dates.
    let mut held = positions(&before);
    if let Some(s) = input.security {
        held.push((input.account, s));
        held.extend(input.to_account.map(|to| (to, s)));
    }
    let from = before.txn.date.min(input.date);
    let later = take_out(tx, &held, from, Some(id))?;
    repo::clear_effects(tx, id)?;
    // The changed transaction takes its place among them by its new date.
    let at = later
        .iter()
        .position(|t| (t.txn.date, t.txn.id) > (input.date, id))
        .unwrap_or(later.len());
    put_back(tx, &later[..at])?;
    let plan = plan(tx.conn(), input, Some(&before))?;
    let changed = rewrite(tx, &before, plan)?;
    put_back(tx, &later[at..])?;
    Ok(changed)
}

/// Clear the lot effects of `positions`' events after (`date`, `after`)
/// (other than `after` itself), newest first; returns them as they were,
/// oldest first. Share transfers, true-ups, and Roth conversions in kind
/// make lots in another holding and are refused (see [`blocking`]).
pub(crate) fn take_out(
    tx: &Tx<'_>,
    positions: &[(AccountId, SecurityId)],
    date: Date,
    after: Option<TxnId>,
) -> Result<Vec<InvTxn>> {
    let conn = tx.conn();
    let mut later: Vec<InvTxn> = Vec::new();
    for &(account, security) in positions {
        for id in repo::events_after(conn, account, security, date, after)? {
            if Some(id) == after || later.iter().any(|t| t.txn.id == id) {
                continue;
            }
            let t = repo::get(conn, id)?;
            if let Some(p) = blocking(conn, &t)? {
                return Err(Error::Invalid(p));
            }
            later.push(t);
        }
    }
    later.sort_by_key(|t| (t.txn.date, t.txn.id));
    for t in later.iter().rev() {
        repo::clear_effects(tx, t.txn.id)?;
    }
    Ok(later)
}

/// A later lot event that cannot be taken out and put back in: it makes
/// lots in another holding, whose later events would lose them.
pub(crate) fn blocking(conn: &Connection, t: &InvTxn) -> Result<Option<String>> {
    let what = match t.action {
        InvAction::TransferShares => "share transfer",
        InvAction::TrueUp => "lot true-up",
        InvAction::RothConversion if t.security.is_some() => "Roth conversion in kind",
        _ => return Ok(None),
    };
    let acct = accounts::get(conn, t.account)?;
    Ok(Some(format!(
        "{:?} has a {what} on {} after this date; change or delete that first",
        acct.fields.name, t.txn.date
    )))
}

/// Plan each taken-out event again, oldest first.
pub(crate) fn put_back(tx: &Tx<'_>, later: &[InvTxn]) -> Result<()> {
    for t in later {
        replan(tx, t).map_err(|e| {
            Error::Invalid(format!(
                "the {} on {} cannot be put back after this change ({e}); change or delete \
                 that first",
                t.action.label(),
                t.txn.date
            ))
        })?;
    }
    Ok(())
}

/// Plan `before` again from its own input, after its effects (and those
/// of everything after it in its holding) were cleared: a sale after a
/// true-up chooses its lots again (MIG-115).
pub(crate) fn replan(tx: &Tx<'_>, before: &InvTxn) -> Result<InvTxn> {
    let plan = plan(tx.conn(), &before.to_input(), Some(before))?;
    rewrite(tx, before, plan)
}

/// Store a new plan for `before`, whose effects were cleared.
fn rewrite(tx: &Tx<'_>, before: &InvTxn, mut plan: Plan) -> Result<InvTxn> {
    // A cash posting that stays in the same account keeps its cleared
    // status and reconciliation (TXN-050).
    let mut links: HashMap<AccountId, Option<i64>> = HashMap::new();
    for old in before.txn.postings.iter().filter(|p| p.security.is_none()) {
        let Target::Account(account) = old.target else {
            continue;
        };
        if let Some(p) = plan
            .txn
            .postings
            .iter_mut()
            .find(|p| p.target == old.target && p.security.is_none())
        {
            p.cleared = old.cleared;
            if old.cleared == Cleared::Reconciled {
                links.insert(account, old.reconciliation_id);
            }
        }
    }
    repo::rewrite(tx, before, &plan, &links)
}

/// Delete an investment transaction and its lot records. Its holdings'
/// later lot events are taken out and put back in, as for [`update`].
pub fn delete(tx: &Tx<'_>, id: TxnId, confirmed: bool) -> Result<()> {
    let conn = tx.conn();
    let before = repo::get(conn, id)?;
    check_changeable(conn, &before, "Delete", confirmed)?;
    if before.action == InvAction::TrueUp {
        return super::true_up::delete(tx, &before);
    }
    // A cash in or out entered from a schedule (REC-115) gives its
    // occurrence back, as a register transaction does (REC-160).
    crate::schedule::release_txn(tx, id)?;
    if !before.action.affects_lots() {
        return repo::delete(tx, &before);
    }
    let later = take_out(tx, &positions(&before), before.txn.date, Some(id))?;
    repo::delete(tx, &before)?;
    put_back(tx, &later)
}

/// The amount a trade comes to, for the entry form: buy, shares × price
/// + commission; sell, shares × price − commission; reinvest, shares ×
///   price. The UI does no money arithmetic, so it asks here.
pub fn trade_amount(
    action: InvAction,
    quantity: Quantity,
    price: crate::money::Price,
    commission: Money,
) -> Result<Money> {
    let value = extended_value(quantity, price)?;
    let overflow = || Error::Overflow("trade amount");
    match action {
        InvAction::Buy => value.checked_add(commission).ok_or_else(overflow),
        InvAction::Sell => value.checked_sub(commission).ok_or_else(overflow),
        InvAction::ReinvestDividend
        | InvAction::ReinvestCgShort
        | InvAction::ReinvestCgLong
        | InvAction::SharesRemoved
        | InvAction::RothConversion => Ok(value),
        other => Err(Error::Invalid(format!(
            "{} has no shares × price amount",
            other.label()
        ))),
    }
}

/// Price per share from a trade's amount, for the entry form when
/// Shares or the Amount changes (INV-030, #66): buy, (amount −
/// commission) ÷ shares; sell, (amount + commission) ÷ shares;
/// reinvest, amount ÷ shares; six decimals, half-even. `None` when
/// there is no price to give: no shares, or the commission is more than
/// a buy's amount.
pub fn trade_price(
    action: InvAction,
    quantity: Quantity,
    amount: Money,
    commission: Money,
) -> Result<Option<crate::money::Price>> {
    let overflow = || Error::Overflow("trade price");
    let value = match action {
        InvAction::Buy => amount.checked_sub(commission).ok_or_else(overflow)?,
        InvAction::Sell => amount.checked_add(commission).ok_or_else(overflow)?,
        InvAction::ReinvestDividend | InvAction::ReinvestCgShort | InvAction::ReinvestCgLong => {
            amount
        }
        other => {
            return Err(Error::Invalid(format!(
                "{} has no price worked out from its amount",
                other.label()
            )));
        }
    };
    if value.is_negative() {
        return Ok(None);
    }
    crate::money::Price::per_share(value, quantity)
}

// ---------------------------------------------------------------------------
// Rules for existing transactions
// ---------------------------------------------------------------------------

fn check_changeable(conn: &Connection, t: &InvTxn, what: &str, confirmed: bool) -> Result<()> {
    let mut touched: Vec<AccountId> = t.txn.accounts().collect();
    touched.push(t.account);
    touched.extend(t.to_account);
    for account in touched {
        let acct = accounts::get(conn, account)?;
        if acct.status == AccountStatus::Closed {
            return Err(Error::Invalid(format!(
                "account {:?} is closed; reopen it to change its transactions",
                acct.fields.name
            )));
        }
    }
    if t.txn.is_reconciled() && !confirmed {
        return Err(Error::ConfirmationRequired(format!(
            "This transaction ({}) is reconciled. {what} it anyway?",
            crate::ledger::describe(conn, &t.txn, None)?
        )));
    }
    Ok(())
}

/// The holdings a transaction's lot records belong to.
fn positions(t: &InvTxn) -> Vec<(AccountId, SecurityId)> {
    let Some(s) = t.security else {
        return Vec::new();
    };
    let mut out = vec![(t.account, s)];
    if let Some(to) = t.to_account {
        out.push((to, s));
    }
    out
}

/// Every lot event already recorded for `positions` (other than
/// `this`'s own) comes before (`date`, `this`); a new transaction comes
/// after everything entered so far.
fn check_order(
    conn: &Connection,
    positions: &[(AccountId, SecurityId)],
    date: Date,
    this: Option<TxnId>,
) -> Result<()> {
    for &(account, security) in positions {
        let Some((last_date, last_id)) = repo::latest_event(conn, account, security, this)? else {
            continue;
        };
        let later = match this {
            Some(id) => (last_date, last_id) > (date, id),
            None => last_date > date,
        };
        if later {
            let sec = securities::get(conn, security)?;
            let acct = accounts::get(conn, account)?;
            return Err(Error::Invalid(format!(
                "{} in {:?} has a sale, transfer, split, return of capital, or lot true-up on \
                 {last_date}; change or delete that first (a holding's history is kept in date order)",
                sec.label(),
                acct.fields.name
            )));
        }
    }
    Ok(())
}

fn check_settle(input: &InvInput) -> Result<()> {
    match input.settle_date {
        Some(s) if s < input.date => Err(Error::Invalid(
            "the settlement date is before the trade date".into(),
        )),
        _ => Ok(()),
    }
}

// ---------------------------------------------------------------------------
// Planning
// ---------------------------------------------------------------------------

/// Which fields an action uses; anything else must be empty.
fn check_fields(i: &InvInput) -> Result<()> {
    let a = i.action;
    let name = a.label();
    let unused = |what: &str| Err(Error::Invalid(format!("{name} takes no {what}")));
    if a.needs_security() && i.security.is_none() {
        return Err(Error::Invalid(format!("{name} needs a security")));
    }
    if !a.allows_security() && i.security.is_some() {
        return unused("security");
    }
    // A QCD names its charity (INV-075); cash moved to or from a bank
    // account, the institution (see `cash_counterpart`).
    if !matches!(a, InvAction::Qcd | InvAction::CashIn | InvAction::CashOut) && i.payee.is_some() {
        return unused("payee");
    }
    // A Roth conversion in kind has a security and shares; in cash,
    // neither (INV-070).
    let in_kind = a == InvAction::RothConversion && i.security.is_some();
    let in_cash = a.in_cash(i.security);
    if (a.takes_quantity() && !in_cash) || in_kind {
        match i.quantity {
            None => return Err(Error::Invalid(format!("{name} needs a number of shares"))),
            Some(q) if q.raw() <= 0 => {
                return Err(Error::Invalid("shares must be more than zero".into()));
            }
            Some(_) => {}
        }
    } else if i.quantity.is_some() {
        return unused("shares");
    }
    let priced = matches!(
        a,
        InvAction::Buy
            | InvAction::Sell
            | InvAction::ReinvestDividend
            | InvAction::ReinvestCgShort
            | InvAction::ReinvestCgLong
            | InvAction::SharesAdded
            | InvAction::SharesRemoved
            | InvAction::TransferShares
    ) && !in_cash
        || in_kind;
    if !priced && i.price.is_some() {
        return unused("price");
    }
    if i.price.is_some_and(|p| p.is_negative()) {
        return Err(Error::Invalid("a price cannot be negative".into()));
    }
    if i.commission.is_negative() {
        return Err(Error::Invalid("commission cannot be negative".into()));
    }
    if !matches!(a, InvAction::Buy | InvAction::Sell) && !i.commission.is_zero() {
        return unused("commission");
    }
    if !a.takes_amount() && i.amount.is_some() {
        return unused("amount");
    }
    if i.amount.is_some_and(|m| m.is_negative()) {
        return Err(Error::Invalid(
            "enter the amount as a positive number; the action gives its direction".into(),
        ));
    }
    if (a == InvAction::Split) != i.split.is_some() {
        return if a == InvAction::Split {
            Err(Error::Invalid("a split needs its ratio".into()))
        } else {
            unused("split ratio")
        };
    }
    let receives = matches!(a, InvAction::TransferShares | InvAction::RothConversion);
    if receives != i.to_account.is_some() {
        return match a {
            InvAction::TransferShares => Err(Error::Invalid(
                "choose the account receiving the shares".into(),
            )),
            InvAction::RothConversion => Err(Error::Invalid(
                "choose the Roth IRA receiving the conversion".into(),
            )),
            _ => unused("receiving account"),
        };
    }
    let picks_lots = a.disposes() && (a != InvAction::RothConversion || in_kind);
    if !picks_lots && (i.lot_method.is_some() || !i.lots.is_empty()) {
        return unused("lot selection");
    }
    if let Some(c) = i.conversion {
        if a != InvAction::RothConversion {
            return unused("nontaxable part or tax withheld");
        }
        if c.nontaxable.is_negative()
            || c.withheld_federal.is_negative()
            || c.withheld_state.is_negative()
        {
            return Err(Error::Invalid(
                "enter the nontaxable part and the tax withheld as positive numbers".into(),
            ));
        }
    }
    if a != InvAction::SharesAdded && i.acquired.is_some() {
        return unused("acquisition date");
    }
    let counterpart_ok = match a {
        InvAction::CashIn | InvAction::CashOut => true,
        InvAction::MiscIncome | InvAction::MiscExpense | InvAction::TaxWithholding => {
            matches!(i.counterpart, None | Some(Target::Category(_)))
        }
        // Shares given away: the recipient (a charity category, say).
        InvAction::SharesRemoved => true,
        // INV-075: the charity, as a category; never an account (a DAF
        // cannot receive a QCD).
        InvAction::Qcd => {
            return match i.counterpart {
                Some(Target::Category(_)) => check_settle(i),
                _ => Err(Error::Invalid(
                    "a QCD goes to a charity: choose its category (a donor advised fund \
                     cannot receive a QCD)"
                        .into(),
                )),
            };
        }
        _ => i.counterpart.is_none(),
    };
    if !counterpart_ok {
        return unused("transfer account or category");
    }
    if a == InvAction::SharesRemoved && i.counterpart.is_some() && i.price.is_none() {
        return Err(Error::Invalid(
            "shares given away need their price per share on the gift date".into(),
        ));
    }
    check_settle(i)
}

/// Collects postings and lot records.
struct Builder {
    postings: Vec<PostingInput>,
    lots: Vec<PlannedLot>,
    disposals: Vec<PlannedDisposal>,
    adjustments: Vec<Adjustment>,
}

impl Builder {
    fn post(&mut self, target: Target, security: Option<SecurityId>, amount: Money) {
        let mut p = PostingInput::new(target, amount);
        p.security = security;
        self.postings.push(p);
    }

    fn category(&mut self, conn: &Connection, which: SystemCategory, amount: Money) -> Result<()> {
        let id = categories::system(conn, which)?.id;
        self.post(Target::Category(id), None, amount);
        Ok(())
    }
}

fn neg(m: Money) -> Result<Money> {
    m.checked_neg().ok_or(Error::Overflow("investment posting"))
}

fn sub(a: Money, b: Money) -> Result<Money> {
    a.checked_sub(b)
        .ok_or(Error::Overflow("investment posting"))
}

/// Work out and check everything `input` would write. When editing,
/// `editing` is the stored transaction, whose lot records have already
/// been removed.
pub(crate) fn plan(conn: &Connection, input: &InvInput, editing: Option<&InvTxn>) -> Result<Plan> {
    plan_with(conn, input, editing, false)
}

/// [`plan`]; `carried` allows a closed account (a new book's opening
/// cash and lots, UI-085).
fn plan_with(
    conn: &Connection,
    input: &InvInput,
    editing: Option<&InvTxn>,
    carried: bool,
) -> Result<Plan> {
    let acct = investment_account(conn, input.account)?;
    if acct.status == AccountStatus::Closed && !carried {
        return Err(Error::Invalid(format!(
            "account {:?} is closed",
            acct.fields.name
        )));
    }
    let settings = acct.fields.investment.clone().ok_or_else(|| {
        Error::Invalid(format!("{:?} has no investment settings", acct.fields.name))
    })?;
    check_fields(input)?;
    let action = input.action;
    let a = input.account;
    // A dividend reinvested in the cash is the settlement fund's (INV-010):
    // an account holding money market funds as securities names the fund.
    // An entry already so is left as it is (#112).
    let was_so = editing.is_some_and(|t| t.action.in_cash(t.security));
    if action.in_cash(input.security)
        && settings.mmf_mode == MmfMode::Security
        && !carried
        && !was_so
    {
        return Err(Error::Invalid(format!(
            "{:?} holds money market funds as securities: name the fund the \
             dividend was reinvested in (e.g. VMFXX)",
            acct.fields.name
        )));
    }

    let security: Option<Security> = input
        .security
        .map(|id| securities::get(conn, id))
        .transpose()?;
    if let Some(s) = &security
        && s.fields.security_type == SecurityType::MoneyMarket
        && settings.mmf_mode == MmfMode::Cash
        && action.takes_quantity()
    {
        return Err(Error::Invalid(format!(
            "{:?} keeps money market funds as cash; record {} as cash, or change the \
                 account to hold money market funds as securities",
            acct.fields.name,
            s.label()
        )));
    }

    // Where cash goes (INV-300).
    let cash_account = match settings.cash_mode {
        CashMode::Internal => a,
        CashMode::Linked => {
            let linked = settings.linked_cash_account.ok_or_else(|| {
                Error::Invalid(format!("{:?} has no linked cash account", acct.fields.name))
            })?;
            let l = accounts::get(conn, linked)?;
            let moves_cash = action.cash_direction() != 0 || action.in_cash(input.security);
            if moves_cash && l.status == AccountStatus::Closed {
                return Err(Error::Invalid(format!(
                    "linked cash account {:?} is closed",
                    l.fields.name
                )));
            }
            if matches!(action, InvAction::CashIn | InvAction::CashOut) {
                return Err(Error::Invalid(format!(
                    "{:?} keeps its cash in {:?}; transfer money to or from that account",
                    acct.fields.name, l.fields.name
                )));
            }
            linked
        }
    };

    if action == InvAction::Qcd
        && acct.fields.account_type != crate::accounts::AccountType::TraditionalIra
    {
        return Err(Error::Invalid(format!(
            "a QCD is entered in a traditional IRA, not {:?}",
            acct.fields.name
        )));
    }

    let to = match input.to_account {
        Some(to) => {
            if to == a {
                return Err(Error::Invalid(
                    "shares must go to a different account".into(),
                ));
            }
            let dest = investment_account(conn, to)?;
            if action == InvAction::RothConversion {
                use crate::accounts::AccountType as T;
                if !matches!(
                    acct.fields.account_type,
                    T::TraditionalIra | T::Retirement401k
                ) {
                    return Err(Error::Invalid(format!(
                        "a Roth conversion is entered in a traditional IRA or 401(k), not {:?}",
                        acct.fields.name
                    )));
                }
                if dest.fields.account_type != T::RothIra {
                    return Err(Error::Invalid(format!(
                        "{:?} is not a Roth IRA",
                        dest.fields.name
                    )));
                }
            }
            if dest.status == AccountStatus::Closed {
                return Err(Error::Invalid(format!(
                    "account {:?} is closed",
                    dest.fields.name
                )));
            }
            let dest_mmf = dest.fields.investment.as_ref().map(|i| i.mmf_mode);
            if let Some(s) = &security
                && s.fields.security_type == SecurityType::MoneyMarket
                && dest_mmf == Some(MmfMode::Cash)
            {
                return Err(Error::Invalid(format!(
                    "{:?} keeps money market funds as cash",
                    dest.fields.name
                )));
            }
            Some(to)
        }
        None => None,
    };

    let this = editing.map(|t| t.txn.id);
    // A carried lot takes the place of one already in the holding's
    // history, whose later events then point at it (UI-085).
    if action.affects_lots()
        && !carried
        && let Some(s) = &security
    {
        let mut held = vec![(a, s.id)];
        if let Some(to) = to {
            held.push((to, s.id));
        }
        check_order(conn, &held, input.date, this)?;
    }

    // Lots of this holding open on the trade date. Same-day entries come
    // in entry order, so an edit leaves out lots entered after it that day.
    let open = |s: &Security| -> Result<Vec<OpenLot>> {
        Ok(repo::open_lots(conn, Some(a), Some(s.id), input.date)?
            .into_iter()
            .filter(|l| this.is_none_or(|id| (l.origin_date, l.lot.origin_txn) < (input.date, id)))
            .map(|l| l.open_lot())
            .collect())
    };

    let amount = resolve_amount(input)?;
    let mut b = Builder {
        postings: Vec::new(),
        lots: Vec::new(),
        disposals: Vec::new(),
        adjustments: Vec::new(),
    };
    let mut lot_method = None;
    let cash = Target::Account(cash_account);
    let qty = input.quantity.unwrap_or(Quantity::ZERO);

    match action {
        // Reinvested in the cash: a cash dividend (INV-010).
        InvAction::ReinvestDividend if security.is_none() => {
            b.post(cash, None, amount);
            b.category(conn, SystemCategory::Dividends, neg(amount)?)?;
        }
        InvAction::Buy
        | InvAction::ReinvestDividend
        | InvAction::ReinvestCgShort
        | InvAction::ReinvestCgLong
        | InvAction::SharesAdded => {
            let s = security
                .as_ref()
                .ok_or(Error::Invalid("no security".into()))?;
            let acquired = input.acquired.unwrap_or(input.date);
            if acquired > input.date {
                return Err(Error::Invalid(
                    "the acquisition date is after the transaction date".into(),
                ));
            }
            match action {
                InvAction::Buy => b.post(cash, None, neg(amount)?),
                InvAction::SharesAdded => {}
                _ if amount.is_zero() => {
                    return Err(Error::Invalid("the amount must be more than zero".into()));
                }
                _ => {}
            }
            b.post(Target::Account(a), Some(s.id), amount);
            match action.category() {
                Some(c) => b.category(conn, c, neg(amount)?)?,
                None if action == InvAction::SharesAdded => {
                    b.category(conn, SystemCategory::OpeningBalance, neg(amount)?)?
                }
                None => {}
            }
            b.lots.push(PlannedLot {
                account: a,
                security: s.id,
                acquired,
                quantity: qty,
                basis: amount,
                source: None,
            });
        }
        InvAction::Sell | InvAction::TransferShares | InvAction::SharesRemoved => {
            let s = security
                .as_ref()
                .ok_or(Error::Invalid("no security".into()))?;
            let (method, takes, evened) = choose_lots(
                input,
                s,
                &settings.default_lot_method,
                &open(s)?,
                (action == InvAction::Sell).then_some(amount),
            )?;
            lot_method = Some(method);
            for (lot, delta) in evened {
                b.adjustments.push(Adjustment {
                    lot,
                    kind: AdjustmentKind::Average,
                    quantity_delta: Quantity::ZERO,
                    basis_delta: delta,
                });
            }
            let basis: Money = takes.iter().map(|t| t.basis).sum();
            match action {
                InvAction::Sell => {
                    let proceeds = lots::divide_proceeds(&takes, amount)?;
                    for (t, p) in takes.iter().zip(&proceeds) {
                        b.disposals.push(PlannedDisposal {
                            lot: t.lot,
                            kind: DisposalKind::Sale,
                            quantity: t.quantity,
                            basis: t.basis,
                            proceeds: Some(*p),
                            term: Some(lots::term(t.acquired, input.date)),
                        });
                    }
                    b.post(cash, None, amount);
                    b.post(Target::Account(a), Some(s.id), neg(basis)?);
                    let gain = sub(amount, basis)?;
                    if !gain.is_zero() {
                        b.category(conn, SystemCategory::RealizedGain, neg(gain)?)?;
                    }
                }
                InvAction::TransferShares => {
                    let dest = to.ok_or(Error::Invalid("no receiving account".into()))?;
                    for t in &takes {
                        b.disposals.push(disposal(t, DisposalKind::TransferOut));
                        b.lots.push(PlannedLot {
                            account: dest,
                            security: s.id,
                            acquired: t.acquired,
                            quantity: t.quantity,
                            basis: t.basis,
                            source: Some(t.lot),
                        });
                    }
                    b.post(Target::Account(a), Some(s.id), neg(basis)?);
                    b.post(Target::Account(dest), Some(s.id), basis);
                }
                _ => {
                    for t in &takes {
                        b.disposals.push(disposal(t, DisposalKind::Removed));
                    }
                    b.post(Target::Account(a), Some(s.id), neg(basis)?);
                    match (input.counterpart, input.price) {
                        // Given away: the recipient gets shares × price and
                        // the rest is Opening Balance, not a gain. The
                        // Opening Balance line is kept even at zero, so the
                        // recipient is always the second of three postings
                        // (`InvTxn::to_input`).
                        (Some(to), Some(price)) => {
                            check_counterpart(conn, to, a)?;
                            let value = extended_value(qty, price)?;
                            b.post(to, None, value);
                            b.category(conn, SystemCategory::OpeningBalance, sub(basis, value)?)?;
                        }
                        _ => b.category(conn, SystemCategory::OpeningBalance, basis)?,
                    }
                }
            }
        }
        InvAction::Split => {
            let s = security
                .as_ref()
                .ok_or(Error::Invalid("no security".into()))?;
            let ratio = input
                .split
                .ok_or(Error::Invalid("a split needs its ratio".into()))?;
            for (lot, delta) in lots::split(&open(s)?, ratio.new, ratio.old)? {
                if !delta.is_zero() {
                    b.adjustments.push(Adjustment {
                        lot,
                        kind: AdjustmentKind::Split,
                        quantity_delta: delta,
                        basis_delta: Money::ZERO,
                    });
                }
            }
            b.post(Target::Account(a), Some(s.id), Money::ZERO);
        }
        InvAction::ReturnOfCapital => {
            let s = security
                .as_ref()
                .ok_or(Error::Invalid("no security".into()))?;
            let (cuts, excess) = lots::return_of_capital(&open(s)?, amount)?;
            let mut reduced = Money::ZERO;
            for (lot, cut) in cuts {
                if cut.cents() > 0 {
                    reduced += cut;
                    b.adjustments.push(Adjustment {
                        lot,
                        kind: AdjustmentKind::ReturnOfCapital,
                        quantity_delta: Quantity::ZERO,
                        basis_delta: neg(cut)?,
                    });
                }
            }
            b.post(cash, None, amount);
            b.post(Target::Account(a), Some(s.id), neg(reduced)?);
            if !excess.is_zero() {
                b.category(conn, SystemCategory::RealizedGain, neg(excess)?)?;
            }
        }
        InvAction::CashIn | InvAction::CashOut => {
            let other = input.counterpart.ok_or_else(|| {
                Error::Invalid(
                    "choose the account or category the cash comes from or goes to".into(),
                )
            })?;
            cash_counterpart(conn, other, &acct, action)?;
            if input.payee.is_some() && !is_bank_account(conn, other)? {
                return Err(Error::Invalid(format!(
                    "{} takes a payee only with a checking or savings account",
                    action.label()
                )));
            }
            let signed = if action == InvAction::CashIn {
                amount
            } else {
                neg(amount)?
            };
            b.post(cash, None, signed);
            b.post(other, None, neg(signed)?);
        }
        // INV-075: from the IRA's cash to the charity's category.
        InvAction::Qcd => {
            let Some(Target::Category(c)) = input.counterpart else {
                return Err(Error::Invalid("a QCD goes to a charity's category".into()));
            };
            categories::get(conn, c)?;
            b.post(cash, None, neg(amount)?);
            b.post(Target::Category(c), None, amount);
        }
        InvAction::TrueUp => {
            return Err(Error::Invalid(
                "a lot true-up is made from the broker's lot list (True up lots)".into(),
            ));
        }
        // INV-070: the value converted reaches the Roth IRA; the tax
        // withheld is paid from this account's cash on top of it.
        InvAction::RothConversion => {
            let dest = to.ok_or(Error::Invalid("no Roth IRA".into()))?;
            let conv = input.conversion.unwrap_or_default();
            let overflow = || Error::Overflow("Roth conversion");
            let withheld = conv
                .withheld_federal
                .checked_add(conv.withheld_state)
                .ok_or_else(overflow)?;
            let gross = amount.checked_add(withheld).ok_or_else(overflow)?;
            if conv.nontaxable > gross {
                return Err(Error::Invalid(
                    "the nontaxable part is more than the conversion and the tax withheld".into(),
                ));
            }
            match &security {
                None => {
                    b.post(cash, None, neg(gross)?);
                    b.post(
                        Target::Account(repo::cash_account(conn, dest)?),
                        None,
                        amount,
                    );
                }
                Some(s) => {
                    let (method, takes, evened) =
                        choose_lots(input, s, &settings.default_lot_method, &open(s)?, None)?;
                    lot_method = Some(method);
                    for (lot, delta) in evened {
                        b.adjustments.push(Adjustment {
                            lot,
                            kind: AdjustmentKind::Average,
                            quantity_delta: Quantity::ZERO,
                            basis_delta: delta,
                        });
                    }
                    // Out at basis, no gain (an IRA's sales are not
                    // taxed); in as one new lot at market value, as
                    // brokers record it. Opening Balance takes the
                    // difference, as for a gift of shares.
                    let basis: Money = takes.iter().map(|t| t.basis).sum();
                    for t in &takes {
                        b.disposals.push(disposal(t, DisposalKind::Removed));
                    }
                    b.lots.push(PlannedLot {
                        account: dest,
                        security: s.id,
                        acquired: input.date,
                        quantity: qty,
                        basis: amount,
                        source: None,
                    });
                    b.post(Target::Account(a), Some(s.id), neg(basis)?);
                    b.post(Target::Account(dest), Some(s.id), amount);
                    let rest = sub(basis, amount)?;
                    if !rest.is_zero() {
                        b.category(conn, SystemCategory::OpeningBalance, rest)?;
                    }
                    if !withheld.is_zero() {
                        b.post(cash, None, neg(withheld)?);
                    }
                }
            }
            for w in [conv.withheld_federal, conv.withheld_state] {
                if !w.is_zero() {
                    b.category(conn, SystemCategory::TaxWithheld, w)?;
                }
            }
        }
        InvAction::Dividend
        | InvAction::Interest
        | InvAction::CgDistShort
        | InvAction::CgDistLong
        | InvAction::Fee
        | InvAction::TaxWithholding
        | InvAction::MiscIncome
        | InvAction::MiscExpense => {
            let signed = if action.cash_direction() > 0 {
                amount
            } else {
                neg(amount)?
            };
            b.post(cash, None, signed);
            match input.counterpart {
                Some(Target::Category(c)) => {
                    categories::get(conn, c)?;
                    b.post(Target::Category(c), None, neg(signed)?);
                }
                _ => {
                    let c = action
                        .category()
                        .ok_or(Error::Invalid("no category for this action".into()))?;
                    b.category(conn, c, neg(signed)?)?;
                }
            }
        }
    }

    let mut stored = input.clone();
    if action.disposes() {
        stored.lot_method = lot_method;
    }
    if action == InvAction::RothConversion {
        stored.conversion = Some(input.conversion.unwrap_or_default());
    }
    Ok(Plan {
        txn: TxnInput {
            date: input.date,
            payee: input.payee,
            check_num: String::new(),
            memo: memo(input),
            notes: String::new(),
            postings: b.postings,
        },
        input: stored,
        lot_method,
        lots: b.lots,
        disposals: b.disposals,
        adjustments: b.adjustments,
    })
}

/// The memo to store: a gift of shares with none says what it was, since
/// its Action column reads Shares Removed (INV-060).
fn memo(input: &InvInput) -> String {
    if input.action == InvAction::SharesRemoved
        && input.counterpart.is_some()
        && input.memo.trim().is_empty()
    {
        GIFT_MEMO.to_string()
    } else {
        input.memo.clone()
    }
}

/// Default memo of a gift of shares (INV-060).
const GIFT_MEMO: &str = "Gift / noncash donation";

fn disposal(t: &Take, kind: DisposalKind) -> PlannedDisposal {
    PlannedDisposal {
        lot: t.lot,
        kind,
        quantity: t.quantity,
        basis: t.basis,
        proceeds: None,
        term: None,
    }
}

/// The action's amount: as given, or shares × price for trades.
fn resolve_amount(i: &InvInput) -> Result<Money> {
    if !i.action.takes_amount() {
        return Ok(Money::ZERO);
    }
    let amount = match (i.amount, i.quantity, i.price) {
        (Some(m), _, _) => m,
        (None, Some(q), Some(p))
            if matches!(
                i.action,
                InvAction::Buy
                    | InvAction::Sell
                    | InvAction::ReinvestDividend
                    | InvAction::ReinvestCgShort
                    | InvAction::ReinvestCgLong
            ) =>
        {
            trade_amount(i.action, q, p, i.commission)?
        }
        // A conversion in kind is worth shares × price (INV-070).
        (None, Some(q), Some(p)) if i.action == InvAction::RothConversion => extended_value(q, p)?,
        (None, Some(_), None) if i.action == InvAction::RothConversion => {
            return Err(Error::Invalid(
                "a conversion in kind needs the price per share or the value".into(),
            ));
        }
        _ if i.action.takes_quantity()
            && i.action != InvAction::SharesAdded
            && !i.action.in_cash(i.security) =>
        {
            return Err(Error::Invalid(format!(
                "{} needs a price or an amount",
                i.action.label()
            )));
        }
        _ if i.action == InvAction::SharesAdded => {
            return Err(Error::Invalid("shares added need their cost basis".into()));
        }
        _ => {
            return Err(Error::Invalid(format!(
                "{} needs an amount",
                i.action.label()
            )));
        }
    };
    if amount.is_negative() {
        return Err(Error::Invalid(
            "the commission is more than the sale is worth".into(),
        ));
    }
    // Trades and shares added may be worth nothing (a gift, a worthless
    // sale); reinvestments are checked where they are planned.
    if amount.is_zero() && (!i.action.takes_quantity() || i.action.in_cash(i.security)) {
        return Err(Error::Invalid("the amount must be more than zero".into()));
    }
    Ok(amount)
}

/// Resolve the lot selection method (LOT-100: the sale's own, else the
/// security's, else the account's) and choose the lots. `proceeds` is the
/// sale amount (a sale only). Also returns the basis changes that even
/// the lots out first under average cost (LOT-110); none otherwise.
fn choose_lots(
    input: &InvInput,
    s: &Security,
    account_default: &LotMethod,
    open: &[OpenLot],
    proceeds: Option<Money>,
) -> Result<(LotMethod, Vec<Take>, lots::BasisChanges)> {
    let method = if input.lots.is_empty() {
        input
            .lot_method
            .or(s.fields.default_lot_method)
            .unwrap_or(*account_default)
    } else {
        match input.lot_method {
            None | Some(LotMethod::Specific) => LotMethod::Specific,
            Some(m) => {
                return Err(Error::Invalid(format!(
                    "lots are chosen by hand only with specific identification, not {m}"
                )));
            }
        }
    };
    let quantity = input
        .quantity
        .ok_or(Error::Invalid("no number of shares".into()))?;
    let mut evened = Vec::new();
    let takes = match method {
        LotMethod::Fifo => lots::pick_fifo(open, quantity)?,
        LotMethod::Specific => lots::pick_specific(open, &input.lots, quantity)?,
        LotMethod::Hifo => lots::pick_hifo(open, quantity)?,
        // Without a price (a share transfer or shares removed) there is
        // no gain to minimize: oldest first.
        LotMethod::MinTax => match proceeds {
            Some(p) => lots::pick_min_tax(open, quantity, p, input.date)?,
            None => lots::pick_fifo(open, quantity)?,
        },
        LotMethod::Average => {
            let (changes, even) = lots::average(open)?;
            evened = changes;
            lots::pick_fifo(&even, quantity)?
        }
    };
    Ok((method, takes, evened))
}

/// Is `target` a checking or savings account? Cash moved to or from one
/// may name a payee (INV-300, #175).
pub(crate) fn is_bank_account(conn: &Connection, target: Target) -> Result<bool> {
    use crate::accounts::AccountType as T;
    let Target::Account(id) = target else {
        return Ok(false);
    };
    let kind = accounts::get(conn, id)?.fields.account_type;
    Ok(matches!(kind, T::Checking | T::Savings))
}

/// Cash in or Cash out with `other` (INV-300): any open account or
/// category, or another investment account that keeps its own cash (its
/// register shows the move too). Cash from a traditional
/// IRA or 401(k) into a Roth IRA is a Roth conversion (INV-070), not this.
fn cash_counterpart(
    conn: &Connection,
    other: Target,
    this: &Account,
    action: InvAction,
) -> Result<()> {
    let Target::Account(id) = other else {
        return check_counterpart(conn, other, this.id);
    };
    let acct = accounts::get(conn, id)?;
    if !acct.fields.account_type.is_investment() {
        return check_counterpart(conn, other, this.id);
    }
    if id == this.id {
        return Err(Error::Invalid(
            "cash cannot move from an account to itself".into(),
        ));
    }
    if acct.status == AccountStatus::Closed {
        return Err(Error::Invalid(format!(
            "account {:?} is closed",
            acct.fields.name
        )));
    }
    if let Some(i) = &acct.fields.investment
        && i.cash_mode == CashMode::Linked
    {
        let cash = match i.linked_cash_account {
            Some(l) => accounts::get(conn, l)?.fields.name,
            None => String::new(),
        };
        return Err(Error::Invalid(format!(
            "{:?} keeps its cash in {cash:?}; choose that account",
            acct.fields.name
        )));
    }
    use crate::accounts::AccountType as T;
    let (from, to) = if action == InvAction::CashOut {
        (this, &acct)
    } else {
        (&acct, this)
    };
    if matches!(
        from.fields.account_type,
        T::TraditionalIra | T::Retirement401k
    ) && to.fields.account_type == T::RothIra
    {
        return Err(Error::Invalid(format!(
            "cash from {:?} into the Roth IRA {:?} is a Roth conversion: enter it as Roth \
             conversion in {:?}",
            from.fields.name, to.fields.name, from.fields.name
        )));
    }
    Ok(())
}

fn check_counterpart(conn: &Connection, target: Target, this: AccountId) -> Result<()> {
    match target {
        Target::Account(other) => {
            if other == this {
                return Err(Error::Invalid(
                    "cash cannot move from an account to itself".into(),
                ));
            }
            let acct = accounts::get(conn, other)?;
            if acct.fields.account_type.is_investment() {
                return Err(Error::Invalid(format!(
                    "{:?} is an investment account; move shares to it with Transfer shares",
                    acct.fields.name
                )));
            }
            if acct.status == AccountStatus::Closed {
                return Err(Error::Invalid(format!(
                    "account {:?} is closed",
                    acct.fields.name
                )));
            }
        }
        Target::Category(c) => {
            categories::get(conn, c)?;
        }
    }
    Ok(())
}
