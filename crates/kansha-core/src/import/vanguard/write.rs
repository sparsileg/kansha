//! Writing a planned Vanguard import as one batch (MIG-080, MIG-205).
//!
//! Every transaction goes through the investment engine. Each runs in
//! its own savepoint: one that fails is listed and leaves nothing
//! behind. The holdings part is checked against the book as it stands
//! after the import, inside the same transaction.

use std::collections::{BTreeMap, HashMap};

use super::parse::{Holding, Parsed};
use super::plan::{self, Event, Kind, Plan};
use super::{
    ShareOutChoice, VanguardOptions, VgCashCheck, VgHoldingCheck, VgLotsToChoose, VgResult,
    VgStatus, VgUnposted,
};
use crate::accounts::{AccountId, LotMethod};
use crate::categories::PayeeId;
use crate::date::{Clock, Date};
use crate::error::{Error, Result};
use crate::import::{ImportNote, SecurityChoice};
use crate::invest::{self, InvAction, InvInput};
use crate::ledger::{Cleared, Target};
use crate::money::{Money, Price, Quantity, extended_value};
use crate::persistence::{
    Db, Tx, accounts, import_fitids, imports, invest as invest_repo, ledger as ledger_repo, payees,
    securities, settings,
};
use crate::securities::{SecurityFields, SecurityId};

const UNDONE: &str = "import undone";

#[allow(clippy::too_many_arguments)]
pub(super) fn run(
    db: &mut Db,
    clock: &dyn Clock,
    plan: &Plan,
    parsed: &Parsed,
    names: &[String],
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
        check_holdings(tx, plan, parsed, names, options, today, &mut r)?;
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
        Kind::CashIn | Kind::ShareIn => 0,
        Kind::Dividend => 1,
        Kind::Reinvest => 2,
        Kind::Buy => 3,
        Kind::Sell => 4,
        Kind::ShareOut => 5,
        Kind::ConvOut => 6,
        Kind::CashOut | Kind::Tax => 7,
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

    let mut order: Vec<&Event> = plan
        .events
        .iter()
        .filter(|e| e.writes() || e.update)
        .collect();
    order.sort_by_key(|e| (e.date, rank(e.kind), e.id));
    // FITIDs of the rows taken (MIG-208): entered, used to update an
    // entry, or found in the register. A near match left undecided is
    // not taken.
    let mut taken: Vec<import_fitids::Taken> = Vec::new();
    let mut take = |e: &Event, txn: Option<crate::ledger::TxnId>| {
        for f in &e.fitids {
            taken.push(import_fitids::Taken {
                ofx_key: f.key.clone(),
                fitid: f.id.clone(),
                txn,
            });
        }
    };
    for e in plan
        .events
        .iter()
        .filter(|e| e.status == VgStatus::Duplicate && !e.fitid_seen)
    {
        take(e, e.matched);
    }
    for e in order {
        let a = &plan.accounts[e.acct];
        let done = tx.savepoint(|| {
            if e.update {
                update_event(tx, plan, e)
            } else {
                write_event(tx, plan, &sec_ids, e)
            }
        });
        match done {
            Ok(txn) if e.update => {
                r.updated += 1;
                take(e, Some(txn));
            }
            Ok(txn) => {
                r.transactions += 1;
                take(e, Some(txn));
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
                    a.number,
                    e.id.abs()
                )));
            }
            Err(err) => r.errors.push(ImportNote {
                line: e.lines.first().copied(),
                account: a.number.clone(),
                message: err.to_string(),
            }),
        }
    }
    if let Some(batch) = tx.origin().import_batch_id() {
        import_fitids::record(tx, batch, &taken)?;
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
            i.payee = institution_payee(tx, account, e.source)?;
        }
        Kind::Tax => i.amount = Some(e.amount),
        Kind::ShareIn => {
            i.security = security;
            i.quantity = Some(e.qty);
            i.amount = Some(e.amount);
            i.price = e.price()?;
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
    settled(tx, a.cash_account, &t)?;
    Ok(t.txn.id)
}

/// The payee of cash moved to or from a checking or savings account: the
/// investment account's institution, if it names one (#175).
fn institution_payee(
    tx: &Tx<'_>,
    account: AccountId,
    source: Option<Target>,
) -> Result<Option<PayeeId>> {
    let Some(source) = source else {
        return Ok(None);
    };
    if !invest::is_bank_account(tx.conn(), source)? {
        return Ok(None);
    }
    let name = accounts::get(tx.conn(), account)?.fields.institution;
    Ok(payees::find_or_make(tx, &name)?.map(|p| p.id))
}

