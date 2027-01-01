//! An investment download in QFX or OFX (MIG-208, #109), read into the
//! CSV's rows under Vanguard's type names, so one plan serves both.
//!
//! A reinvestment is a Dividend and its Reinvestment, whether the file
//! gives them as one transaction or two. A buy and a sale
//! of the same amount on one day are an exchange. The settlement fund's
//! buys and sales are sweeps: one that moves the cash of a sale, an
//! income or a deposit (or pays for a purchase or a withdrawal) within
//! five days, one to one or against a day's total, is only the sweep;
//! one that matches nothing also brings the cash in (Funds received) or
//! takes it out (Withdrawal), as Vanguard's CSV writes it. Vanguard's
//! cash deposit, a bank sweep, is the cash itself: its buys and sales
//! are sweeps with no fund, and its interest is cash. Each row
//! keeps its FITID, so a later download leaves out what an import took.

use std::collections::HashMap;

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::{Decimal, RoundingStrategy};

use super::parse::{BadLine, Fitid, Holding, Parsed, Row};
use super::plan::{SETTLEMENT_FUNDS, WINDOW, days};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::import::ofx_invest::{self, InvPosition, InvSecurity, InvStatement, InvTxn};
use crate::money::{Money, Price, Quantity};

/// Read one file's text into `out`, numbering rows from `next_id`.
pub(super) fn read(text: &str, file: usize, next_id: &mut i64, out: &mut Parsed) -> Result<()> {
    let f = ofx_invest::parse(text).map_err(Error::Invalid)?;
    for p in &f.problems {
        out.bad.push(BadLine {
            file,
            line: p.line,
            account: p.account.clone(),
            message: p.message.clone(),
        });
    }
    for s in &f.statements {
        statement(s, &f.securities, file, next_id, out);
    }
    Ok(())
}

fn money(d: Decimal) -> Result<Money> {
    Money::from_decimal(d)?.within_limit()
}

fn scaled(d: Decimal) -> Result<i64> {
    d.checked_mul(Decimal::from(1_000_000))
        .map(|v| v.round_dp_with_strategy(0, RoundingStrategy::MidpointNearestEven))
        .and_then(|v| v.to_i64())
        .ok_or(Error::Overflow("QFX number"))
}

fn places(d: Decimal) -> u32 {
    d.scale().min(6)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Class {
    Buy,
    Sell,
    Reinvest,
    Income,
    Bank,
    Transfer,
    Other,
}

fn class(kind: &str) -> Class {
    match kind {
        "REINVEST" => Class::Reinvest,
        "INCOME" => Class::Income,
        "INVBANKTRAN" => Class::Bank,
        "TRANSFER" => Class::Transfer,
        k if k.starts_with("BUY") => Class::Buy,
        k if k.starts_with("SELL") => Class::Sell,
        _ => Class::Other,
    }
}

/// What a transaction's ticker was found to be.
struct Item<'a> {
    t: &'a InvTxn,
    date: Date,
    class: Class,
    ticker: Option<String>,
    name: String,
    /// The settlement fund, or the cash deposit.
    settlement: bool,
    /// Vanguard's cash deposit: the cash itself, with no ticker.
    deposit: bool,
    /// Cash the transaction moved, in cents, positive.
    cash: i64,
    exchange: bool,
    /// A sweep that matched the cash it moves.
    matched: bool,
    /// An income and a reinvestment of it, listed as two transactions.
    paired: bool,
    /// Its signs go against its type: it takes back another transaction.
    reversed: bool,
}

/// Whether a transaction's signs go against its type. Brokers differ in
/// the sign of a total or of units sold, so a purchase goes by its units
/// and a sale by both.
fn reversed(class: Class, t: &InvTxn) -> bool {
    let units = t.units.unwrap_or_default();
    let total = t.total.unwrap_or_default();
    match class {
        Class::Buy | Class::Reinvest => units < Decimal::ZERO,
        Class::Sell => total < Decimal::ZERO && units > Decimal::ZERO,
        Class::Income => total < Decimal::ZERO,
        Class::Transfer => {
            t.tferaction != "OUT" && t.total.or(t.units).unwrap_or_default() < Decimal::ZERO
        }
        Class::Bank | Class::Other => false,
    }
}

/// A transaction whose cash a sweep may move.
struct Cand {
    date: Date,
    cents: i64,
    used: bool,
}

/// Whether a security is Vanguard's cash deposit: named so, with its id
/// or nothing for a ticker. Other funds may have their id for a ticker.
fn is_deposit(secid: &str, ticker: Option<&str>, name: &str) -> bool {
    ticker.is_none_or(|t| t == secid) && name.to_uppercase().contains("CASH DEPOSIT")
}

/// Match a sweep of `cents` on `date` to one candidate of that amount
/// within the window, the nearest first; else to all of one day's
/// unused candidates whose total it is.
fn sweep_matches(date: Date, cents: i64, cands: &mut [Cand]) -> bool {
    let one = cands
        .iter()
        .enumerate()
        .filter(|(_, c)| !c.used && c.cents == cents && days(c.date, date) <= WINDOW)
        .min_by_key(|(i, c)| (days(c.date, date), *i))
        .map(|(i, _)| i);
    if let Some(i) = one {
        cands[i].used = true;
        return true;
    }
    let mut dates: Vec<Date> = cands
        .iter()
        .filter(|c| !c.used && days(c.date, date) <= WINDOW)
        .map(|c| c.date)
        .collect();
    dates.sort_by_key(|&d| (days(d, date), d));
    dates.dedup();
    for d in dates {
        let total: i64 = cands
            .iter()
            .filter(|c| !c.used && c.date == d)
            .map(|c| c.cents)
            .sum();
        if total == cents {
            for c in cands.iter_mut().filter(|c| !c.used && c.date == d) {
                c.used = true;
            }
            return true;
        }
    }
    false
}

/// Pair each reinvestment with an income listed by itself: the same fund
/// and amount, nothing withheld, the reinvestment dated from the income's
/// trade date to its settlement date, the nearest first (#126).
fn pair_reinvestments(items: &mut [Item<'_>]) {
    let mut order: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].class == Class::Reinvest && items[i].cash != 0 && !items[i].reversed)
        .collect();
    order.sort_by_key(|&i| (items[i].date, i));
    for i in order {
        let re = &items[i];
        let income = items
            .iter()
            .enumerate()
            .filter(|(_, d)| {
                d.class == Class::Income
                    && !d.paired
                    && d.ticker == re.ticker
                    && d.cash == re.cash
                    && d.t.withholding.is_zero()
                    && d.t.total.is_some_and(|t| t > Decimal::ZERO)
                    && d.date <= re.date
                    && re.date <= d.t.settle.unwrap_or(d.date).max(d.date)
            })
            .min_by_key(|(j, d)| (days(re.date, d.date), *j))
            .map(|(j, _)| j);
        if let Some(j) = income {
            items[i].paired = true;
            items[j].paired = true;
        }
    }
}

