//! Writing a planned Vanguard import as one batch (MIG-080, MIG-205).
//!
//! Every transaction goes through the investment engine. Each runs in
//! its own savepoint: one that fails is listed and leaves nothing
//! behind. The holdings part is checked against the book as it stands
//! after the import, inside the same transaction.

use std::collections::{BTreeMap, HashMap};

use super::parse::Parsed;
use super::plan::{self, Event, Kind, Plan};
use super::{
    ShareOutChoice, VanguardOptions, VgCashCheck, VgHoldingCheck, VgLotsToChoose, VgResult,
};
use crate::accounts::LotMethod;
use crate::date::Clock;
use crate::error::{Error, Result};
use crate::import::{ImportNote, SecurityChoice};
use crate::invest::{self, InvInput};
use crate::ledger::{Cleared, Target};
use crate::money::{Money, Price, Quantity, extended_value};
use crate::persistence::{
    Db, Tx, imports, invest as invest_repo, ledger as ledger_repo, securities, settings,
};
use crate::securities::{SecurityFields, SecurityId};

const UNDONE: &str = "import undone";

pub(super) fn run(
    db: &mut Db,
    clock: &dyn Clock,
    plan: &Plan,
    parsed: &Parsed,
    options: &VanguardOptions,
    batch: &imports::NewBatch,
    dry_run: bool,
) -> Result<VgResult> {
    if !plan.can_write(options) {
        return Ok(VgResult {
            dry_run,
            errors: plan.errors.clone(),
            ..VgResult::default()
        });
    }
    let today = clock.today();
    let mut undone: Option<VgResult> = None;
    let outcome = db.write_import(clock, batch, |tx, id| {
        let mut r = write(tx, plan)?;
        check_holdings(tx, plan, parsed, today, &mut r)?;
        r.dry_run = dry_run;
        let mut errors = plan.errors.clone();
        errors.append(&mut r.errors);
        r.errors = errors;
        if !dry_run && (r.errors.is_empty() || options.skip_errors) {
            imports::commit(tx, id)?;
            r.committed = true;
            r.batch = Some(id);
            Ok(r)
        } else {
            undone = Some(r);
            Err(Error::Invalid(UNDONE.into()))
        }
    });
    match (outcome, undone) {
        (Ok(r), _) => Ok(r),
        (Err(_), Some(r)) => Ok(r),
        (Err(e), None) => Err(e),
    }
}

fn rank(k: Kind) -> u8 {
    match k {
        Kind::CashIn => 0,
        Kind::Dividend => 1,
        Kind::Reinvest => 2,
        Kind::Buy => 3,
        Kind::Sell => 4,
        Kind::ShareOut => 5,
        Kind::ConvOut => 6,
        Kind::CashOut => 7,
        Kind::ConvIn | Kind::Nothing => 8,
    }
}

fn write(tx: &Tx<'_>, plan: &Plan) -> Result<VgResult> {
    let mut r = VgResult::default();

    // Remembered per account: the money source and conversion target.
    for a in &plan.accounts {
        let Some(id) = a.id else { continue };
        let mine = |k: Kind| {
            plan.events
                .iter()
                .any(|e| e.writes() && e.kind == k && plan.accounts[e.acct].id == Some(id))
        };
        if let Some(s) = a.source
            && (mine(Kind::CashIn) || mine(Kind::CashOut))
        {
            settings::set(tx, &plan::source_key(id), &plan::source_text(s))?;
        }
        if let Some(roth) = a.roth
            && mine(Kind::ConvOut)
        {
            settings::set(tx, &plan::roth_key(id), &roth.0.to_string())?;
        }
    }

    let mut sec_ids: Vec<Option<SecurityId>> = vec![None; plan.securities.len()];
    for (i, s) in plan.securities.iter().enumerate() {
        if s.used == 0 {
            continue;
        }
        sec_ids[i] = Some(match &s.choice {
            SecurityChoice::Existing { id } => *id,
            SecurityChoice::Create {
                name,
                ticker,
                security_type,
            } => {
                let mut f = SecurityFields::new(name.clone(), *security_type);
                f.ticker.clone_from(ticker);
                r.securities_created += 1;
                securities::insert(tx, &f)
                    .map_err(|e| Error::Invalid(format!("security {name:?}: {e}")))?
                    .id
            }
        });
    }

    let mut order: Vec<&Event> = plan.events.iter().filter(|e| e.writes()).collect();
    order.sort_by_key(|e| (e.date, rank(e.kind), e.id));
    for e in order {
        let a = &plan.accounts[e.acct];
        let done = tx.savepoint(|| write_event(tx, plan, &sec_ids, e));
        match done {
            Ok(txn) => {
                r.transactions += 1;
                if e.choose_lots
                    && let Some(id) = a.id
                {
                    r.lots_to_choose.push(VgLotsToChoose {
                        account: id,
                        txn,
                        date: e.date,
                        action: e.label(),
                        security: e.ticker.clone().unwrap_or_default(),
                    });
                }
            }
            Err(Error::Database(m)) => {
                return Err(Error::Database(format!(
                    "{m} (import, {} row {})",
                    a.number, e.id
                )));
            }
            Err(err) => r.errors.push(ImportNote {
                line: e.lines.first().copied(),
                account: a.number.clone(),
                message: err.to_string(),
            }),
        }
    }
    Ok(r)
}