/// Vanguard has settled it: cleared (MIG-205).
fn settled(tx: &Tx<'_>, cash: Option<AccountId>, t: &invest::InvTxn) -> Result<()> {
    if let Some(cash) = cash {
        let has_cash = t
            .txn
            .postings
            .iter()
            .any(|p| p.target == Target::Account(cash) && p.security.is_none());
        if has_cash {
            ledger_repo::set_cleared(tx, t.txn.id, cash, Cleared::Cleared)?;
        }
    }
    Ok(())
}

/// A near match's register entry brought to Vanguard's figures: shares,
/// price, commission, and amount; the date stays (#101). Refused when
/// it is reconciled, or its lots were chosen by hand and the shares
/// differ. Rollback puts the old figures back from the audit log.
fn update_event(tx: &Tx<'_>, plan: &Plan, e: &Event) -> Result<crate::ledger::TxnId> {
    let a = &plan.accounts[e.acct];
    let Some(id) = e.matched else {
        return Err(Error::Invalid("no register entry to update".into()));
    };
    let t = invest_repo::get(tx.conn(), id)?;
    if t.txn.is_reconciled() {
        return Err(Error::Invalid(format!(
            "the register entry on {} is reconciled; it was left as it is",
            t.txn.date
        )));
    }
    if t.lot_method == Some(LotMethod::Specific) && t.quantity != Some(e.qty) {
        return Err(Error::Invalid(format!(
            "the register entry on {} has its lots chosen by hand; \
             change its shares there to {}",
            t.txn.date, e.qty
        )));
    }
    let mut i = t.to_input();
    i.quantity = Some(e.qty);
    i.amount = Some(e.amount);
    i.price = e.price()?;
    if matches!(e.kind, Kind::Buy | Kind::Sell) {
        i.commission = e.commission;
    }
    let t = invest::update(tx, id, &i, false)?;
    settled(tx, a.cash_account, &t)?;
    Ok(id)
}

/// What one file lists for one account.
#[derive(Default)]
struct FileHoldings {
    as_of: Option<Date>,
    /// Shares by ticker, several lines of a fund added up.
    shares: BTreeMap<String, i64>,
    prices: HashMap<String, Price>,
    /// In cents.
    cash: i64,
}

impl FileHoldings {
    fn add(&mut self, h: &Holding, is_cash: impl Fn(&String) -> bool) -> Result<()> {
        self.as_of = self.as_of.max(h.as_of);
        match &h.symbol {
            Some(s) if !is_cash(s) => {
                *self.shares.entry(s.clone()).or_default() += h.shares.raw();
                if let Some(p) = h.price {
                    self.prices.insert(s.clone(), p);
                }
            }
            _ => self.cash += cash_of(h.shares)?,
        }
        Ok(())
    }

    /// What two files give different figures for: tickers, then "cash".
    fn differences(&self, other: &FileHoldings) -> Vec<String> {
        let mut out: Vec<String> = self
            .shares
            .keys()
            .chain(other.shares.keys())
            .filter(|t| {
                let of = |h: &FileHoldings| h.shares.get(*t).copied().unwrap_or(0);
                (of(self) - of(other)).abs() >= SHARES_APART
            })
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        if self.cash != other.cash {
            out.push("cash".into());
        }
        out
    }
}

/// The file whose holdings of an account are checked, never two added
/// together (#173): the newest, when each says what day its holdings are
/// of; the first of those that agree. `Err` names two that differ with
/// no day to choose by, and what differs.
fn one_file(
    listed: &BTreeMap<usize, FileHoldings>,
) -> std::result::Result<Option<usize>, (usize, usize, Vec<String>)> {
    let dated = listed.values().all(|h| h.as_of.is_some());
    let newest = listed.values().map(|h| h.as_of).max().flatten();
    let mut left = listed.iter().filter(|(_, h)| !dated || h.as_of == newest);
    let Some((&first, a)) = left.next() else {
        return Ok(None);
    };
    for (&f, b) in left {
        let what = a.differences(b);
        if !what.is_empty() {
            return Err((first, f, what));
        }
    }
    Ok(Some(first))
}