/// Match what is left: a run of sweeps of one `class` that together move
/// the cash of a run of transactions, each in date order, all within the
/// window, the totals equal; the shortest runs first (#126).
fn match_runs(items: &mut [Item<'_>], class: Class, pool: &mut [Cand]) {
    let mut sweeps: Vec<usize> = (0..items.len())
        .filter(|&i| items[i].settlement && items[i].class == class && !items[i].matched)
        .collect();
    sweeps.sort_by_key(|&i| (items[i].date, i));
    let mut cands: Vec<usize> = (0..pool.len()).filter(|&i| !pool[i].used).collect();
    cands.sort_by_key(|&i| (pool[i].date, i));
    // Each run within the window: its places, dates and total.
    let runs = |entries: &[(Date, i64)]| {
        let mut out: Vec<(usize, usize, Date, Date, i64)> = Vec::new();
        for a in 0..entries.len() {
            let mut sum = 0;
            for (b, &(date, cents)) in entries.iter().enumerate().skip(a) {
                if days(entries[a].0, date) > WINDOW {
                    break;
                }
                sum += cents;
                out.push((a, b, entries[a].0, date, sum));
            }
        }
        out
    };
    let moved = runs(
        &sweeps
            .iter()
            .map(|&i| (items[i].date, items[i].cash))
            .collect::<Vec<_>>(),
    );
    let mut by_total: HashMap<i64, Vec<(usize, usize, Date, Date)>> = HashMap::new();
    for (c, d, first, last, sum) in runs(
        &cands
            .iter()
            .map(|&i| (pool[i].date, pool[i].cents))
            .collect::<Vec<_>>(),
    ) {
        by_total.entry(sum).or_default().push((c, d, first, last));
    }
    let mut found: Vec<(usize, usize, usize, usize, usize)> = Vec::new();
    for (a, b, first, last, sum) in moved {
        for &(c, d, cf, cl) in by_total.get(&sum).into_iter().flatten() {
            if days(first.min(cf), last.max(cl)) <= WINDOW {
                found.push((b - a + d - c, a, b, c, d));
            }
        }
    }
    found.sort_unstable();
    for (_, a, b, c, d) in found {
        let free = sweeps[a..=b].iter().all(|&i| !items[i].matched)
            && cands[c..=d].iter().all(|&i| !pool[i].used);
        if free {
            for &i in &sweeps[a..=b] {
                items[i].matched = true;
            }
            for &i in &cands[c..=d] {
                pool[i].used = true;
            }
        }
    }
}

/// Match what is left: a sweep of the settlement fund and the opposite
/// one of the cash deposit, of one amount within the window, the nearest
/// first, are money moved between the two.
fn match_moves(items: &mut [Item<'_>]) {
    for i in 0..items.len() {
        let it = &items[i];
        let other = match it.class {
            Class::Buy => Class::Sell,
            Class::Sell => Class::Buy,
            _ => continue,
        };
        if !it.deposit || it.matched {
            continue;
        }
        let fund = items
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                f.settlement
                    && !f.deposit
                    && !f.matched
                    && f.class == other
                    && f.cash == it.cash
                    && days(f.date, it.date) <= WINDOW
            })
            .min_by_key(|(j, f)| (days(f.date, it.date), *j))
            .map(|(j, _)| j);
        if let Some(j) = fund {
            items[i].matched = true;
            items[j].matched = true;
        }
    }
}