fn write_event(
    tx: &Tx<'_>,
    plan: &Plan,
    sec_ids: &[Option<SecurityId>],
    e: &Event,
) -> Result<crate::ledger::TxnId> {
    let a = &plan.accounts[e.acct];
    let (Some(account), Some(action)) = (a.id, e.action()) else {
        return Err(Error::Invalid("nothing to enter".into()));
    };
    let mut i = InvInput::new(account, action, e.date);
    if e.settle != e.date {
        i.settle_date = Some(e.settle);
    }
    let security = e.sec.and_then(|s| sec_ids[s]);
    match e.kind {
        Kind::CashIn | Kind::CashOut => {
            i.amount = Some(e.amount);
            i.counterpart = e.source;
        }
        Kind::Dividend => {
            i.security = e.ticker.as_ref().and(security);
            i.amount = Some(e.amount);
        }
        Kind::Reinvest | Kind::Buy | Kind::Sell => {
            i.security = security;
            i.quantity = Some(e.qty);
            i.amount = Some(e.amount);
            if matches!(e.kind, Kind::Buy | Kind::Sell) {
                i.commission = e.commission;
            }
            i.price = e.price()?;
        }
        Kind::ShareOut => {
            i.security = security;
            i.quantity = Some(e.qty);
            match &e.share_out {
                Some(ShareOutChoice::Transfer { to }) => i.to_account = Some(*to),
                Some(ShareOutChoice::Gift { price, to }) => {
                    i.price = *price;
                    i.counterpart = *to;
                }
                None => return Err(Error::Invalid("no choice for the transfer".into())),
            }
        }
        Kind::ConvOut => {
            i.to_account = a.roth;
            if e.ticker.is_some() {
                i.security = security;
                i.quantity = Some(e.qty);
            }
            i.amount = Some(e.amount);
        }
        Kind::ConvIn | Kind::Nothing => {
            return Err(Error::Invalid("nothing to enter".into()));
        }
    }
    if e.choose_lots {
        i.lot_method = Some(LotMethod::Fifo);
    }
    let t = invest::create(tx, &i)?;
    // Vanguard has settled it: cleared (MIG-205).
    if let Some(cash) = a.cash_account {
        let has_cash = t
            .txn
            .postings
            .iter()
            .any(|p| p.target == Target::Account(cash) && p.security.is_none());
        if has_cash {
            ledger_repo::set_cleared(tx, t.txn.id, cash, Cleared::Cleared)?;
        }
    }
    Ok(t.txn.id)
}

/// The holdings part against the book, after the import (MIG-100).
fn check_holdings(
    tx: &Tx<'_>,
    plan: &Plan,
    parsed: &Parsed,
    today: crate::date::Date,
    r: &mut VgResult,
) -> Result<()> {
    let conn = tx.conn();
    let tickers: HashMap<SecurityId, String> = securities::list(conn)?
        .into_iter()
        .filter_map(|s| s.fields.ticker.map(|t| (s.id, t.to_uppercase())))
        .collect();
    let mmf: Vec<String> = plan
        .securities
        .iter()
        .filter(|s| {
            matches!(
                &s.choice,
                SecurityChoice::Create { security_type, .. }
                    if *security_type == crate::securities::SecurityType::MoneyMarket
            ) || s.existing.as_ref().is_some_and(|x| {
                x.fields.security_type == crate::securities::SecurityType::MoneyMarket
            })
        })
        .map(|s| s.ticker.clone())
        .chain(std::iter::once("VMFXX".to_string()))
        .collect();
    for a in &plan.accounts {
        let (Some(id), Some(cash_account)) = (a.id, a.cash_account) else {
            continue;
        };
        let held: Vec<_> = parsed
            .holdings
            .iter()
            .filter(|h| h.account == a.number)
            .collect();
        if held.is_empty() {
            continue;
        }
        let mut file: BTreeMap<String, i64> = BTreeMap::new();
        let mut file_cash: i64 = 0;
        for h in &held {
            match &h.symbol {
                Some(s) if a.mmf_cash && mmf.contains(s) => {
                    file_cash += cash_of(h.shares)?;
                }
                Some(s) => *file.entry(s.clone()).or_default() += h.shares.raw(),
                None => file_cash += cash_of(h.shares)?,
            }
        }
        let mut book: BTreeMap<String, i64> = BTreeMap::new();
        for l in invest_repo::open_lots(conn, Some(id), None, today)? {
            let t = tickers
                .get(&l.lot.security)
                .cloned()
                .unwrap_or_else(|| format!("#{}", l.lot.security.0));
            *book.entry(t).or_default() += l.open_quantity.raw();
        }
        let mut names: Vec<&String> = file.keys().chain(book.keys()).collect();
        names.sort();
        names.dedup();
        for n in names {
            let f = file.get(n).copied().unwrap_or(0);
            let b = book.get(n).copied().unwrap_or(0);
            if f == 0 && b == 0 {
                continue;
            }
            // The file shows three places at most: within rounding.
            let differs = (f - b).abs() >= 1_000 && !(a.mmf_cash && mmf.contains(n));
            r.holdings.push(VgHoldingCheck {
                account: id,
                number: a.number.clone(),
                security: n.clone(),
                file: Quantity::from_raw(f),
                book: Quantity::from_raw(b),
                differs,
            });
        }
        let book_cash = invest_repo::cash_balance(conn, cash_account, None)?;
        r.cash.push(VgCashCheck {
            account: id,
            number: a.number.clone(),
            file: Money::from_cents(file_cash),
            book: book_cash,
            differs: book_cash.cents() != file_cash,
        });
    }
    Ok(())
}

/// Shares at $1.00 as cents (a holdings line's "shares" of cash).
fn cash_of(q: Quantity) -> Result<i64> {
    Ok(extended_value(q, Price::from_raw(1_000_000))?.cents())
}