/// The holdings part against the book, after the import (MIG-100); then
/// the holdings chosen in `options.adjust` brought to the file's shares
/// (MIG-205).
fn check_holdings(
    tx: &Tx<'_>,
    plan: &Plan,
    parsed: &Parsed,
    names: &[String],
    options: &VanguardOptions,
    today: crate::date::Date,
    r: &mut VgResult,
) -> Result<()> {
    let conn = tx.conn();
    let all = securities::list(conn)?;
    let tickers: HashMap<SecurityId, String> = all
        .iter()
        .filter_map(|s| s.fields.ticker.as_ref().map(|t| (s.id, t.to_uppercase())))
        .collect();
    let lot_methods: HashMap<SecurityId, Option<LotMethod>> = all
        .iter()
        .map(|s| (s.id, s.fields.default_lot_method))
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
        .chain(plan.mmf.iter().cloned())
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
        let is_cash = |t: &String| a.mmf_cash && mmf.contains(t);
        let mut listed: BTreeMap<usize, FileHoldings> = BTreeMap::new();
        for h in &held {
            listed.entry(h.file).or_default().add(h, is_cash)?;
        }
        let several = listed.len() > 1;
        let name = |f: usize| names.get(f).map_or("", String::as_str);
        let used = match one_file(&listed) {
            Ok(Some(f)) => f,
            Ok(None) => continue,
            Err((x, y, what)) => {
                r.notes.push(ImportNote {
                    line: None,
                    account: a.number.clone(),
                    message: format!(
                        "holdings not checked: {} and {} list different figures for {}, with \
                         no dates to tell which is newer; choose one of them and test again",
                        name(x),
                        name(y),
                        what.join(", ")
                    ),
                });
                continue;
            }
        };
        let FileHoldings {
            as_of,
            shares: file,
            prices,
            cash: file_cash,
        } = listed.remove(&used).unwrap_or_default();
        if several {
            r.notes.push(ImportNote {
                line: None,
                account: a.number.clone(),
                message: match as_of {
                    Some(d) => format!("holdings checked against {}, of {d}", name(used)),
                    None => format!("holdings checked against {}", name(used)),
                },
            });
        }
        for n in &parsed.holdings_notes {
            if n.file == used && n.account == a.number {
                r.notes
                    .push(plan::note(names, n.file, None, &n.account, &n.message));
            }
        }
        let mut book: BTreeMap<String, i64> = BTreeMap::new();
        let mut ids: HashMap<String, SecurityId> = HashMap::new();
        for l in invest_repo::open_lots(conn, Some(id), None, today)? {
            let t = tickers
                .get(&l.lot.security)
                .cloned()
                .unwrap_or_else(|| format!("#{}", l.lot.security.0));
            ids.insert(t.clone(), l.lot.security);
            *book.entry(t).or_default() += l.open_quantity.raw();
        }
        let mut names: Vec<&String> = file.keys().chain(book.keys()).collect();
        names.sort();
        names.dedup();
        let mut adjust = Vec::new();
        for n in names {
            let f = file.get(n).copied().unwrap_or(0);
            let b = book.get(n).copied().unwrap_or(0);
            if f == 0 && b == 0 {
                continue;
            }
            let differs = (f - b).abs() >= SHARES_APART && !(a.mmf_cash && mmf.contains(n));
            let price = prices.get(n).copied();
            let security = ids
                .get(n)
                .copied()
                .or_else(|| tickers.iter().find(|(_, t)| *t == n).map(|(s, _)| *s));
            let action = match (differs, security) {
                (true, Some(_)) if f < b => Some(InvAction::SharesRemoved),
                (true, Some(_)) if price.is_some() => Some(InvAction::SharesAdded),
                _ => None,
            };
            let unposted = if differs {
                unposted(plan, &a.number, n, security, b - f, today)
            } else {
                Vec::new()
            };
            let check = VgHoldingCheck {
                account: id,
                number: a.number.clone(),
                security: n.clone(),
                file: Quantity::from_raw(f),
                book: Quantity::from_raw(b),
                differs,
                price,
                small: differs && (f - b).abs() < ROUNDING && unposted.is_empty(),
                unposted,
                adjust_action: action.map(|x| x.label().to_string()).unwrap_or_default(),
                adjust_quantity: Quantity::from_raw((f - b).abs()),
                adjusted: false,
            };
            if let (Some(action), Some(security)) = (action, security)
                && options
                    .adjust
                    .iter()
                    .any(|x| x.number == a.number && x.security == *n)
            {
                adjust.push((r.holdings.len(), action, security));
            }
            r.holdings.push(check);
        }
        let book_cash = invest_repo::cash_balance(conn, cash_account, None)?;
        r.cash.push(VgCashCheck {
            account: id,
            number: a.number.clone(),
            file: Money::from_cents(file_cash),
            book: book_cash,
            differs: book_cash.cents() != file_cash,
        });

        for (k, action, security) in adjust {
            let h = &r.holdings[k];
            let mut i = InvInput::new(id, action, today);
            i.security = Some(security);
            i.quantity = Some(h.adjust_quantity);
            i.price = h.price;
            i.memo = ADJUST_MEMO.into();
            if action == InvAction::SharesAdded {
                let p = h.price.ok_or(Error::Invalid("no price".into()))?;
                i.amount = Some(extended_value(h.adjust_quantity, p)?);
            } else {
                // No gain either way: lots chosen by hand are taken first
                // in, first out.
                let method = lot_methods
                    .get(&security)
                    .copied()
                    .flatten()
                    .unwrap_or(a.lot_method);
                if method == LotMethod::Specific {
                    i.lot_method = Some(LotMethod::Fifo);
                }
            }
            match tx.savepoint(|| invest::create(tx, &i)) {
                Ok(_) => {
                    r.holdings[k].adjusted = true;
                    r.adjustments += 1;
                }
                Err(Error::Database(m)) => return Err(Error::Database(m)),
                Err(err) => r.errors.push(ImportNote {
                    line: None,
                    account: a.number.clone(),
                    message: format!("adjusting {}: {err}", r.holdings[k].security),
                }),
            }
        }
    }
    Ok(())
}