fn statement(
    s: &InvStatement,
    securities: &HashMap<String, InvSecurity>,
    file: usize,
    next_id: &mut i64,
    out: &mut Parsed,
) {
    let account = s.acct_id.clone();
    let key = s.key();
    let bad = |out: &mut Parsed, line: usize, message: String| {
        out.bad.push(BadLine {
            file,
            line,
            account: account.clone(),
            message,
        });
    };
    let lookup = |secid: &str| -> (Option<String>, String) {
        match securities.get(secid) {
            Some(i) if !i.ticker.is_empty() => (Some(i.ticker.clone()), i.name.clone()),
            Some(i) => (None, i.name.clone()),
            None => (None, secid.to_string()),
        }
    };

    let mut items: Vec<Item<'_>> = Vec::new();
    for t in &s.txns {
        let Some(date) = t.trade else { continue };
        let class = class(&t.kind);
        let (ticker, name, deposit) = match &t.secid {
            Some(id) => {
                let (ticker, name) = lookup(id);
                if is_deposit(id, ticker.as_deref(), &name) {
                    (None, name, true)
                } else if ticker.is_none() {
                    bad(
                        out,
                        t.line,
                        format!(
                            "{} {}: security {id} has no ticker in the file",
                            t.kind, t.fitid
                        ),
                    );
                    continue;
                } else {
                    (ticker, name, false)
                }
            }
            None => (None, "CASH".to_string(), false),
        };
        let total = t.total.unwrap_or_default();
        let cash = match class {
            Class::Income => total - t.withholding,
            _ => total,
        };
        let cash = match money(cash.abs()) {
            Ok(m) => m.cents(),
            Err(e) => {
                bad(out, t.line, e.to_string());
                continue;
            }
        };
        let settlement = deposit
            || ticker
                .as_deref()
                .is_some_and(|tk| SETTLEMENT_FUNDS.contains(&tk));
        // A sweep taken back is a sweep the other way.
        let mut reversed = reversed(class, t);
        let class = match class {
            Class::Buy if settlement && reversed => Class::Sell,
            Class::Sell if settlement && reversed => Class::Buy,
            c => c,
        };
        if settlement && matches!(class, Class::Buy | Class::Sell) {
            reversed = false;
        }
        items.push(Item {
            t,
            date,
            class,
            ticker,
            name,
            settlement,
            deposit,
            cash,
            exchange: false,
            matched: false,
            paired: false,
            reversed,
        });
    }

    pair_reinvestments(&mut items);

    // Exchanges: a sale and a purchase of other funds, one day, one
    // amount.
    for i in 0..items.len() {
        if items[i].class != Class::Sell
            || items[i].settlement
            || items[i].exchange
            || items[i].reversed
        {
            continue;
        }
        let buy = (0..items.len()).find(|&j| {
            let b = &items[j];
            b.class == Class::Buy
                && !b.settlement
                && !b.exchange
                && !b.reversed
                && b.date == items[i].date
                && b.cash == items[i].cash
        });
        if let Some(j) = buy {
            items[i].exchange = true;
            items[j].exchange = true;
        }
    }

    // Sweeps.
    let cands = |inflow: bool, items: &[Item<'_>]| -> Vec<Cand> {
        items
            .iter()
            .enumerate()
            .filter(|(_, it)| {
                // The settlement fund's own dividend is paid in cash and
                // swept in like any other.
                (!it.settlement || it.class == Class::Income)
                    && !it.exchange
                    && !it.paired
                    && it.cash != 0
                    && if inflow {
                        (matches!(it.class, Class::Sell | Class::Income) && !it.reversed)
                            || (it.class == Class::Buy && it.reversed)
                            || (it.class == Class::Bank
                                && it.t.total.unwrap_or_default() > Decimal::ZERO)
                    } else {
                        (it.class == Class::Buy && !it.reversed)
                            || (matches!(it.class, Class::Sell | Class::Income) && it.reversed)
                            || (it.class == Class::Bank
                                && it.t.total.unwrap_or_default() < Decimal::ZERO)
                    }
            })
            .map(|(_, it)| Cand {
                date: it.date,
                cents: it.cash,
                used: false,
            })
            .collect()
    };
    let mut inflows = cands(true, &items);
    let mut outflows = cands(false, &items);
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|&i| (items[i].date, i));
    for i in order {
        let it = &items[i];
        if !it.settlement || !matches!(it.class, Class::Buy | Class::Sell) {
            continue;
        }
        let pool = if it.class == Class::Buy {
            &mut inflows
        } else {
            &mut outflows
        };
        let matched = sweep_matches(it.date, it.cash, pool);
        items[i].matched = matched;
    }
    // A transaction whose cash came through several sweeps: a run of
    // them, in date order, within the window, adding up to it.
    for (class, pool) in [(Class::Buy, &mut inflows), (Class::Sell, &mut outflows)] {
        for c in pool.iter_mut().filter(|c| !c.used) {
            let mut near: Vec<usize> = (0..items.len())
                .filter(|&i| {
                    let it = &items[i];
                    it.settlement
                        && it.class == class
                        && !it.matched
                        && days(it.date, c.date) <= WINDOW
                })
                .collect();
            near.sort_by_key(|&i| (items[i].date, i));
            let run = (0..near.len()).find_map(|a| {
                let mut sum = 0;
                for b in a..near.len() {
                    sum += items[near[b]].cash;
                    if sum == c.cents && b > a {
                        return Some(a..=b);
                    }
                    if sum >= c.cents {
                        break;
                    }
                }
                None
            });
            if let Some(run) = run {
                c.used = true;
                for &i in &near[run] {
                    items[i].matched = true;
                }
            }
        }
    }

    match_runs(&mut items, Class::Buy, &mut inflows);
    match_runs(&mut items, Class::Sell, &mut outflows);
    match_moves(&mut items);

    for it in &items {
        match rows(it, &key, &account, file) {
            Ok(rows) => {
                for mut r in rows {
                    r.id = *next_id;
                    *next_id += 1;
                    out.rows.push(r);
                }
            }
            Err(e) => bad(out, it.t.line, e.to_string()),
        }
    }

    // AVAILCASH is the money in the settlement fund or the bank sweep,
    // which the file also lists as a position (the CSV lists it once).
    // The position worth exactly the cash is that money: a sweep with no
    // ticker gives way to the cash line; a settlement fund stays and the
    // cash line takes the rest. Vanguard's cash deposit is cash whatever
    // AVAILCASH says, never a fund (#174).
    let value = |p: &InvPosition| {
        p.units
            .checked_mul(p.unit_price.unwrap_or(Decimal::ONE))
            .and_then(|v| money(v).ok())
            .map(|m| m.cents())
    };
    let cash_cents = s.cash.and_then(|c| money(c).ok()).map(|m| m.cents());
    let worth_cash = |p: &InvPosition| cash_cents.is_some_and(|c| c != 0 && value(p) == Some(c));
    let settlement = |p: &InvPosition| {
        lookup(&p.secid)
            .0
            .is_some_and(|t| SETTLEMENT_FUNDS.contains(&t.as_str()))
    };
    // Vanguard gives its cash deposit its id for a ticker.
    let no_ticker = |p: &InvPosition| lookup(&p.secid).0.is_none_or(|t| t == p.secid);
    let is_deposit = |p: &InvPosition| {
        let (ticker, name) = lookup(&p.secid);
        is_deposit(&p.secid, ticker.as_deref(), &name)
    };
    // In cents; `None` when the file lists no deposit.
    let deposit = s
        .positions
        .iter()
        .filter(|p| is_deposit(p))
        .filter_map(value)
        .fold(None, |sum: Option<i64>, v| {
            Some(sum.unwrap_or(0).saturating_add(v))
        });
    let deposit_is_cash = deposit.is_some() && deposit == cash_cents;
    let sweep = s
        .positions
        .iter()
        .position(|p| !is_deposit(p) && no_ticker(p) && worth_cash(p))
        .or_else(|| {
            s.positions
                .iter()
                .position(|p| settlement(p) && worth_cash(p))
        })
        .filter(|_| !deposit_is_cash);
    let mut cash = s.cash;
    if let Some(d) = deposit.filter(|_| !deposit_is_cash) {
        let c = cash_cents.unwrap_or(0);
        if sweep.is_none() && c < d && unsettled_purchases(&items, s.as_of) == Some(d - c) {
            out.holdings_notes.push(BadLine {
                file,
                line: s.cash_line,
                account: account.clone(),
                message: format!(
                    "the cash deposit still holds {} for purchases not settled yet: cash is \
                     checked without it",
                    Money::from_cents(d - c)
                ),
            });
        } else if sweep.is_some() || c < d {
            // Another position is the available cash, or nothing explains
            // the difference: the cash check shows it.
            cash = Some(Decimal::new(d, 2));
        }
    }
    for (i, p) in s.positions.iter().enumerate() {
        let (ticker, name) = lookup(&p.secid);
        if is_deposit(p) {
            if value(p).is_none() {
                bad(out, p.line, format!("{name}: its amount is too large"));
            }
            continue;
        }
        if Some(i) == sweep {
            if no_ticker(p) {
                continue;
            }
            if deposit.is_none() {
                cash = Some(Decimal::ZERO);
            }
        }
        let read = || -> Result<Holding> {
            Ok(Holding {
                file,
                line: p.line,
                account: account.clone(),
                name: name.clone(),
                as_of: s.as_of,
                // A fund the file gives no ticker for is listed by its
                // id, never taken for cash.
                symbol: Some(ticker.clone().unwrap_or_else(|| p.secid.clone())),
                shares: Quantity::from_raw(scaled(p.units)?),
                price: match p.unit_price {
                    Some(d) if d > Decimal::ZERO => Some(Price::from_raw(scaled(d)?)),
                    _ => None,
                },
            })
        };
        match read() {
            Ok(h) => out.holdings.push(h),
            Err(e) => bad(out, p.line, e.to_string()),
        }
    }
    if let Some(c) = cash {
        match scaled(c) {
            Ok(raw) => out.holdings.push(Holding {
                file,
                line: s.cash_line,
                account: account.clone(),
                name: "CASH".into(),
                as_of: s.as_of,
                symbol: None,
                shares: Quantity::from_raw(raw),
                price: None,
            }),
            Err(e) => bad(out, s.cash_line, e.to_string()),
        }
    }
}

