//! How Vanguard rows become Kansha transactions (MIG-205): accounts by
//! number, securities by ticker, a Dividend and its Reinvestment paired,
//! the money market by the account's INV-050 setting, start dates, and
//! duplicates against the registers.

use std::collections::{BTreeMap, HashMap, HashSet};

use rusqlite::Connection;
use rust_decimal::Decimal;

use super::parse::{Fitid, Parsed, Row};
use super::{
    ShareOutChoice, VanguardOptions, VgAccountChoice, VgAccountPreview, VgPreview, VgRow,
    VgSecurityPreview, VgStatus,
};
use crate::accounts::{Account, AccountId, AccountStatus, AccountType, LotMethod, MmfMode};
use crate::date::Date;
use crate::error::Result;
use crate::import::{ImportNote, SecurityChoice, tax_codes};
use crate::invest::{self, InvAction};
use crate::ledger::{Target, TxnId};
use crate::money::{Money, Price, Quantity, extended_value};
use crate::persistence::{
    accounts, categories, import_fitids, invest as invest_repo, securities, settings,
};
use crate::securities::{Security, SecurityType};

/// Vanguard's settlement fund and Fidelity's core money market funds.
pub(super) const SETTLEMENT_FUNDS: [&str; 5] = ["VMFXX", "SPAXX", "FDRXX", "FZFXX", "SPRXX"];

/// Days a duplicate's date may be from the row's.
pub(super) const WINDOW: i64 = 5;

pub(super) fn source_key(account: AccountId) -> String {
    format!("import.vanguard.source.{}", account.0)
}

pub(super) fn roth_key(account: AccountId) -> String {
    format!("import.vanguard.roth.{}", account.0)
}

pub(super) fn source_text(t: Target) -> String {
    match t {
        Target::Account(a) => format!("account:{}", a.0),
        Target::Category(c) => format!("category:{}", c.0),
    }
}