/// The file's newest transactions of a fund that add up to `gap` (book
/// less file, raw): a broker can list a transaction before its balance
/// includes it. One on its own, or every one from some day on; only
/// those of the last days, as an older one is in the balance by now.
fn unposted(
    plan: &Plan,
    number: &str,
    ticker: &str,
    security: Option<SecurityId>,
    gap: i64,
    today: Date,
) -> Vec<VgUnposted> {
    let same = |q: i64| (q - gap).abs() < 1_000;
    let mut recent: Vec<&Event> = plan
        .events
        .iter()
        .filter(|e| {
            // In the book after the import, entered now or before.
            (e.writes() || matches!(e.status, VgStatus::Duplicate | VgStatus::Paired))
                && plan.accounts[e.acct].number == number
                && e.shares() != 0
                && plan::days(e.date, today) <= plan::WINDOW
                && e.sec.map(|s| &plan.securities[s]).is_some_and(|s| {
                    s.ticker == ticker
                        || (security.is_some() && s.existing.as_ref().map(|x| x.id) == security)
                })
        })
        .collect();
    recent.sort_by_key(|e| std::cmp::Reverse(e.date));
    let mut found: Vec<&Event> = Vec::new();
    if let Some(e) = recent.iter().find(|e| same(e.shares())) {
        found.push(e);
    } else {
        let mut sum = 0;
        for (i, e) in recent.iter().enumerate() {
            sum += e.shares();
            let day_ends = recent.get(i + 1).is_none_or(|next| next.date != e.date);
            if day_ends && same(sum) {
                found = recent[..=i].to_vec();
                break;
            }
        }
    }
    found
        .into_iter()
        .rev()
        .map(|e| VgUnposted {
            date: e.date,
            action: e.label(),
        })
        .collect()
}

/// A gap under 0.01 share (raw) is rounding, likely (MIG-205).
const ROUNDING: i64 = 10_000;

/// Fewer than this apart are the same shares: a file shows three places
/// at most.
const SHARES_APART: i64 = 1_000;

/// The memo of a share adjustment to the holdings part (MIG-205).
const ADJUST_MEMO: &str = "Match Vanguard holdings";

/// Shares at $1.00 as cents (a holdings line's "shares" of cash).
fn cash_of(q: Quantity) -> Result<i64> {
    Ok(extended_value(q, Price::from_raw(1_000_000))?.cents())
}