/// What the purchases traded by the holdings' day and not settled before
/// it cost, in cents; `None` with no day, or none of them.
fn unsettled_purchases(items: &[Item<'_>], as_of: Option<Date>) -> Option<i64> {
    let as_of = as_of?;
    let costs: Vec<i64> = items
        .iter()
        .filter(|it| {
            it.class == Class::Buy
                && !it.settlement
                && !it.reversed
                && it.date <= as_of
                && it.t.settle.is_some_and(|d| d >= as_of)
        })
        .map(|it| it.cash)
        .collect();
    (!costs.is_empty()).then(|| costs.iter().sum())
}

/// The rows one transaction makes, in Vanguard's CSV signs; one that
/// takes back another has the opposite signs, and is not entered.
fn rows(it: &Item<'_>, key: &str, account: &str, file: usize) -> Result<Vec<Row>> {
    let mut out = plain_rows(it, key, account, file)?;
    // Income has its own sign already.
    let signed = |r: &Row| it.class == Class::Income && r.kind == "Dividend";
    if it.reversed {
        for r in out.iter_mut().filter(|r| !signed(r)) {
            r.shares = Quantity::from_raw(-r.shares.raw());
            r.principal = Money::from_cents(-r.principal.cents());
            r.net = Money::from_cents(-r.net.cents());
        }
    }
    Ok(out)
}

fn plain_rows(it: &Item<'_>, key: &str, account: &str, file: usize) -> Result<Vec<Row>> {
    let t = it.t;
    let settle = t.settle.unwrap_or(it.date).max(it.date);
    let units = t.units.unwrap_or_default().abs();
    let price = t.unit_price.unwrap_or_default();
    let fees = money(t.commission + t.fees + t.load)?;
    let total = money(t.total.unwrap_or_default().abs())?;
    let neg = |m: Money| Money::from_cents(-m.cents().abs());
    let row = |kind: &str,
               symbol: Option<String>,
               shares: Decimal,
               principal: Money,
               net: Money,
               fees: Money,
               suffix: &str|
     -> Result<Row> {
        Ok(Row {
            id: 0,
            file,
            line: t.line,
            account: account.to_string(),
            trade: it.date,
            settle,
            kind: kind.to_string(),
            name: if symbol.is_some() {
                it.name.clone()
            } else {
                "CASH".into()
            },
            symbol,
            shares: Quantity::from_raw(scaled(shares)?),
            shares_places: places(shares),
            price: Price::from_raw(scaled(price)?),
            principal,
            fees,
            net,
            fitid: (!t.fitid.is_empty()).then(|| Fitid {
                key: key.to_string(),
                id: format!("{}{suffix}", t.fitid),
            }),
        })
    };
    let tk = || it.ticker.clone();
    let mut out = Vec::new();
    match it.class {
        Class::Buy if it.settlement => {
            if !it.matched {
                out.push(row(
                    "Funds received",
                    None,
                    Decimal::ZERO,
                    total,
                    total,
                    Money::ZERO,
                    "#cash",
                )?);
            }
            out.push(row(
                "Sweep in",
                tk(),
                units,
                neg(total),
                neg(total),
                Money::ZERO,
                "",
            )?);
        }
        Class::Sell if it.settlement => {
            out.push(row(
                "Sweep out",
                tk(),
                -units,
                total,
                total,
                Money::ZERO,
                "",
            )?);
            if !it.matched {
                out.push(row(
                    "Withdrawal",
                    None,
                    Decimal::ZERO,
                    neg(total),
                    neg(total),
                    Money::ZERO,
                    "#cash",
                )?);
            }
        }
        Class::Buy => {
            let net = if t.total.is_some() {
                neg(total)
            } else {
                let worth = units
                    .checked_mul(price)
                    .ok_or_else(|| Error::Invalid("its amount is too large".into()))?;
                neg(money(worth)?
                    .checked_add(fees)
                    .ok_or(Error::Overflow("QFX amount"))?)
            };
            let principal = Money::from_cents(net.cents() + fees.cents());
            let kind = if it.exchange { "Buy (exchange)" } else { "Buy" };
            out.push(row(kind, tk(), units, principal, net, fees, "")?);
        }
        Class::Sell => {
            let withheld = money(t.withholding.abs())?;
            let net = Money::from_cents(total.cents() + withheld.cents());
            let principal = Money::from_cents(net.cents() + fees.cents());
            let kind = if it.exchange {
                "Sell (exchange)"
            } else {
                "Sell"
            };
            out.push(row(kind, tk(), -units, principal, net, fees, "")?);
            if withheld != Money::ZERO {
                out.push(row(
                    "Tax withheld",
                    None,
                    Decimal::ZERO,
                    neg(withheld),
                    neg(withheld),
                    Money::ZERO,
                    "#tax",
                )?);
            }
        }
        Class::Reinvest => {
            // A paired one's Dividend is the income listed by itself.
            if !it.paired {
                out.push(row(
                    "Dividend",
                    tk(),
                    Decimal::ZERO,
                    total,
                    total,
                    Money::ZERO,
                    "#div",
                )?);
            }
            // Interest added to the cash deposit is already cash.
            if it.deposit {
                return Ok(out);
            }
            out.push(row(
                "Reinvestment",
                tk(),
                units,
                neg(total),
                neg(total),
                Money::ZERO,
                "",
            )?);
        }
        Class::Income => {
            let gross = money(t.total.unwrap_or_default())?;
            out.push(row(
                "Dividend",
                tk(),
                Decimal::ZERO,
                gross,
                gross,
                Money::ZERO,
                "",
            )?);
            let withheld = money(t.withholding.abs())?;
            if withheld != Money::ZERO {
                out.push(row(
                    "Tax withheld",
                    None,
                    Decimal::ZERO,
                    neg(withheld),
                    neg(withheld),
                    Money::ZERO,
                    "#tax",
                )?);
            }
        }
        Class::Bank => {
            let signed = money(t.total.unwrap_or_default())?;
            let kind = if signed.cents() < 0 {
                "Withdrawal"
            } else {
                "Funds received"
            };
            out.push(row(
                kind,
                None,
                Decimal::ZERO,
                signed,
                signed,
                Money::ZERO,
                "",
            )?);
        }
        Class::Transfer if it.ticker.is_some() => {
            if t.tferaction == "OUT" {
                out.push(row(
                    "Transfer (outgoing)",
                    tk(),
                    -units,
                    Money::ZERO,
                    Money::ZERO,
                    Money::ZERO,
                    "",
                )?);
            } else {
                let value = match t.avg_cost_basis {
                    Some(b) => money(b.abs())?,
                    None => money(units * price)?,
                };
                out.push(row(
                    "Shares received",
                    tk(),
                    units,
                    value,
                    value,
                    Money::ZERO,
                    "",
                )?);
            }
        }
        Class::Transfer => {
            let amount = money(t.total.or(t.units).unwrap_or_default().abs())?;
            if t.tferaction == "OUT" {
                out.push(row(
                    "Withdrawal",
                    None,
                    Decimal::ZERO,
                    neg(amount),
                    neg(amount),
                    Money::ZERO,
                    "",
                )?);
            } else {
                out.push(row(
                    "Funds received",
                    None,
                    Decimal::ZERO,
                    amount,
                    amount,
                    Money::ZERO,
                    "",
                )?);
            }
        }
        Class::Other => {
            let signed = money(t.total.unwrap_or_default())?;
            let shares = t.units.unwrap_or_default();
            out.push(row(
                &format!("QFX: {}", t.kind),
                tk(),
                shares,
                signed,
                signed,
                fees,
                "",
            )?);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head(body: &str, positions: &str, seclist: &str) -> String {
        format!(
            "OFXHEADER:100\nDATA:OFXSGML\n\n<OFX><INVSTMTMSGSRSV1><INVSTMTTRNRS><INVSTMTRS>\
             <CURDEF>USD<INVACCTFROM><BROKERID>vanguard.com<ACCTID>11112222</INVACCTFROM>\
             <INVTRANLIST>\n{body}</INVTRANLIST>\n<INVPOSLIST>{positions}</INVPOSLIST>\
             <INVBAL><AVAILCASH>0.00</INVBAL></INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1>\
             <SECLISTMSGSRSV1><SECLIST>{seclist}</SECLIST></SECLISTMSGSRSV1></OFX>"
        )
    }

    const SECS: &str = "<MFINFO><SECINFO><SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID>\
        <SECNAME>Example Fund A<TICKER>EXA</SECINFO></MFINFO>\
        <MFINFO><SECINFO><SECID><UNIQUEID>FUNDB<UNIQUEIDTYPE>CUSIP</SECID>\
        <SECNAME>Example Fund B<TICKER>EXB</SECINFO></MFINFO>\
        <MFINFO><SECINFO><SECID><UNIQUEID>SETTLE<UNIQUEIDTYPE>CUSIP</SECID>\
        <SECNAME>Federal Money Market<TICKER>VMFXX</SECINFO></MFINFO>";

    fn trade(
        kind: &str,
        inner: &str,
        fitid: &str,
        day: &str,
        sec: &str,
        units: &str,
        total: &str,
    ) -> String {
        format!(
            "<{kind}><{inner}><INVTRAN><FITID>{fitid}<DTTRADE>202603{day}<DTSETTLE>202603{day}</INVTRAN>\
             <SECID><UNIQUEID>{sec}<UNIQUEIDTYPE>CUSIP</SECID><UNITS>{units}<UNITPRICE>1\
             <TOTAL>{total}</{inner}></{kind}>\n"
        )
    }

    fn bank(fitid: &str, day: &str, amount: &str) -> String {
        format!(
            "<INVBANKTRAN><STMTTRN><TRNTYPE>OTHER<DTPOSTED>202603{day}<TRNAMT>{amount}\
             <FITID>{fitid}<NAME>Bank</STMTTRN><SUBACCTFUND>CASH</INVBANKTRAN>\n"
        )
    }

    fn read_all(text: &str) -> Parsed {
        let mut out = Parsed::default();
        let mut id = 1;
        read(text, 0, &mut id, &mut out).unwrap();
        out
    }

    fn kinds(p: &Parsed) -> Vec<(String, Option<String>, String, String)> {
        p.rows
            .iter()
            .map(|r| {
                (
                    r.kind.clone(),
                    r.symbol.clone(),
                    r.net.to_string(),
                    r.fitid.as_ref().map_or(String::new(), |f| f.id.clone()),
                )
            })
            .collect()
    }

    fn k(
        kind: &str,
        sym: Option<&str>,
        net: &str,
        fitid: &str,
    ) -> (String, Option<String>, String, String) {
        (
            kind.into(),
            sym.map(str::to_string),
            net.parse::<Money>().unwrap().to_string(),
            fitid.into(),
        )
    }

    #[test]
    fn a_reinvestment_is_a_dividend_and_its_reinvestment() {
        let body = "<REINVEST><INVTRAN><FITID>R1<DTTRADE>20260310</INVTRAN>\
            <SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
            <TOTAL>-25.00<UNITS>0.250<UNITPRICE>100</REINVEST>\n";
        let p = read_all(&head(body, "", SECS));
        assert!(p.bad.is_empty(), "{:?}", p.bad);
        assert_eq!(
            kinds(&p),
            vec![
                k("Dividend", Some("EXA"), "25", "R1#div"),
                k("Reinvestment", Some("EXA"), "-25", "R1"),
            ]
        );
        let re = &p.rows[1];
        assert_eq!(re.shares, "0.25".parse().unwrap());
        assert_eq!(re.shares_places, 3);
        assert_eq!(re.price, "100".parse().unwrap());
        assert_eq!(re.fitid.as_ref().unwrap().key, "vanguard.com|11112222");
        assert_eq!(re.name, "Example Fund A");
    }

    #[test]
    fn sweeps_that_move_a_sale_or_pay_a_purchase_are_only_sweeps() {
        let body = [
            // A sale swept into the settlement fund three days later.
            trade("SELLMF", "INVSELL", "S1", "02", "FUNDA", "-10", "500.00"),
            trade("BUYMF", "INVBUY", "W1", "05", "SETTLE", "500", "-500.00"),
            // A purchase paid from it.
            trade("BUYMF", "INVBUY", "B1", "09", "FUNDB", "4", "-300.00"),
            trade("SELLMF", "INVSELL", "W2", "09", "SETTLE", "-300", "300.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", SECS));
        assert_eq!(
            kinds(&p),
            vec![
                k("Sell", Some("EXA"), "500", "S1"),
                k("Sweep in", Some("VMFXX"), "-500", "W1"),
                k("Buy", Some("EXB"), "-300", "B1"),
                k("Sweep out", Some("VMFXX"), "300", "W2"),
            ]
        );
        assert_eq!(p.rows[0].shares, "-10".parse().unwrap());
    }

    #[test]
    fn a_settlement_fund_also_listed_by_its_id_is_still_the_settlement_fund() {
        // Vanguard adds an entry for one transaction, its id for ticker.
        let secs = format!(
            "{SECS}<MFINFO><SECINFO><SECID><UNIQUEID>SETTLE<UNIQUEIDTYPE>CUSIP</SECID>\
             <SECNAME>Federal Money Market<TICKER>SETTLE</SECINFO></MFINFO>"
        );
        let body = [
            trade("SELLMF", "INVSELL", "S1", "02", "FUNDA", "-10", "500.00"),
            trade("BUYMF", "INVBUY", "W1", "03", "SETTLE", "500", "-500.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", &secs));
        assert_eq!(
            kinds(&p),
            vec![
                k("Sell", Some("EXA"), "500", "S1"),
                k("Sweep in", Some("VMFXX"), "-500", "W1"),
            ]
        );
    }

    #[test]
    fn a_withdrawal_paid_by_two_sweeps_and_the_money_markets_own_dividend_swept_in_are_only_sweeps()
    {
        let body = [
            // A withdrawal of 1,005.00 paid by sweeps on two days.
            bank("K1", "09", "-1005.00"),
            trade(
                "SELLMF", "INVSELL", "W1", "09", "SETTLE", "-1000", "1000.00",
            ),
            // The money market's dividend, paid in cash, then swept in;
            // the second sweep out pays the rest of the withdrawal.
            "<INCOME><INVTRAN><FITID>I1<DTTRADE>20260310</INVTRAN>\
             <SECID><UNIQUEID>SETTLE<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
             <TOTAL>5.00<SUBACCTSEC>CASH<SUBACCTFUND>CASH</INCOME>\n"
                .to_string(),
            trade("SELLMF", "INVSELL", "W2", "10", "SETTLE", "-5", "5.00"),
            trade("BUYMF", "INVBUY", "W3", "11", "SETTLE", "5", "-5.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", SECS));
        assert!(p.bad.is_empty(), "{:?}", p.bad);
        assert_eq!(
            kinds(&p),
            vec![
                k("Withdrawal", None, "-1005", "K1"),
                k("Sweep out", Some("VMFXX"), "1000", "W1"),
                k("Dividend", Some("VMFXX"), "5", "I1"),
                k("Sweep out", Some("VMFXX"), "5", "W2"),
                k("Sweep in", Some("VMFXX"), "-5", "W3"),
            ]
        );
    }

    fn income(fitid: &str, day: &str, settle: &str, sec: &str, total: &str) -> String {
        format!(
            "<INCOME><INVTRAN><FITID>{fitid}<DTTRADE>202603{day}<DTSETTLE>202603{settle}</INVTRAN>\
             <SECID><UNIQUEID>{sec}<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
             <TOTAL>{total}<SUBACCTSEC>CASH</INCOME>\n"
        )
    }

    #[test]
    fn a_dividend_reinvested_on_a_later_day_is_one_dividend() {
        let reinvest = |fitid: &str, day: &str, total: &str| {
            format!(
                "<REINVEST><INVTRAN><FITID>{fitid}<DTTRADE>202603{day}</INVTRAN>\
                 <SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>MISC\
                 <TOTAL>{total}<UNITS>0.250<UNITPRICE>100</REINVEST>\n"
            )
        };
        let body = [
            // The reinvestment is listed first; its dividend is still its.
            reinvest("R1", "09", "25.00"),
            income("I1", "06", "09", "FUNDA", "25.00"),
            // Another fund's dividend of that amount, and one settled
            // before the reinvestment, are paid in cash.
            income("I2", "06", "09", "FUNDB", "25.00"),
            income("I3", "02", "03", "FUNDA", "25.00"),
            // The reinvested dividend's cash is not what a sweep moves.
            trade("BUYMF", "INVBUY", "W1", "09", "SETTLE", "25", "-25.00"),
            trade("BUYMF", "INVBUY", "W2", "03", "SETTLE", "25", "-25.00"),
            trade("BUYMF", "INVBUY", "W3", "10", "SETTLE", "25", "-25.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", SECS));
        assert!(p.bad.is_empty(), "{:?}", p.bad);
        assert_eq!(
            kinds(&p),
            vec![
                k("Reinvestment", Some("EXA"), "-25", "R1"),
                k("Dividend", Some("EXA"), "25", "I1"),
                k("Dividend", Some("EXB"), "25", "I2"),
                k("Dividend", Some("EXA"), "25", "I3"),
                k("Sweep in", Some("VMFXX"), "-25", "W1"),
                k("Sweep in", Some("VMFXX"), "-25", "W2"),
                k("Funds received", None, "25", "W3#cash"),
                k("Sweep in", Some("VMFXX"), "-25", "W3"),
            ]
        );
    }

    #[test]
    fn sweeps_that_together_pay_for_several_transactions_are_only_sweeps() {
        let body = [
            // 100.00 + 700.00 + 800.00 paid by sweeps of 1,597.00 and 3.00.
            trade("BUYMF", "INVBUY", "B1", "10", "FUNDA", "1", "-100.00"),
            trade(
                "SELLMF", "INVSELL", "W1", "11", "SETTLE", "-1597", "1597.00",
            ),
            bank("K1", "11", "-700.00"),
            bank("K2", "11", "-800.00"),
            trade("SELLMF", "INVSELL", "W2", "12", "SETTLE", "-3", "3.00"),
            // Equal to the cent, but too far apart: money moved out.
            trade("SELLMF", "INVSELL", "W3", "18", "SETTLE", "-60", "60.00"),
            trade("SELLMF", "INVSELL", "W4", "19", "SETTLE", "-40", "40.00"),
            bank("K3", "25", "-30.00"),
            bank("K4", "26", "-70.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", SECS));
        assert!(p.bad.is_empty(), "{:?}", p.bad);
        assert_eq!(
            kinds(&p),
            vec![
                k("Buy", Some("EXA"), "-100", "B1"),
                k("Sweep out", Some("VMFXX"), "1597", "W1"),
                k("Withdrawal", None, "-700", "K1"),
                k("Withdrawal", None, "-800", "K2"),
                k("Sweep out", Some("VMFXX"), "3", "W2"),
                k("Sweep out", Some("VMFXX"), "60", "W3"),
                k("Withdrawal", None, "-60", "W3#cash"),
                k("Sweep out", Some("VMFXX"), "40", "W4"),
                k("Withdrawal", None, "-40", "W4#cash"),
                k("Withdrawal", None, "-30", "K3"),
                k("Withdrawal", None, "-70", "K4"),
            ]
        );
    }

    #[test]
    fn a_sweep_matching_nothing_also_moves_the_cash() {
        let body = [
            trade("BUYMF", "INVBUY", "W1", "05", "SETTLE", "200", "-200.00"),
            trade("SELLMF", "INVSELL", "W2", "20", "SETTLE", "-80", "80.00"),
            // A withdrawal with its own bank row: only a sweep.
            trade("SELLMF", "INVSELL", "W3", "25", "SETTLE", "-60", "60.00"),
            bank("K1", "25", "-60.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", SECS));
        assert_eq!(
            kinds(&p),
            vec![
                k("Funds received", None, "200", "W1#cash"),
                k("Sweep in", Some("VMFXX"), "-200", "W1"),
                k("Sweep out", Some("VMFXX"), "80", "W2"),
                k("Withdrawal", None, "-80", "W2#cash"),
                k("Sweep out", Some("VMFXX"), "60", "W3"),
                k("Withdrawal", None, "-60", "K1"),
            ]
        );
    }

    /// `SECS` and Vanguard's cash deposit, its id given as its ticker,
    /// and a fund listed the same way.
    fn secs_with_deposit() -> String {
        format!(
            "{SECS}<MFINFO><SECINFO><SECID><UNIQUEID>PBK1<UNIQUEIDTYPE>CUSIP</SECID>\
             <SECNAME>VANGUARD CASH DEPOSIT<TICKER>PBK1</SECINFO></MFINFO>\
             <MFINFO><SECINFO><SECID><UNIQUEID>FUNDC<UNIQUEIDTYPE>CUSIP</SECID>\
             <SECNAME>Example Trust C<TICKER>FUNDC</SECINFO></MFINFO>"
        )
    }

    #[test]
    fn the_cash_deposits_buys_and_sales_are_sweeps_of_cash() {
        let body = [
            // The settlement fund's dividend, swept into the deposit.
            trade("BUYMF", "INVBUY", "W1", "05", "PBK1", "25.5", "-25.50"),
            income("D1", "05", "05", "SETTLE", "25.50"),
            // Matching nothing: the cash came from outside.
            trade("BUYMF", "INVBUY", "W2", "12", "PBK1", "200", "-200.00"),
            // A purchase the deposit pays for.
            trade("SELLMF", "INVSELL", "W3", "20", "PBK1", "-80", "80.00"),
            trade("BUYMF", "INVBUY", "B1", "20", "FUNDA", "80", "-80.00"),
            // A fund with its id for a ticker is still a fund.
            trade("BUYMF", "INVBUY", "B2", "28", "FUNDC", "7", "-7.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", &secs_with_deposit()));
        assert!(p.bad.is_empty(), "{:?}", p.bad);
        assert_eq!(
            kinds(&p),
            vec![
                k("Sweep in", None, "-25.50", "W1"),
                k("Dividend", Some("VMFXX"), "25.50", "D1"),
                k("Funds received", None, "200", "W2#cash"),
                k("Sweep in", None, "-200", "W2"),
                k("Sweep out", None, "80", "W3"),
                k("Buy", Some("EXA"), "-80", "B1"),
                k("Buy", Some("FUNDC"), "-7", "B2"),
            ]
        );
    }

    #[test]
    fn the_cash_deposits_interest_is_cash_and_a_move_from_the_settlement_fund_is_only_sweeps() {
        let body = [
            income("D1", "05", "05", "PBK1", "0.02"),
            "<REINVEST><INVTRAN><FITID>R1<DTTRADE>20260312</INVTRAN>\
             <SECID><UNIQUEID>PBK1<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
             <TOTAL>-0.03<UNITS>0.03<UNITPRICE>1</REINVEST>\n"
                .to_string(),
            trade("SELLMF", "INVSELL", "W1", "20", "SETTLE", "-90", "90.00"),
            trade("BUYMF", "INVBUY", "W2", "20", "PBK1", "90", "-90.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", &secs_with_deposit()));
        assert_eq!(
            kinds(&p),
            vec![
                k("Dividend", None, "0.02", "D1"),
                k("Dividend", None, "0.03", "R1#div"),
                k("Sweep out", Some("VMFXX"), "90", "W1"),
                k("Sweep in", None, "-90", "W2"),
            ]
        );
    }

    #[test]
    fn a_sweep_may_move_a_days_total_and_an_exchange_is_not_swept() {
        let income = |fitid: &str, sec: &str, total: &str| {
            format!(
                "<INCOME><INVTRAN><FITID>{fitid}<DTTRADE>20260316</INVTRAN>\
                 <SECID><UNIQUEID>{sec}<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
                 <TOTAL>{total}<SUBACCTSEC>CASH</INCOME>\n"
            )
        };
        let body = [
            income("I1", "FUNDA", "10.00"),
            income("I2", "FUNDB", "15.50"),
            trade("BUYMF", "INVBUY", "W1", "17", "SETTLE", "25.5", "-25.50"),
            trade("SELLMF", "INVSELL", "X1", "20", "FUNDA", "-2", "100.00"),
            trade("BUYMF", "INVBUY", "X2", "20", "FUNDB", "3", "-100.00"),
        ]
        .concat();
        let p = read_all(&head(&body, "", SECS));
        assert_eq!(
            kinds(&p),
            vec![
                k("Dividend", Some("EXA"), "10", "I1"),
                k("Dividend", Some("EXB"), "15.50", "I2"),
                k("Sweep in", Some("VMFXX"), "-25.50", "W1"),
                k("Sell (exchange)", Some("EXA"), "100", "X1"),
                k("Buy (exchange)", Some("EXB"), "-100", "X2"),
            ]
        );
    }

    #[test]
    fn withholding_transfers_positions_and_unknown_types() {
        let body = [
            "<SELLSTOCK><INVSELL><INVTRAN><FITID>S1<DTTRADE>20260302</INVTRAN>\
             <SECID><UNIQUEID>FUNDA</SECID><UNITS>-2<UNITPRICE>50<COMMISSION>1.00\
             <WITHHOLDING>9.00<TOTAL>90.00</INVSELL><SELLTYPE>SELL</SELLSTOCK>\n"
                .to_string(),
            "<TRANSFER><INVTRAN><FITID>T1<DTTRADE>20260303</INVTRAN><SECID><UNIQUEID>FUNDB</SECID>\
             <SUBACCTSEC>CASH<UNITS>5<TFERACTION>IN<POSTYPE>LONG<AVGCOSTBASIS>400.00\
             <UNITPRICE>90</TRANSFER>\n"
                .to_string(),
            "<SPLIT><INVTRAN><FITID>P1<DTTRADE>20260304</INVTRAN><SECID><UNIQUEID>FUNDB</SECID>\
             <OLDUNITS>5<NEWUNITS>10<NUMERATOR>2<DENOMINATOR>1</SPLIT>\n"
                .to_string(),
            "<BUYMF><INVBUY><INVTRAN><FITID>N1<DTTRADE>20260305</INVTRAN><SECID><UNIQUEID>NOPE</SECID>\
             <UNITS>1<UNITPRICE>1<TOTAL>-1</INVBUY></BUYMF>\n"
                .to_string(),
        ]
        .concat();
        let positions = "<POSMF><INVPOS><SECID><UNIQUEID>FUNDA</SECID><UNITS>12.345\
            <UNITPRICE>51.5</INVPOS></POSMF>";
        let p = read_all(&head(&body, positions, SECS));
        assert_eq!(
            kinds(&p),
            vec![
                k("Sell", Some("EXA"), "99", "S1"),
                k("Tax withheld", None, "-9", "S1#tax"),
                k("Shares received", Some("EXB"), "400", "T1"),
                k("QFX: SPLIT", Some("EXB"), "0", "P1"),
            ]
        );
        assert_eq!(p.rows[0].principal, "100".parse().unwrap());
        assert_eq!(p.rows[0].fees, "1".parse().unwrap());
        assert_eq!(p.bad.len(), 1);
        assert!(p.bad[0].message.contains("NOPE"), "{:?}", p.bad);
        assert_eq!(p.holdings.len(), 2);
        assert_eq!(p.holdings[0].symbol.as_deref(), Some("EXA"));
        assert_eq!(p.holdings[0].shares, "12.345".parse().unwrap());
        assert_eq!(p.holdings[1].symbol, None);
    }

    fn holdings(p: &Parsed) -> Vec<(Option<String>, String)> {
        p.holdings
            .iter()
            .map(|h| (h.symbol.clone(), h.shares.to_string()))
            .collect()
    }

    #[test]
    fn the_settlement_fund_is_not_also_counted_as_cash() {
        let pos = |sec: &str, units: &str| {
            format!(
                "<POSMF><INVPOS><SECID><UNIQUEID>{sec}</SECID><UNITS>{units}\
                 <UNITPRICE>1</INVPOS></POSMF>"
            )
        };
        let with_cash = |positions: &str, cash: &str| {
            head("", positions, SECS).replace("<AVAILCASH>0.00", &format!("<AVAILCASH>{cash}"))
        };
        // The money market fund is the cash: listed once, as the fund.
        let p = read_all(&with_cash(&pos("SETTLE", "11.37"), "11.37"));
        let mut want = vec![
            (
                Some("VMFXX".to_string()),
                Quantity::from_raw(11_370_000).to_string(),
            ),
            (None, Quantity::from_raw(0).to_string()),
        ];
        assert_eq!(holdings(&p), want);
        // A sweep with no ticker is the cash; a money market fund worth
        // something else is held beside it.
        let both = [pos("SETTLE", "448434.2"), pos("SWEEP", "0.02")].concat();
        let p = read_all(&with_cash(&both, "0.02"));
        want = vec![
            (
                Some("VMFXX".to_string()),
                Quantity::from_raw(448_434_200_000).to_string(),
            ),
            (None, Quantity::from_raw(20_000).to_string()),
        ];
        assert_eq!(holdings(&p), want);
        // Vanguard gives its cash deposit its id for a ticker.
        let secs = format!(
            "{SECS}<MFINFO><SECINFO><SECID><UNIQUEID>SWEEP<UNIQUEIDTYPE>CUSIP</SECID>\
             <SECNAME>Cash Deposit<TICKER>SWEEP</SECINFO></MFINFO>"
        );
        let p = read_all(&head("", &both, &secs).replace("<AVAILCASH>0.00", "<AVAILCASH>0.02"));
        assert_eq!(holdings(&p), want);
    }

    #[test]
    fn parse_takes_a_qfx_file() {
        let body = bank("K1", "02", "1000.00");
        let mut out = Parsed::default();
        let mut id = 7;
        super::super::parse::parse(&head(&body, "", SECS), 0, &mut id, &mut out).unwrap();
        assert_eq!(out.rows.len(), 1);
        assert_eq!(out.rows[0].id, 7);
        assert_eq!(out.rows[0].kind, "Funds received");
        assert_eq!(out.rows[0].account, "11112222");
    }

    /// FA-33: units times price with no TOTAL is worked out with care.
    #[test]
    fn a_purchase_worth_more_than_an_amount_can_hold_is_listed() {
        let text = |units: &str| {
            let body = format!(
                "<BUYMF><INVBUY><INVTRAN><FITID>B1<DTTRADE>20260302</INVTRAN>\
                 <SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><UNITS>{units}<UNITPRICE>{units}\
                 </INVBUY></BUYMF>\n"
            );
            read_all(&head(&body, "", SECS))
        };
        let ok = text("20");
        assert_eq!(ok.rows[0].net.to_string(), "-400.00");
        for units in ["999999999999", "79228162514264337593543950335"] {
            let p = text(units);
            assert!(p.rows.is_empty(), "{units}");
            assert_eq!(p.bad.len(), if units.len() > 12 { 2 } else { 1 }, "{units}");
        }
    }
}