fn parse_source(s: &str) -> Option<Target> {
    let (kind, id) = s.split_once(':')?;
    let id: i64 = id.trim().parse().ok()?;
    match kind {
        "account" => Some(Target::Account(AccountId(id))),
        "category" => Some(Target::Category(crate::categories::CategoryId(id))),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub(super) struct AcctPlan {
    pub number: String,
    pub choice: VgAccountChoice,
    pub id: Option<AccountId>,
    pub name: Option<String>,
    pub mmf_cash: bool,
    pub cash_account: Option<AccountId>,
    pub lot_method: LotMethod,
    pub default_start: Option<Date>,
    pub start: Option<Date>,
    pub source: Option<Target>,
    pub roth: Option<AccountId>,
    pub rows: i64,
    pub first: Option<Date>,
    pub last: Option<Date>,
}

#[derive(Debug, Clone)]
pub(super) struct SecPlan {
    pub ticker: String,
    pub name: String,
    pub choice: SecurityChoice,
    pub existing: Option<Security>,
    pub used: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) enum Kind {
    CashIn,
    Dividend,
    Reinvest,
    Buy,
    Sell,
    ShareOut,
    ConvOut,
    ConvIn,
    CashOut,
    /// Tax withheld: a cash out to the Tax Withheld category (MIG-206).
    Tax,
    /// Shares arriving at their value: Shares added (MIG-206).
    ShareIn,
    /// Left out or not readable: nothing to enter.
    Nothing,
}

#[derive(Debug, Clone)]
pub(super) struct Event {
    pub id: i64,
    pub file: usize,
    pub lines: Vec<i64>,
    pub vanguard: String,
    pub acct: usize,
    pub date: Date,
    pub settle: Date,
    pub kind: Kind,
    pub ticker: Option<String>,
    pub sec: Option<usize>,
    /// Positive.
    pub qty: Quantity,
    pub places: u32,
    /// Positive: Net Amount.
    pub amount: Money,
    pub commission: Money,
    /// Principal Amount, positive: for the price check.
    pub principal: Money,
    pub shown_price: Price,
    /// A money market fund held as a security.
    pub mmf: bool,
    pub status: VgStatus,
    pub chosen: bool,
    /// Near match: update the register entry instead (#101).
    pub update: bool,
    pub note: String,
    pub matched: Option<TxnId>,
    pub source: Option<Target>,
    pub share_out: Option<ShareOutChoice>,
    pub price_from_list: bool,
    pub choose_lots: bool,
    /// The QFX rows' FITIDs (MIG-208); empty for CSV rows.
    pub fitids: Vec<Fitid>,
    /// Left out because an import still in place took its FITID.
    pub fitid_seen: bool,
    /// Before the start date and not in the register (#125).
    pub late: bool,
    /// Taken by FITID, but the register entry has other figures (#125).
    pub changed: bool,
}

impl Event {
    /// Entered by the import.
    pub fn writes(&self) -> bool {
        self.status == VgStatus::New || (self.status == VgStatus::Near && self.chosen)
    }

    fn moves_cash(&self) -> bool {
        matches!(
            self.kind,
            Kind::CashIn | Kind::CashOut | Kind::Tax | Kind::Dividend | Kind::Buy | Kind::Sell
        ) || (self.kind == Kind::ConvOut && self.ticker.is_none())
    }

    /// Cash in (+) or out (−).
    fn cash(&self) -> Money {
        let neg = Money::from_cents(-self.amount.cents());
        match self.kind {
            Kind::CashIn | Kind::Dividend | Kind::Sell => self.amount,
            Kind::CashOut | Kind::Tax | Kind::Buy => neg,
            Kind::ConvOut if self.ticker.is_none() => neg,
            _ => Money::ZERO,
        }
    }

    /// Shares in (+) or out (−), raw.
    pub fn shares(&self) -> i64 {
        match self.kind {
            Kind::Reinvest | Kind::Buy | Kind::ConvIn | Kind::ShareIn => self.qty.raw(),
            Kind::Sell | Kind::ShareOut | Kind::ConvOut => -self.qty.raw(),
            Kind::CashIn | Kind::CashOut | Kind::Dividend | Kind::Tax | Kind::Nothing => 0,
        }
    }

    pub fn action(&self) -> Option<InvAction> {
        Some(match self.kind {
            Kind::CashIn => InvAction::CashIn,
            Kind::CashOut => InvAction::CashOut,
            Kind::Tax => InvAction::TaxWithholding,
            Kind::ShareIn => InvAction::SharesAdded,
            Kind::Dividend => InvAction::Dividend,
            Kind::Reinvest => InvAction::ReinvestDividend,
            Kind::Buy => InvAction::Buy,
            Kind::Sell => InvAction::Sell,
            Kind::ShareOut => match self.share_out {
                Some(ShareOutChoice::Transfer { .. }) => InvAction::TransferShares,
                _ => InvAction::SharesRemoved,
            },
            Kind::ConvOut => InvAction::RothConversion,
            Kind::ConvIn | Kind::Nothing => return None,
        })
    }

    pub fn label(&self) -> String {
        match (self.kind, self.action()) {
            (Kind::ConvIn, _) => "Conversion in".into(),
            (_, Some(InvAction::TransferShares)) => "Transfer out".into(),
            (_, Some(a)) => a.label().into(),
            (_, None) => String::new(),
        }
    }

    /// The price entered: worked out from shares and amount (INV-030),
    /// or the gift's.
    pub fn price(&self) -> Result<Option<Price>> {
        match self.kind {
            Kind::Buy | Kind::Sell | Kind::Reinvest => match self.action() {
                Some(a) => invest::trade_price(a, self.qty, self.amount, self.commission),
                None => Ok(None),
            },
            Kind::ShareIn => Price::per_share(self.amount, self.qty),
            Kind::ConvOut | Kind::ConvIn if self.ticker.is_some() => {
                Price::per_share(self.amount, self.qty)
            }
            Kind::ShareOut => Ok(match &self.share_out {
                Some(ShareOutChoice::Gift { price, .. }) => *price,
                _ => None,
            }),
            _ => Ok(None),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Plan {
    pub accounts: Vec<AcctPlan>,
    pub securities: Vec<SecPlan>,
    pub events: Vec<Event>,
    /// Tickers of money market funds, upper case.
    pub mmf: HashSet<String>,
    pub warnings: Vec<ImportNote>,
    pub errors: Vec<ImportNote>,
}

impl Plan {
    /// A mapping problem (no line) always stops; a bad row unless such
    /// rows are left out.
    pub fn can_write(&self, options: &VanguardOptions) -> bool {
        let mapping = self.errors.iter().any(|e| e.line.is_none());
        !mapping && (self.errors.is_empty() || options.skip_errors)
    }

    pub fn preview(&self, names: &[String]) -> VgPreview {
        let mut accounts = Vec::new();
        for (i, a) in self.accounts.iter().enumerate() {
            let mine = || self.events.iter().filter(move |e| e.acct == i);
            let count = |s: VgStatus| {
                i64::try_from(mine().filter(|e| e.status == s && !e.writes()).count())
                    .unwrap_or(i64::MAX)
            };
            let needs = |k: Kind| mine().any(|e| e.writes() && e.kind == k);
            accounts.push(VgAccountPreview {
                number: a.number.clone(),
                choice: a.choice.clone(),
                name: a.name.clone(),
                rows: a.rows,
                first_date: a.first,
                last_date: a.last,
                start_date: a.start,
                default_start: a.default_start,
                mmf_cash: a.mmf_cash,
                source: a.source,
                source_needed: needs(Kind::CashIn) || needs(Kind::CashOut),
                roth: a.roth,
                roth_needed: needs(Kind::ConvOut),
                new: i64::try_from(mine().filter(|e| e.writes()).count()).unwrap_or(i64::MAX),
                duplicates: count(VgStatus::Duplicate) + count(VgStatus::Paired),
                near: count(VgStatus::Near),
                before_start: count(VgStatus::BeforeStart),
                left_out: count(VgStatus::LeftOut),
            });
        }
        // By account as listed, then date; file order within a day.
        let mut order: Vec<&Event> = self.events.iter().collect();
        order.sort_by_key(|e| (e.acct, e.date));
        let rows: Vec<VgRow> = order
            .into_iter()
            .map(|e| VgRow {
                id: e.id,
                file: names.get(e.file).cloned().unwrap_or_default(),
                lines: e.lines.clone(),
                account: self.accounts[e.acct].number.clone(),
                date: e.date,
                vanguard: e.vanguard.clone(),
                action: e.label(),
                security: e.ticker.clone(),
                quantity: (!e.qty.is_zero()).then_some(e.qty),
                price: e.price().ok().flatten(),
                commission: e.commission,
                amount: (e.amount != Money::ZERO).then_some(e.amount),
                status: e.status,
                chosen: e.chosen,
                update: e.update,
                note: e.note.clone(),
                matched: e.matched,
                source: e.source,
                share_out: e.share_out.clone(),
                price_from_list: e.price_from_list,
                choose_lots: e.choose_lots,
                check: e.late || e.changed,
            })
            .collect();
        let total = |f: fn(&VgAccountPreview) -> i64| accounts.iter().map(f).sum::<i64>();
        let flagged = |f: fn(&Event) -> bool| {
            i64::try_from(self.events.iter().filter(|e| f(e)).count()).unwrap_or(i64::MAX)
        };
        let dates = self.events.iter().map(|e| e.date);
        VgPreview {
            files: names.to_vec(),
            first_date: dates.clone().min(),
            last_date: dates.max(),
            transactions: total(|a| a.new),
            duplicates: total(|a| a.duplicates),
            near: total(|a| a.near),
            before_start: total(|a| a.before_start),
            late: flagged(|e| e.late),
            changed: flagged(|e| e.changed),
            left_out: total(|a| a.left_out),
            securities: self
                .securities
                .iter()
                .map(|s| VgSecurityPreview {
                    ticker: s.ticker.clone(),
                    name: s.name.clone(),
                    used: s.used,
                    choice: s.choice.clone(),
                    existing: s.existing.is_some(),
                })
                .collect(),
            accounts,
            rows,
            warnings: self.warnings.clone(),
            errors: self.errors.clone(),
            imported_before: None,
        }
    }
}

pub(super) fn note(
    names: &[String],
    file: usize,
    line: Option<usize>,
    account: &str,
    msg: &str,
) -> ImportNote {
    let message = if names.len() > 1 {
        format!("{}: {msg}", names.get(file).map_or("", String::as_str))
    } else {
        msg.to_string()
    };
    ImportNote {
        line: line.map(|l| i64::try_from(l).unwrap_or(i64::MAX)),
        account: account.to_string(),
        message,
    }
}

fn mapping(account: &str, msg: String) -> ImportNote {
    ImportNote {
        line: None,
        account: account.to_string(),
        message: msg,
    }
}

/// Account numbers are the same: their digits, or with none, their
/// letters and digits.
pub(super) fn same_number(a: &str, b: &str) -> bool {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (da, db) = (digits(a), digits(b));
    if !da.is_empty() || !db.is_empty() {
        return da == db;
    }
    let alnum = |s: &str| {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .map(|c| c.to_ascii_uppercase())
            .collect::<String>()
    };
    let x = alnum(a);
    !x.is_empty() && x == alnum(b)
}

/// Decimal places a quantity needs.
pub(super) fn raw_places(q: Quantity) -> u32 {
    let mut r = q.raw().unsigned_abs();
    if r == 0 {
        return 0;
    }
    let mut p = 6;
    while p > 0 && r.is_multiple_of(10) {
        r /= 10;
        p -= 1;
    }
    p
}

/// Shares are the same when they differ by less than one unit of the
/// fewer decimal places of the two (91.19 and 91.195), counting at
/// least two: shares are never rounded to fewer, so 2 and 2.5 differ.
pub(super) fn qty_eq(a: Quantity, a_places: u32, b: Quantity, b_places: u32) -> bool {
    let fewer = a_places.max(2).min(b_places.max(2)).min(6);
    let unit = 10_i64.pow(6 - fewer);
    a.raw().abs_diff(b.raw()) < unit.unsigned_abs()
}

pub(super) fn days(a: Date, b: Date) -> i64 {
    a.days_since(b).abs()
}

fn title_case(s: &str) -> String {
    s.split_whitespace()
        .map(|w| {
            let lower = w.to_lowercase();
            if matches!(lower.as_str(), "etf" | "cl" | "reit") || w.len() <= 2 && w != "OF" {
                return w.to_string();
            }
            let mut c = lower.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect())
                .unwrap_or_default()
        })
        .collect::<Vec<String>>()
        .join(" ")
}

fn guess_type(name: &str, mmf: bool) -> SecurityType {
    let upper = name.to_uppercase();
    if mmf || upper.contains("MONEY MARKET") {
        SecurityType::MoneyMarket
    } else if upper.split_whitespace().any(|w| w == "ETF") {
        SecurityType::Etf
    } else {
        SecurityType::MutualFund
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RowType {
    Div,
    Reinv,
    Buy,
    Sell,
    CashIn,
    CashOut,
    SweepIn,
    SweepOut,
    ShareOut,
    ConvOut,
    ConvIn,
    Tax,
    ShareIn,
    Unknown,
}

fn row_type(kind: &str) -> RowType {
    match kind.trim().to_lowercase().as_str() {
        "dividend" => RowType::Div,
        "reinvestment" => RowType::Reinv,
        "buy" | "buy (exchange)" => RowType::Buy,
        "sell" | "sell (exchange)" => RowType::Sell,
        "contribution" | "funds received" => RowType::CashIn,
        "withdrawal" => RowType::CashOut,
        "sweep in" => RowType::SweepIn,
        "sweep out" => RowType::SweepOut,
        "transfer (outgoing)" => RowType::ShareOut,
        "conversion (outgoing)" => RowType::ConvOut,
        "conversion (incoming)" => RowType::ConvIn,
        // Fidelity's own (MIG-206).
        "tax withheld" => RowType::Tax,
        "shares received" => RowType::ShareIn,
        _ => RowType::Unknown,
    }
}

/// Whether a row's sign goes against its type: it takes back or corrects
/// another row (a dividend of -50.00, a purchase paying money in). The
/// money decides; for shares moved, the shares. A sale may list its
/// shares without a sign.
fn reversed(r: &Row) -> bool {
    let (net, shares) = (r.net.cents(), r.shares.raw());
    match row_type(&r.kind) {
        RowType::Div | RowType::CashIn => net < 0,
        RowType::CashOut | RowType::Tax => net > 0,
        RowType::Buy | RowType::Reinv | RowType::SweepIn => net > 0 || shares < 0,
        RowType::Sell | RowType::SweepOut => net < 0 || (net == 0 && shares > 0),
        RowType::ShareIn | RowType::ConvIn => shares < 0 || (shares == 0 && net < 0),
        RowType::ShareOut | RowType::ConvOut => shares > 0 || (shares == 0 && net > 0),
        RowType::Unknown => false,
    }
}

/// Rows that repeat a row of another file of the import, with the file
/// that has it: each copy of a row is entered once, as many times as the
/// file with the most copies has it (MIG-205).
fn repeated(parsed: &Parsed) -> HashMap<usize, usize> {
    /// Every field but the file and line.
    type Same = (String, Date, Date, String, String, Option<String>, [i64; 5]);
    let same = |r: &Row| -> Same {
        (
            r.account.clone(),
            r.trade,
            r.settle,
            r.kind.clone(),
            r.name.clone(),
            r.symbol.clone(),
            [
                r.shares.raw(),
                r.price.raw(),
                r.principal.cents(),
                r.fees.cents(),
                r.net.cents(),
            ],
        )
    };
    // The file that brought in each copy, in order.
    let mut copies: HashMap<Same, Vec<usize>> = HashMap::new();
    let mut seen: HashMap<(Same, usize), usize> = HashMap::new();
    let mut also = HashMap::new();
    for (ri, r) in parsed.rows.iter().enumerate() {
        let k = same(r);
        let n = seen.entry((k.clone(), r.file)).or_insert(0);
        let nth = *n;
        *n += 1;
        let files = copies.entry(k).or_default();
        match files.get(nth) {
            Some(&f) => {
                also.insert(ri, f);
            }
            None => files.push(r.file),
        }
    }
    also
}

fn abs(m: Money) -> Money {
    Money::from_cents(m.cents().abs())
}

fn qabs(q: Quantity) -> Quantity {
    Quantity::from_raw(q.raw().abs())
}

/// Shares of a money market fund at $1.00: the amount.
fn dollars_as_shares(m: Money) -> Quantity {
    Quantity::from_raw(m.cents().abs().saturating_mul(10_000))
}

fn event(row: &Row, acct: usize, kind: Kind) -> Event {
    Event {
        id: row.id,
        file: row.file,
        lines: vec![i64::try_from(row.line).unwrap_or(i64::MAX)],
        vanguard: row.kind.clone(),
        acct,
        date: row.trade,
        settle: row.settle,
        kind,
        ticker: row.symbol.clone(),
        sec: None,
        qty: qabs(row.shares),
        places: row.shares_places,
        amount: abs(row.net),
        commission: abs(row.fees),
        principal: abs(row.principal),
        shown_price: row.price,
        mmf: false,
        status: VgStatus::New,
        chosen: false,
        update: false,
        note: String::new(),
        matched: None,
        source: None,
        share_out: None,
        price_from_list: false,
        choose_lots: false,
        fitids: row.fitid.iter().cloned().collect(),
        fitid_seen: false,
        late: false,
        changed: false,
    }
}

fn left_out(e: &mut Event, why: &str) {
    e.kind = Kind::Nothing;
    e.status = VgStatus::LeftOut;
    e.note = why.into();
}

fn error(e: &mut Event, why: String) {
    e.kind = Kind::Nothing;
    e.status = VgStatus::Error;
    e.note = why;
}

pub(super) fn build(
    conn: &Connection,
    today: Date,
    parsed: &Parsed,
    names: &[String],
    options: &VanguardOptions,
) -> Result<Plan> {
    let mut p = Plan::default();
    for b in &parsed.bad {
        p.errors
            .push(note(names, b.file, Some(b.line), &b.account, &b.message));
    }
    let book_accounts = accounts::list(conn)?;
    let book_securities = securities::list(conn)?;
    let tickers: HashMap<crate::securities::SecurityId, String> = book_securities
        .iter()
        .filter_map(|s| s.fields.ticker.as_ref().map(|t| (s.id, t.to_uppercase())))
        .collect();

    // Accounts, in the order the files name them.
    let mut numbers: Vec<String> = Vec::new();
    for n in parsed
        .rows
        .iter()
        .map(|r| &r.account)
        .chain(parsed.holdings.iter().map(|h| &h.account))
    {
        if !numbers.contains(n) {
            numbers.push(n.clone());
        }
    }
    let mut registers: Vec<Vec<invest::InvRegisterRow>> = Vec::new();
    for n in &numbers {
        let (a, register) = account_plan(conn, today, &book_accounts, n, options, &mut p)?;
        p.accounts.push(a);
        registers.push(register);
    }
    let acct_of: HashMap<&str, usize> = numbers
        .iter()
        .enumerate()
        .map(|(i, n)| (n.as_str(), i))
        .collect();
    for r in &parsed.rows {
        let a = &mut p.accounts[acct_of[r.account.as_str()]];
        a.rows += 1;
        a.first = Some(a.first.map_or(r.trade, |d| d.min(r.trade)));
        a.last = Some(a.last.map_or(r.trade, |d| d.max(r.trade)));
    }

    // The money market: the settlement fund, what sweeps move, and what
    // the book calls a money market fund.
    let mut mmf: HashSet<String> = SETTLEMENT_FUNDS.iter().map(|s| (*s).to_string()).collect();
    for r in &parsed.rows {
        if matches!(row_type(&r.kind), RowType::SweepIn | RowType::SweepOut)
            && let Some(s) = &r.symbol
        {
            mmf.insert(s.clone());
        }
    }
    for s in &book_securities {
        if s.fields.security_type == SecurityType::MoneyMarket
            && let Some(t) = &s.fields.ticker
        {
            mmf.insert(t.to_uppercase());
        }
    }
    p.mmf.clone_from(&mmf);
    let is_mmf = |r: &Row| r.symbol.as_ref().is_some_and(|s| mmf.contains(s));

    let also = repeated(parsed);

    // Each Reinvestment with its Dividend: the same fund and amount, the
    // Reinvestment dated from the Dividend's trade date to its
    // settlement date; the nearest first.
    let mut pair_of: HashMap<usize, usize> = HashMap::new();
    let mut paired_div: HashSet<usize> = HashSet::new();
    for (ri, r) in parsed.rows.iter().enumerate() {
        let a = &p.accounts[acct_of[r.account.as_str()]];
        if row_type(&r.kind) != RowType::Reinv
            || a.id.is_none()
            || (is_mmf(r) && a.mmf_cash)
            || also.contains_key(&ri)
            || reversed(r)
        {
            continue;
        }
        let best = parsed
            .rows
            .iter()
            .enumerate()
            .filter(|(di, d)| {
                row_type(&d.kind) == RowType::Div
                    && !paired_div.contains(di)
                    && !also.contains_key(di)
                    && !reversed(d)
                    && d.account == r.account
                    && d.symbol == r.symbol
                    && abs(d.net) == abs(r.net)
                    && d.trade <= r.trade
                    && r.trade <= d.settle.max(d.trade)
            })
            .min_by_key(|(di, d)| (days(r.trade, d.trade), *di))
            .map(|(di, _)| di);
        if let Some(di) = best {
            pair_of.insert(ri, di);
            paired_div.insert(di);
        }
    }

    // Conversion targets.
    for ai in 0..p.accounts.len() {
        if parsed
            .rows
            .iter()
            .any(|r| r.account == p.accounts[ai].number && row_type(&r.kind) == RowType::ConvOut)
        {
            let roth = conversion_target(
                conn,
                &book_accounts,
                &p.accounts[ai],
                options,
                &mut p.errors,
            )?;
            p.accounts[ai].roth = roth;
        }
    }

    for (ri, r) in parsed.rows.iter().enumerate() {
        let ai = acct_of[r.account.as_str()];
        let a = &p.accounts[ai];
        let row_mmf = is_mmf(r);
        let mut e = event(r, ai, Kind::Nothing);
        if a.id.is_none() {
            left_out(&mut e, "account not imported");
            p.events.push(e);
            continue;
        }
        if let Some(&f) = also.get(&ri) {
            let other = names.get(f).map_or("", String::as_str);
            left_out(&mut e, &format!("also in {other}"));
            p.events.push(e);
            continue;
        }
        let as_cash = row_mmf && a.mmf_cash;
        e.mmf = row_mmf && !a.mmf_cash;
        // Between the cash and a fund held as cash nothing moves, either
        // way.
        let within_cash = as_cash
            && matches!(
                row_type(&r.kind),
                RowType::Reinv
                    | RowType::Buy
                    | RowType::Sell
                    | RowType::SweepIn
                    | RowType::SweepOut
            );
        if reversed(r) && !within_cash {
            if let Some(s) = a.start.filter(|&s| r.trade < s) {
                left_out(&mut e, &format!("before the start date {s}"));
            } else {
                let what = if r.net == Money::ZERO {
                    format!("{} shares", r.shares)
                } else {
                    r.net.to_string()
                };
                error(
                    &mut e,
                    format!(
                        "{} of {what}: the sign is the opposite of its type, so it takes \
                         back or corrects another row; leave it out and enter it by hand",
                        r.kind
                    ),
                );
            }
            p.events.push(e);
            continue;
        }
        let conversion = matches!(row_type(&r.kind), RowType::ConvOut | RowType::ConvIn);
        if (e.mmf || (as_cash && conversion)) && e.qty.is_zero() {
            e.qty = dollars_as_shares(r.net);
            e.places = 2;
        }
        match row_type(&r.kind) {
            RowType::Div if as_cash => {
                e.kind = Kind::Dividend;
                e.ticker = None;
                e.qty = Quantity::ZERO;
            }
            RowType::Div if paired_div.contains(&ri) => continue,
            RowType::Div => {
                e.kind = Kind::Dividend;
                e.qty = Quantity::ZERO;
            }
            RowType::Reinv if as_cash => left_out(&mut e, "money market held as cash"),
            RowType::Reinv => match pair_of.get(&ri) {
                Some(&di) => {
                    let d = &parsed.rows[di];
                    e.kind = Kind::Reinvest;
                    e.id = e.id.min(d.id);
                    e.lines = vec![
                        i64::try_from(d.line).unwrap_or(i64::MAX),
                        i64::try_from(r.line).unwrap_or(i64::MAX),
                    ];
                    e.vanguard = format!("{} + {}", d.kind, r.kind);
                    e.fitids.extend(d.fitid.iter().cloned());
                    e.commission = Money::ZERO;
                    if e.qty.is_zero() {
                        error(&mut e, "the reinvestment has no shares".into());
                    }
                }
                None => error(
                    &mut e,
                    "a Reinvestment with no Dividend of the same fund and amount".into(),
                ),
            },
            RowType::Buy | RowType::Sell if as_cash => {
                left_out(&mut e, "money market held as cash");
            }
            t @ (RowType::Buy | RowType::Sell) => {
                e.kind = if t == RowType::Buy {
                    Kind::Buy
                } else {
                    Kind::Sell
                };
                if e.ticker.is_none() || e.qty.is_zero() {
                    error(&mut e, "a trade with no fund or no shares".into());
                }
            }
            RowType::SweepIn | RowType::SweepOut if as_cash || e.ticker.is_none() => {
                left_out(&mut e, "sweep: money market held as cash");
            }
            t @ (RowType::SweepIn | RowType::SweepOut) => {
                e.kind = if t == RowType::SweepIn {
                    Kind::Buy
                } else {
                    Kind::Sell
                };
            }
            t @ (RowType::CashIn | RowType::CashOut) => {
                e.kind = if t == RowType::CashIn {
                    Kind::CashIn
                } else {
                    Kind::CashOut
                };
                e.ticker = None;
                e.qty = Quantity::ZERO;
                if e.amount == Money::ZERO {
                    left_out(&mut e, "no amount");
                }
            }
            // Cash sent to another account: a Cash out, like a
            // Withdrawal (MIG-205).
            RowType::ShareOut if e.ticker.is_none() && e.qty.is_zero() => {
                e.kind = Kind::CashOut;
                if e.amount == Money::ZERO {
                    left_out(&mut e, "no amount");
                }
            }
            RowType::Tax => {
                e.kind = Kind::Tax;
                e.ticker = None;
                e.qty = Quantity::ZERO;
                if e.amount == Money::ZERO {
                    left_out(&mut e, "no amount");
                }
            }
            // Money market shares held as cash: cash arriving.
            RowType::ShareIn if as_cash => {
                e.kind = Kind::CashIn;
                e.ticker = None;
                e.qty = Quantity::ZERO;
            }
            RowType::ShareIn => {
                e.kind = Kind::ShareIn;
                if e.ticker.is_none() || e.qty.is_zero() || e.amount == Money::ZERO {
                    error(
                        &mut e,
                        "shares received with no fund, shares or value".into(),
                    );
                }
            }
            RowType::ShareOut => {
                e.kind = Kind::ShareOut;
                e.amount = Money::ZERO;
                if e.ticker.is_none() || e.qty.is_zero() {
                    error(&mut e, "a transfer with no fund or no shares".into());
                }
            }
            t @ (RowType::ConvOut | RowType::ConvIn) => {
                e.kind = if t == RowType::ConvOut {
                    Kind::ConvOut
                } else {
                    Kind::ConvIn
                };
                if e.ticker.is_some() && e.qty.is_zero() {
                    error(&mut e, "a conversion of a fund with no shares".into());
                } else if row_mmf && !in_kind_in_register(&e, &registers[ai], &tickers) {
                    let roth_cash = a
                        .roth
                        .and_then(|id| book_accounts.iter().find(|b| b.id == id))
                        .and_then(|b| b.fields.investment.as_ref())
                        .is_some_and(|i| i.mmf_mode == MmfMode::Cash);
                    if as_cash {
                        in_cash(&mut e)?;
                    } else if t == RowType::ConvOut && roth_cash {
                        // Held as shares here, as cash there: sold, then
                        // converted in cash.
                        let sale = in_cash(&mut e)?;
                        p.events.push(sale);
                    }
                }
            }
            RowType::Unknown => error(&mut e, format!("unknown type {:?}", r.kind)),
        }
        p.events.push(e);
    }
    buy_converted_cash(&mut p, &mmf)?;
    // A conversion's added trade has its row's id, negative.
    p.events.sort_by_key(|e| (e.id.abs(), e.id));

    // Securities by ticker.
    let mut sec_of: HashMap<String, usize> = HashMap::new();
    for i in 0..p.events.len() {
        let e = &p.events[i];
        let needs = !matches!(
            e.kind,
            Kind::Nothing | Kind::CashIn | Kind::CashOut | Kind::Tax
        );
        let Some(ticker) = e.ticker.clone().filter(|_| needs) else {
            continue;
        };
        let si = match sec_of.get(&ticker) {
            Some(&si) => si,
            None => {
                let name = parsed
                    .rows
                    .iter()
                    .find(|r| r.symbol.as_ref() == Some(&ticker))
                    .map_or_else(|| ticker.clone(), |r| r.name.clone());
                let existing = securities::find_by_ticker(conn, &ticker)?;
                let choice = match (options.securities.get(&ticker), &existing) {
                    (Some(c), _) => c.clone(),
                    (None, Some(s)) => SecurityChoice::Existing { id: s.id },
                    (None, None) => SecurityChoice::Create {
                        name: title_case(&name),
                        ticker: Some(ticker.clone()),
                        security_type: guess_type(&name, mmf.contains(&ticker)),
                    },
                };
                let chosen = match &choice {
                    SecurityChoice::Existing { id } => securities::find(conn, *id)?,
                    SecurityChoice::Create { .. } => None,
                };
                if let SecurityChoice::Existing { id } = &choice
                    && chosen.is_none()
                {
                    p.errors.push(mapping(
                        "",
                        format!("{ticker}: security {} is not in the book", id.0),
                    ));
                }
                p.securities.push(SecPlan {
                    ticker: ticker.clone(),
                    name: title_case(&name),
                    choice,
                    existing: chosen,
                    used: 0,
                });
                sec_of.insert(ticker, p.securities.len() - 1);
                p.securities.len() - 1
            }
        };
        p.events[i].sec = Some(si);
    }

    // Rows a QFX import still in place took, by FITID (MIG-208).
    let wanted: Vec<(String, String)> = p
        .events
        .iter()
        .flat_map(|e| e.fitids.iter().map(|f| (f.key.clone(), f.id.clone())))
        .collect();
    let seen = import_fitids::recorded(conn, &wanted)?;
    let mut taken: HashSet<TxnId> = HashSet::new();
    for e in &mut p.events {
        if e.status != VgStatus::New || e.kind == Kind::Nothing {
            continue;
        }
        if let Some(txn) = e
            .fitids
            .iter()
            .find_map(|f| seen.get(&(f.key.clone(), f.id.clone())))
        {
            e.status = VgStatus::Duplicate;
            e.fitid_seen = true;
            e.matched = *txn;
            e.note = if txn.is_some() {
                "imported before (same FITID)"
            } else {
                "imported before, since deleted"
            }
            .into();
            taken.extend(*txn);
        }
    }

    // Start dates; the incoming side of a conversion waits for its pair.
    for e in &mut p.events {
        if e.status == VgStatus::New
            && e.kind != Kind::ConvIn
            && let Some(s) = p.accounts[e.acct].start
            && e.date < s
        {
            e.status = VgStatus::BeforeStart;
            e.note = format!("before the start date {s}");
        }
    }

    // Duplicates, account by account.
    for (ai, register) in registers.iter().enumerate() {
        let a = &p.accounts[ai];
        if a.id.is_none() {
            continue;
        }
        let mut regs = register_entries(register, &tickers, &mmf, a.mmf_cash);
        flag_changed(&mut p.events, ai, &regs);
        for r in &mut regs {
            r.used |= taken.contains(&r.txn);
        }
        let mine: Vec<usize> = {
            let mut v: Vec<usize> = (0..p.events.len())
                .filter(|&i| p.events[i].acct == ai)
                .collect();
            v.sort_by_key(|&i| (p.events[i].date, p.events[i].id));
            v
        };
        let claimed = claim_before_start(&p.events, &mine, &mut regs);
        match_duplicates(&mut p.events, &mine, &mut regs);
        flag_late(&mut p.events, &mine, &claimed, &mut regs);
    }

    pair_conversions(&mut p);
    warn_late_and_changed(&mut p);

    // Near matches chosen.
    for e in &mut p.events {
        if e.status == VgStatus::Near && options.update_near.contains(&e.id) {
            e.update = true;
        } else if e.status == VgStatus::Near && options.import_near.contains(&e.id) {
            e.chosen = true;
        }
    }

    money_sources(conn, &book_accounts, options, &mut p)?;
    share_outs(conn, &book_accounts, options, &mut p)?;

    // Roth target needed only for conversions to enter.
    for ai in 0..p.accounts.len() {
        let a = &p.accounts[ai];
        if a.roth.is_none()
            && p.events
                .iter()
                .any(|e| e.acct == ai && e.writes() && e.kind == Kind::ConvOut)
        {
            p.errors.push(mapping(
                &a.number,
                format!("{}: choose the Roth IRA its conversions go to", a.number),
            ));
        }
    }

    // Lots chosen by hand: FIFO now, listed to choose afterwards.
    for e in &mut p.events {
        if e.writes() && matches!(e.kind, Kind::Sell | Kind::ShareOut) {
            let account = p.accounts[e.acct].lot_method;
            let security = e
                .sec
                .and_then(|s| p.securities[s].existing.as_ref())
                .and_then(|s| s.fields.default_lot_method);
            if security.unwrap_or(account) == LotMethod::Specific {
                e.choose_lots = true;
            }
        }
    }

    for e in &p.events {
        if e.writes()
            && let Some(s) = e.sec
        {
            p.securities[s].used += 1;
        }
    }

    price_checks(&mut p, names)?;
    cash_below_zero(conn, &mut p)?;
    missing_conversions(conn, &book_accounts, &mut p)?;

    for e in &p.events {
        if e.status == VgStatus::Error {
            p.errors.push(note(
                names,
                e.file,
                e.lines.first().and_then(|l| usize::try_from(*l).ok()),
                &p.accounts[e.acct].number,
                &e.note,
            ));
        }
    }
    p.errors.sort_by(|a, b| {
        (a.line.is_some(), &a.account, a.line).cmp(&(b.line.is_some(), &b.account, b.line))
    });
    Ok(p)
}

fn account_plan(
    conn: &Connection,
    today: Date,
    book: &[Account],
    number: &str,
    options: &VanguardOptions,
    p: &mut Plan,
) -> Result<(AcctPlan, Vec<invest::InvRegisterRow>)> {
    let choice = match options.accounts.get(number) {
        Some(c) => c.clone(),
        None => {
            let found: Vec<&Account> = book
                .iter()
                .filter(|a| {
                    a.fields.account_type.is_investment()
                        && a.status == AccountStatus::Open
                        && same_number(&a.fields.account_number, number)
                })
                .collect();
            match found.as_slice() {
                [one] => VgAccountChoice::Existing { id: one.id },
                [] => VgAccountChoice::Skip,
                _ => {
                    p.warnings.push(mapping(
                        number,
                        format!("{number}: several accounts have this number; choose one"),
                    ));
                    VgAccountChoice::Skip
                }
            }
        }
    };
    let mut a = AcctPlan {
        number: number.to_string(),
        choice: choice.clone(),
        id: None,
        name: None,
        mmf_cash: true,
        cash_account: None,
        lot_method: LotMethod::Fifo,
        default_start: None,
        start: None,
        source: None,
        roth: None,
        rows: 0,
        first: None,
        last: None,
    };
    let VgAccountChoice::Existing { id } = choice else {
        return Ok((a, Vec::new()));
    };
    let Some(acct) = book.iter().find(|b| b.id == id) else {
        p.errors.push(mapping(
            number,
            format!("{number}: account {} is not in the book", id.0),
        ));
        return Ok((a, Vec::new()));
    };
    let Some(inv) = acct
        .fields
        .investment
        .as_ref()
        .filter(|_| acct.status == AccountStatus::Open)
    else {
        p.errors.push(mapping(
            number,
            format!(
                "{number}: {} is not an open investment account",
                acct.fields.name
            ),
        ));
        return Ok((a, Vec::new()));
    };
    a.id = Some(id);
    a.name = Some(acct.fields.name.clone());
    a.mmf_cash = inv.mmf_mode == MmfMode::Cash;
    a.lot_method = inv.default_lot_method;
    a.cash_account = Some(invest_repo::cash_account(conn, id)?);
    let register = invest::register(conn, id, today)?.rows;
    // Five days (WINDOW) before the newest entry, so trades typed by hand
    // just before it are still checked against the file (MIG-205). Entries
    // dated after today don't count (#125).
    let newest = register.iter().filter(|r| !r.future).map(|r| r.date).max();
    a.default_start = newest.map(|d| d.add_days(-WINDOW).unwrap_or(d));
    a.start = match options.start_dates.get(number) {
        Some(d) => *d,
        None => a.default_start,
    };
    Ok((a, register))
}

/// A register entry as the matching sees it.
#[derive(Debug, Clone)]
struct Reg {
    txn: TxnId,
    date: Date,
    kind: Kind,
    ticker: Option<String>,
    qty: Option<Quantity>,
    amount: Money,
    used: bool,
}

fn register_entries(
    rows: &[invest::InvRegisterRow],
    tickers: &HashMap<crate::securities::SecurityId, String>,
    mmf: &HashSet<String>,
    mmf_cash: bool,
) -> Vec<Reg> {
    rows.iter()
        .filter_map(|r| {
            let mut ticker = r.security.and_then(|s| tickers.get(&s).cloned());
            let cash_mmf = mmf_cash && ticker.as_ref().is_some_and(|t| mmf.contains(t));
            let kind = match r.action {
                InvAction::ReinvestDividend if r.security.is_none() || cash_mmf => {
                    ticker = None;
                    Kind::Dividend
                }
                InvAction::ReinvestDividend => Kind::Reinvest,
                InvAction::Dividend => {
                    if cash_mmf {
                        ticker = None;
                    }
                    Kind::Dividend
                }
                InvAction::Buy => Kind::Buy,
                InvAction::Sell => Kind::Sell,
                InvAction::CashIn => Kind::CashIn,
                // A QCD leaves as a withdrawal on the broker's side.
                InvAction::CashOut | InvAction::Qcd => Kind::CashOut,
                InvAction::TaxWithholding => Kind::Tax,
                InvAction::SharesRemoved => Kind::ShareOut,
                InvAction::TransferShares if !r.incoming => Kind::ShareOut,
                InvAction::SharesAdded | InvAction::TransferShares => Kind::ShareIn,
                InvAction::RothConversion if r.incoming => Kind::ConvIn,
                InvAction::RothConversion => Kind::ConvOut,
                _ => return None,
            };
            if matches!(kind, Kind::CashIn | Kind::CashOut | Kind::Tax) {
                ticker = None;
            }
            Some(Reg {
                txn: r.txn_id,
                date: r.date,
                kind,
                ticker,
                qty: r.quantity.map(qabs),
                amount: abs(r.amount),
                used: false,
            })
        })
        .collect()
}

enum Fit {
    Yes,
    Near(String),
    No,
}

struct Want<'a> {
    kind: Kind,
    ticker: &'a Option<String>,
    qty: Quantity,
    places: u32,
    amount: Money,
    commission: Money,
}

impl<'a> Want<'a> {
    fn of(e: &'a Event) -> Want<'a> {
        Want {
            kind: e.kind,
            ticker: &e.ticker,
            qty: e.qty,
            places: e.places,
            amount: e.amount,
            commission: e.commission,
        }
    }

    fn fit(&self, r: &Reg) -> Fit {
        if r.used || r.kind != self.kind || r.ticker != *self.ticker {
            return Fit::No;
        }
        let q_ok = r
            .qty
            .is_some_and(|rq| qty_eq(self.qty, self.places, rq, raw_places(rq)));
        let a_ok = r.amount == self.amount;
        match self.kind {
            Kind::Reinvest | Kind::Buy | Kind::Sell => {
                if q_ok && a_ok {
                    Fit::Yes
                } else if a_ok {
                    Fit::Near(format!(
                        "shares {} here, {} in the register",
                        self.qty,
                        r.qty.unwrap_or_default()
                    ))
                } else if q_ok
                    && self.commission != Money::ZERO
                    && r.amount.cents().abs_diff(self.amount.cents())
                        == self.commission.cents().unsigned_abs()
                {
                    Fit::Near(format!(
                        "amount {} here, {} in the register: the commission",
                        self.amount, r.amount
                    ))
                } else {
                    Fit::No
                }
            }
            Kind::Dividend | Kind::CashIn | Kind::CashOut | Kind::Tax => {
                if a_ok {
                    Fit::Yes
                } else {
                    Fit::No
                }
            }
            Kind::ShareOut | Kind::ShareIn | Kind::ConvOut | Kind::ConvIn => {
                let ok = if self.ticker.is_some() { q_ok } else { a_ok };
                if ok { Fit::Yes } else { Fit::No }
            }
            Kind::Nothing => Fit::No,
        }
    }
}

fn duplicate(e: &mut Event, r: &mut Reg, how: &str) {
    r.used = true;
    e.status = VgStatus::Duplicate;
    e.matched = Some(r.txn);
    e.note = if r.date == e.date {
        format!("already in the register{how}")
    } else {
        format!("already in the register{how}, dated {}", r.date)
    };
}

/// The register entry closest in date that `ok` accepts.
fn closest(regs: &[Reg], date: Date, ok: impl Fn(&Reg) -> bool) -> Option<usize> {
    regs.iter()
        .enumerate()
        .filter(|(_, r)| !r.used && days(r.date, date) <= WINDOW && ok(r))
        .min_by_key(|(i, r)| (days(r.date, date), *i))
        .map(|(i, _)| i)
}

/// MIG-205's duplicate rules, in order: the same date, within five
/// days, a day's rows against their total, a Reinvest dividend against a
/// Dividend and a Buy, then near matches. Each register entry matches
/// once.
fn match_duplicates(events: &mut [Event], mine: &[usize], regs: &mut [Reg]) {
    let open = |e: &Event| e.status == VgStatus::New && e.kind != Kind::Nothing;
    // 1. The same date.
    for &i in mine {
        if !open(&events[i]) {
            continue;
        }
        let want = Want::of(&events[i]);
        let date = events[i].date;
        if let Some(ri) = regs
            .iter()
            .position(|r| r.date == date && matches!(want.fit(r), Fit::Yes))
        {
            duplicate(&mut events[i], &mut regs[ri], "");
        }
    }
    // 2. Within five days, the nearest first.
    for &i in mine {
        if !open(&events[i]) {
            continue;
        }
        let want = Want::of(&events[i]);
        if let Some(ri) = closest(regs, events[i].date, |r| matches!(want.fit(r), Fit::Yes)) {
            duplicate(&mut events[i], &mut regs[ri], "");
        }
    }
    // 3. A day's rows of one kind and fund against their total.
    let mut groups: BTreeMap<(Date, Kind, Option<String>), Vec<usize>> = BTreeMap::new();
    for &i in mine {
        let e = &events[i];
        if open(e) && !matches!(e.kind, Kind::ConvIn | Kind::ConvOut) {
            groups
                .entry((e.date, e.kind, e.ticker.clone()))
                .or_default()
                .push(i);
        }
    }
    for ((date, kind, ticker), members) in groups {
        if members.len() < 2 {
            continue;
        }
        let sum_q: i64 = members.iter().map(|&i| events[i].qty.raw()).sum();
        let sum_a: i64 = members.iter().map(|&i| events[i].amount.cents()).sum();
        let sum_c: i64 = members.iter().map(|&i| events[i].commission.cents()).sum();
        let want = Want {
            kind,
            ticker: &ticker,
            qty: Quantity::from_raw(sum_q),
            places: members.iter().map(|&i| events[i].places).max().unwrap_or(6),
            amount: Money::from_cents(sum_a),
            commission: Money::from_cents(sum_c),
        };
        if let Some(ri) = closest(regs, date, |r| matches!(want.fit(r), Fit::Yes)) {
            let how = format!(" as the total of {} rows", members.len());
            for &i in &members {
                regs[ri].used = false;
                duplicate(&mut events[i], &mut regs[ri], &how);
            }
        }
    }
    // 4. A Reinvest dividend entered as a Dividend and a Buy.
    for &i in mine {
        let e = &events[i];
        if !open(e) || e.kind != Kind::Reinvest {
            continue;
        }
        let (date, amount, qty, places) = (e.date, e.amount, e.qty, e.places);
        let ticker = e.ticker.clone();
        let buy_for = |d: &Reg, regs: &[Reg]| {
            regs.iter().position(|b| {
                !b.used
                    && b.kind == Kind::Buy
                    && b.date == d.date
                    && b.ticker == ticker
                    && b.amount == amount
                    && b.qty
                        .is_some_and(|bq| qty_eq(qty, places, bq, raw_places(bq)))
            })
        };
        let found = closest(regs, date, |d| {
            d.kind == Kind::Dividend
                && d.ticker == ticker
                && d.amount == amount
                && buy_for(d, regs).is_some()
        });
        if let Some(di) = found
            && let Some(bi) = buy_for(&regs[di], regs)
        {
            regs[bi].used = true;
            duplicate(&mut events[i], &mut regs[di], " as a Dividend and a Buy");
        }
    }
    // 5. Near matches: listed, left out unless chosen.
    for &i in mine {
        if !open(&events[i]) || events[i].kind == Kind::ConvIn {
            continue;
        }
        let want = Want::of(&events[i]);
        let found = regs
            .iter()
            .enumerate()
            .filter(|(_, r)| days(r.date, events[i].date) <= WINDOW)
            .filter_map(|(ri, r)| match want.fit(r) {
                Fit::Near(why) => Some((days(r.date, events[i].date), ri, why)),
                _ => None,
            })
            .min_by_key(|(d, ri, _)| (*d, *ri));
        if let Some((_, ri, why)) = found {
            regs[ri].used = true;
            let e = &mut events[i];
            e.status = VgStatus::Near;
            e.matched = Some(regs[ri].txn);
            e.note = format!("near match in the register on {}: {why}", regs[ri].date);
        }
    }
}

/// Register entries that are those of rows before the start date, taken
/// before the later rows are matched: an entry that fits both goes to
/// the nearer row. Gives the rows that have theirs.
fn claim_before_start(events: &[Event], mine: &[usize], regs: &mut [Reg]) -> HashSet<usize> {
    let mut near: Vec<(i64, usize, usize)> = Vec::new();
    for &i in mine {
        let e = &events[i];
        let open = matches!(e.status, VgStatus::BeforeStart | VgStatus::New);
        if !open || e.kind == Kind::Nothing {
            continue;
        }
        let want = Want::of(e);
        for (ri, r) in regs.iter().enumerate() {
            let apart = days(r.date, e.date);
            if apart <= WINDOW && matches!(want.fit(r), Fit::Yes) {
                near.push((apart, i, ri));
            }
        }
    }
    near.sort_by_key(|&(apart, i, ri)| (apart, events[i].date, i, ri));
    let mut claimed = HashSet::new();
    let mut later = HashSet::new();
    let mut held = HashSet::new();
    for (_, i, ri) in near {
        if claimed.contains(&i) || later.contains(&i) || held.contains(&ri) {
            continue;
        }
        held.insert(ri);
        if events[i].status == VgStatus::BeforeStart {
            regs[ri].used = true;
            claimed.insert(i);
        } else {
            later.insert(i);
        }
    }
    claimed
}

/// Rows before the start date with nothing like them in what the other
/// rows left of the register: posted late, perhaps (#125). They stay
/// left out.
fn flag_late(events: &mut [Event], mine: &[usize], claimed: &HashSet<usize>, regs: &mut [Reg]) {
    let before: Vec<usize> = mine
        .iter()
        .copied()
        .filter(|&i| events[i].status == VgStatus::BeforeStart && !claimed.contains(&i))
        .collect();
    let mut tried: Vec<Event> = before
        .iter()
        .map(|&i| Event {
            status: VgStatus::New,
            ..events[i].clone()
        })
        .collect();
    let all: Vec<usize> = (0..tried.len()).collect();
    match_duplicates(&mut tried, &all, regs);
    for (&i, t) in before.iter().zip(&tried) {
        if t.status == VgStatus::New {
            events[i].late = true;
            events[i].note.push_str("; not in the register");
        }
    }
}

/// Rows left out by FITID whose register entry has another amount, other
/// shares, or a date beyond the window: corrected by the broker, or
/// changed by hand (#125). Rows that went to one entry as its total are
/// compared as their total.
fn flag_changed(events: &mut [Event], acct: usize, regs: &[Reg]) {
    let mut by_txn: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (i, e) in events.iter().enumerate() {
        if e.acct == acct
            && e.fitid_seen
            && let Some(t) = e.matched
        {
            by_txn.entry(t.0).or_default().push(i);
        }
    }
    for (txn, members) in by_txn {
        let Some(r) = regs.iter().find(|r| r.txn.0 == txn) else {
            continue;
        };
        let first = &events[members[0]];
        let mut why: Vec<String> = Vec::new();
        if first.moves_cash() || first.kind == Kind::Reinvest {
            let amount = Money::from_cents(members.iter().map(|&i| events[i].amount.cents()).sum());
            if amount != r.amount {
                why.push(format!(
                    "amount {amount} here, {} in the register",
                    r.amount
                ));
            }
        }
        let qty = Quantity::from_raw(members.iter().map(|&i| events[i].qty.raw()).sum());
        let places = members.iter().map(|&i| events[i].places).max().unwrap_or(6);
        if let Some(rq) = r.qty
            && !qty.is_zero()
            && !rq.is_zero()
            && !qty_eq(qty, places, rq, raw_places(rq))
        {
            why.push(format!("shares {qty} here, {rq} in the register"));
        }
        if days(first.date, r.date) > WINDOW {
            why.push(format!(
                "dated {} here, {} in the register",
                first.date, r.date
            ));
        }
        if why.is_empty() {
            continue;
        }
        let why = why.join("; ");
        for i in members {
            events[i].changed = true;
            events[i].note = format!("imported before (same FITID), but differs: {why}");
        }
    }
}

/// Rows named in one note before "and N more".
const NAMED: usize = 5;

/// One note per account for its late rows, one for its changed rows.
fn warn_late_and_changed(p: &mut Plan) {
    for (ai, a) in p.accounts.iter().enumerate() {
        let named = |flag: fn(&Event) -> bool, figures: bool| {
            let mut rows: Vec<&Event> = p
                .events
                .iter()
                .filter(|e| e.acct == ai && flag(e))
                .collect();
            rows.sort_by_key(|e| (e.date, e.id));
            let mut names: Vec<String> = rows
                .iter()
                .take(NAMED)
                .map(|e| {
                    let mut s = format!("{} {}", e.date, e.label());
                    if let Some(t) = &e.ticker {
                        s.push_str(&format!(" {t}"));
                    }
                    if figures {
                        if e.amount != Money::ZERO {
                            s.push_str(&format!(" {}", e.amount));
                        }
                    } else if let Some((_, why)) = e.note.split_once("differs: ") {
                        s.push_str(&format!(" ({why})"));
                    }
                    s
                })
                .collect();
            if rows.len() > NAMED {
                names.push(format!("and {} more", rows.len() - NAMED));
            }
            (rows.len(), names.join(", "))
        };
        let (late, late_names) = named(|e| e.late, true);
        let (changed, changed_names) = named(|e| e.changed, false);
        if late > 0 {
            p.warnings.push(mapping(
                &a.number,
                format!(
                    "{}: {late} row(s) before the start date {} are left out but not in the \
                     register: {late_names}. If one is missing, set an earlier start date.",
                    a.number,
                    a.start.map_or_else(String::new, |d| d.to_string()),
                ),
            ));
        }
        if changed > 0 {
            p.warnings.push(mapping(
                &a.number,
                format!(
                    "{}: {changed} row(s) imported before differ from the register: \
                     {changed_names}. If the file is right, correct the register entry.",
                    a.number,
                ),
            ));
        }
    }
}

fn conversion_target(
    conn: &Connection,
    book: &[Account],
    a: &AcctPlan,
    options: &VanguardOptions,
    errors: &mut Vec<ImportNote>,
) -> Result<Option<AccountId>> {
    let Some(me) = a.id else {
        return Ok(None);
    };
    let valid = |id: AccountId| {
        id != me
            && book.iter().any(|b| {
                b.id == id
                    && b.status == AccountStatus::Open
                    && b.fields.account_type == AccountType::RothIra
            })
    };
    if let Some(&id) = options.roth.get(&a.number) {
        if valid(id) {
            return Ok(Some(id));
        }
        errors.push(mapping(
            &a.number,
            format!(
                "{}: the conversion target is not an open Roth IRA",
                a.number
            ),
        ));
        return Ok(None);
    }
    if let Some(id) = settings::get(conn, &roth_key(me))?
        .and_then(|s| s.trim().parse::<i64>().ok())
        .map(AccountId)
        .filter(|&id| valid(id))
    {
        return Ok(Some(id));
    }
    let roths: Vec<AccountId> = book.iter().map(|b| b.id).filter(|&id| valid(id)).collect();
    Ok(match roths.as_slice() {
        [one] => Some(*one),
        _ => None,
    })
}

/// Whether the register has this conversion of a money market fund in
/// kind: then it stays in kind.
fn in_kind_in_register(
    e: &Event,
    register: &[invest::InvRegisterRow],
    tickers: &HashMap<crate::securities::SecurityId, String>,
) -> bool {
    register.iter().any(|r| {
        r.action == InvAction::RothConversion
            && r.incoming == (e.kind == Kind::ConvIn)
            && r.security.and_then(|s| tickers.get(&s)) == e.ticker.as_ref()
            && days(r.date, e.date) <= WINDOW
            && r.quantity
                .map(qabs)
                .is_some_and(|rq| qty_eq(e.qty, e.places, rq, raw_places(rq)))
    })
}

/// Makes a money market fund's conversion one in cash, at $1.00 a share
/// when the file has no amount (MIG-205). Returns the trade of those
/// shares, for a side that holds the fund as a security: a Sell before
/// the outgoing side, a Buy after the incoming one.
fn in_cash(e: &mut Event) -> Result<Event> {
    if e.amount == Money::ZERO {
        e.amount = extended_value(e.qty, Price::from_raw(1_000_000))?;
    }
    let mut trade = e.clone();
    trade.id = -e.id;
    trade.kind = if e.kind == Kind::ConvOut {
        Kind::Sell
    } else {
        Kind::Buy
    };
    trade.commission = Money::ZERO;
    trade.fitids.clear();
    e.ticker = None;
    e.qty = Quantity::ZERO;
    e.mmf = false;
    Ok(trade)
}

/// A money market fund arriving in a Roth IRA that holds it as a
/// security, from an IRA that holds it as cash: converted in cash, then
/// bought.
fn buy_converted_cash(p: &mut Plan, mmf: &HashSet<String>) -> Result<()> {
    let mut buys = Vec::new();
    for i in 0..p.events.len() {
        let e = &p.events[i];
        if e.kind != Kind::ConvIn || !e.ticker.as_ref().is_some_and(|t| mmf.contains(t)) {
            continue;
        }
        let me = p.accounts[e.acct].id;
        let mut cash = e.clone();
        let buy = in_cash(&mut cash)?;
        let from_cash = p.events.iter().any(|o| {
            o.kind == Kind::ConvOut
                && o.ticker.is_none()
                && p.accounts[o.acct].roth == me
                && o.amount == cash.amount
                && days(o.date, cash.date) <= WINDOW
        });
        if from_cash && me.is_some() {
            p.events[i] = cash;
            buys.push(buy);
        }
    }
    p.events.extend(buys);
    Ok(())
}

/// Each Conversion (incoming) not in its register is the other side of
/// an outgoing one in the import.
fn pair_conversions(p: &mut Plan) {
    let mut taken: HashSet<usize> = HashSet::new();
    for i in 0..p.events.len() {
        let e = &p.events[i];
        if e.kind != Kind::ConvIn || e.status != VgStatus::New {
            continue;
        }
        let me = p.accounts[e.acct].id;
        let found = p
            .events
            .iter()
            .enumerate()
            .filter(|(oi, o)| {
                o.kind == Kind::ConvOut
                    && !taken.contains(oi)
                    && me.is_some()
                    && p.accounts[o.acct].roth == me
                    && o.ticker == e.ticker
                    && days(o.date, e.date) <= WINDOW
                    && if e.ticker.is_some() {
                        qty_eq(o.qty, o.places, e.qty, e.places)
                    } else {
                        o.amount == e.amount
                    }
            })
            .min_by_key(|(oi, o)| (days(o.date, e.date), *oi))
            .map(|(oi, o)| (oi, p.accounts[o.acct].number.clone(), o.date));
        let start = p.accounts[e.acct].start;
        let e = &mut p.events[i];
        match found {
            Some((oi, number, date)) => {
                taken.insert(oi);
                e.status = VgStatus::Paired;
                e.note = format!("the other side of the conversion from {number} on {date}");
            }
            None if start.is_some_and(|s| e.date < s) => {
                e.status = VgStatus::BeforeStart;
                e.late = true;
                e.note = format!(
                    "before the start date {}; not in the register",
                    start.unwrap_or(e.date)
                );
            }
            // Nothing to enter on this side: say so, and go on.
            None => {
                e.kind = Kind::Nothing;
                e.status = VgStatus::LeftOut;
                e.note = "the conversion's outgoing side is in neither the book nor the \
                          import: import the traditional IRA's file too"
                    .into();
                let line = e.lines.first().copied();
                let msg = format!("{}: {}", e.date, e.note);
                let number = p.accounts[e.acct].number.clone();
                p.warnings.push(ImportNote {
                    line,
                    account: number,
                    message: msg,
                });
            }
        }
    }
}

fn valid_source(
    book: &[Account],
    cats: &HashSet<crate::categories::CategoryId>,
    t: Target,
) -> bool {
    match t {
        Target::Account(id) => book.iter().any(|b| {
            b.id == id && b.status == AccountStatus::Open && !b.fields.account_type.is_investment()
        }),
        Target::Category(c) => cats.contains(&c),
    }
}

fn money_sources(
    conn: &Connection,
    book: &[Account],
    options: &VanguardOptions,
    p: &mut Plan,
) -> Result<()> {
    let cats: HashSet<_> = categories::list(conn)?.into_iter().map(|c| c.id).collect();
    for ai in 0..p.accounts.len() {
        let a = &p.accounts[ai];
        let Some(id) = a.id else { continue };
        let source = match options.sources.get(&a.number) {
            Some(&t) if valid_source(book, &cats, t) => Some(t),
            Some(_) => {
                p.errors.push(mapping(
                    &a.number,
                    format!(
                        "{}: the money source must be an open account outside investments, or a category",
                        a.number
                    ),
                ));
                None
            }
            None => settings::get(conn, &source_key(id))?
                .and_then(|s| parse_source(&s))
                .filter(|&t| valid_source(book, &cats, t)),
        };
        p.accounts[ai].source = source;
    }
    let mut missing: Vec<usize> = Vec::new();
    for e in &mut p.events {
        if !matches!(e.kind, Kind::CashIn | Kind::CashOut) {
            continue;
        }
        let own = options
            .row_sources
            .iter()
            .find(|r| r.row == e.id)
            .map(|r| r.source)
            .filter(|&t| valid_source(book, &cats, t));
        e.source = own.or(p.accounts[e.acct].source);
        if e.writes() && e.source.is_none() && !missing.contains(&e.acct) {
            missing.push(e.acct);
        }
    }
    for ai in missing {
        let n = &p.accounts[ai].number;
        p.errors.push(mapping(
            n,
            format!("{n}: choose where its money comes from and goes (the money source)"),
        ));
    }
    Ok(())
}

fn share_outs(
    conn: &Connection,
    book: &[Account],
    options: &VanguardOptions,
    p: &mut Plan,
) -> Result<()> {
    let noncash = tax_codes::category_paths(conn)?
        .get("charity:noncash")
        .copied()
        .map(Target::Category);
    for e in &mut p.events {
        if e.kind != Kind::ShareOut {
            continue;
        }
        let me = p.accounts[e.acct].id;
        let choice = match options.share_outs.iter().find(|s| s.row == e.id) {
            Some(s) => s.choice.clone(),
            None => {
                let listed = match e.sec.and_then(|s| p.securities[s].existing.as_ref()) {
                    Some(s) => securities::find_price(conn, s.id, e.date)?.map(|pp| pp.price),
                    None => None,
                };
                e.price_from_list = listed.is_some();
                ShareOutChoice::Gift {
                    price: listed,
                    to: noncash,
                }
            }
        };
        if e.writes() {
            match &choice {
                ShareOutChoice::Gift { price: None, .. } => {
                    e.status = VgStatus::Error;
                    e.note =
                        "the gift needs its price per share (fair market value on the receipt)"
                            .into();
                }
                ShareOutChoice::Transfer { to } => {
                    let ok = Some(*to) != me
                        && book.iter().any(|b| {
                            b.id == *to
                                && b.status == AccountStatus::Open
                                && b.fields.account_type.is_investment()
                        });
                    if !ok {
                        e.status = VgStatus::Error;
                        e.note = "shares go to another open investment account".into();
                    }
                }
                ShareOutChoice::Gift { .. } => {}
            }
        }
        e.share_out = Some(choice);
    }
    Ok(())
}

/// Rows whose shares × shown price is further from the amount than
/// Vanguard's rounding (shares to 3 places, price to 2) explains.
fn price_checks(p: &mut Plan, names: &[String]) -> Result<()> {
    for e in &p.events {
        if !e.writes()
            || e.mmf
            || !matches!(e.kind, Kind::Buy | Kind::Sell | Kind::Reinvest)
            || e.shown_price.raw() <= 0
        {
            continue;
        }
        let gross = match e.kind {
            Kind::Buy => e.principal.cents() - e.commission.cents(),
            Kind::Sell => e.principal.cents() + e.commission.cents(),
            _ => e.principal.cents(),
        };
        let shown = extended_value(e.qty, e.shown_price)?;
        let gap = Decimal::new((shown.cents() - gross).abs(), 2);
        let tol = e.shown_price.to_decimal() * Decimal::new(5, 4)
            + e.qty.to_decimal() * Decimal::new(5, 3)
            + Decimal::new(1, 2);
        if gap > tol {
            let price = e.price()?.map_or_else(String::new, |p| p.to_string());
            p.warnings.push(note(
                names,
                e.file,
                e.lines.last().and_then(|l| usize::try_from(*l).ok()),
                &p.accounts[e.acct].number,
                &format!(
                    "{} × {} is {shown}, not {}; the price is worked out from the amount: {price}",
                    e.qty,
                    e.shown_price,
                    Money::from_cents(gross)
                ),
            ));
        }
    }
    Ok(())
}

/// Shares short by less than this are rounding, not a missing row.
const SHORT: i64 = 10_000;

/// A QFX sells or sends out more of a fund than a Roth IRA holds:
/// Vanguard's QFX leaves out Roth conversions (MIG-208).
fn missing_conversions(conn: &Connection, book: &[Account], p: &mut Plan) -> Result<()> {
    for a in &p.accounts {
        let Some(id) = a.id else { continue };
        if !book
            .iter()
            .any(|b| b.id == id && b.fields.account_type == AccountType::RothIra)
        {
            continue;
        }
        let here = |e: &Event| p.accounts[e.acct].id == Some(id);
        // By fund, the first day it is short: shares taken, shares held.
        let mut short: BTreeMap<&str, (Date, i64, i64)> = BTreeMap::new();
        for e in p.events.iter().filter(|e| {
            here(e)
                && e.writes()
                && !e.fitids.is_empty()
                && matches!(e.kind, Kind::Sell | Kind::ShareOut)
        }) {
            let (Some(ticker), Some(sec)) = (e.ticker.as_deref(), e.sec) else {
                continue;
            };
            let mut held: i64 = 0;
            if let Some(s) = &p.securities[sec].existing {
                for l in invest_repo::open_lots(conn, Some(id), Some(s.id), e.date)? {
                    held += l.open_quantity.raw();
                }
            }
            let mut taken: i64 = 0;
            for o in p
                .events
                .iter()
                .filter(|o| o.writes() && o.sec == Some(sec) && o.date <= e.date)
            {
                if here(o) {
                    let n = o.shares();
                    held += n.max(0);
                    taken -= n.min(0);
                } else if o.kind == Kind::ConvOut && p.accounts[o.acct].roth == Some(id) {
                    held += o.qty.raw();
                }
            }
            if taken - held >= SHORT && short.get(ticker).is_none_or(|(d, ..)| e.date < *d) {
                short.insert(ticker, (e.date, taken, held));
            }
        }
        if short.is_empty() {
            continue;
        }
        let mut names: Vec<String> = short
            .iter()
            .take(NAMED)
            .map(|(t, (d, taken, held))| {
                format!(
                    "{t} on {d} ({} out, {} held)",
                    Quantity::from_raw(*taken),
                    Quantity::from_raw(*held)
                )
            })
            .collect();
        if short.len() > NAMED {
            names.push(format!("and {} more", short.len() - NAMED));
        }
        p.warnings.push(mapping(
            &a.number,
            format!(
                "{}: more shares leave than the account holds: {}. A Roth conversion may be \
                 missing: Vanguard's QFX can leave them out. Download the same dates as CSV \
                 and import that instead, or enter the conversion first.",
                a.number,
                names.join(", ")
            ),
        ));
    }
    Ok(())
}

/// Days the import takes an account's cash below zero (INV-310).
fn cash_below_zero(conn: &Connection, p: &mut Plan) -> Result<()> {
    for (ai, a) in p.accounts.iter().enumerate() {
        let Some(cash_account) = a.cash_account else {
            continue;
        };
        let mut new: BTreeMap<Date, i64> = BTreeMap::new();
        for e in p
            .events
            .iter()
            .filter(|e| e.acct == ai && e.writes() && e.moves_cash())
        {
            *new.entry(e.date).or_default() += e.cash().cents();
        }
        // Cash converted into this account.
        for e in p.events.iter().filter(|e| {
            e.writes()
                && e.kind == Kind::ConvOut
                && e.ticker.is_none()
                && a.id.is_some()
                && p.accounts[e.acct].roth == a.id
        }) {
            *new.entry(e.date).or_default() += e.amount.cents();
        }
        if new.is_empty() {
            continue;
        }
        let mut days: BTreeMap<Date, (i64, i64)> = BTreeMap::new();
        for (d, m) in invest_repo::cash_by_day(conn, cash_account)? {
            days.entry(d).or_default().0 += m.cents();
        }
        for (d, m) in new {
            days.entry(d).or_default().1 += m;
        }
        let (mut before, mut after) = (0_i64, 0_i64);
        let mut start: Option<(Date, bool)> = None;
        let mut ranges: Vec<String> = Vec::new();
        for (d, (old, added)) in days {
            before += old;
            after += old + added;
            match start {
                None if after < 0 => start = Some((d, before >= 0)),
                Some((s, newly)) if after >= 0 => {
                    if newly {
                        ranges.push(format!("{s} to {d}"));
                    }
                    start = None;
                }
                Some((s, newly)) if before >= 0 && !newly => start = Some((s, true)),
                _ => {}
            }
        }
        if let Some((s, true)) = start {
            ranges.push(format!("from {s}"));
        }
        if !ranges.is_empty() {
            p.warnings.push(mapping(
                &a.number,
                format!("{}: cash below zero {}", a.number, ranges.join(", ")),
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(s: &str) -> Quantity {
        s.parse().unwrap()
    }

    #[test]
    fn shares_are_equal_within_the_fewer_places() {
        assert!(qty_eq(q("91.19"), 2, q("91.195"), raw_places(q("91.195"))));
        assert!(!qty_eq(q("91.19"), 2, q("91.2"), 2));
        assert!(qty_eq(q("33.120"), 3, q("33.12"), raw_places(q("33.12"))));
        assert!(!qty_eq(q("33.121"), 3, q("33.122"), 3));
        assert!(!qty_eq(q("2.5"), 1, q("2"), raw_places(q("2"))));
        assert!(qty_eq(q("10"), 0, q("10.004"), 3));
        assert_eq!(raw_places(q("100")), 0);
        assert_eq!(raw_places(q("0.5375")), 4);
    }

    #[test]
    fn account_numbers_compare_by_digits() {
        assert!(same_number("9000-1234", "90001234"));
        assert!(!same_number("90001234", "90001235"));
        assert!(same_number("abcd", "ABCD"));
        assert!(!same_number("", ""));
    }

    #[test]
    fn names_read_as_words() {
        assert_eq!(
            title_case("VANGUARD TOTAL STOCK MARKET ETF"),
            "Vanguard Total Stock Market ETF"
        );
    }
}
