//! File > Export > All Transactions (RPT-055, #130): the whole book's
//! transactions as one CSV, to take the data elsewhere.
//!
//! One row per split line, seen from an account: the account whose
//! register the transaction was entered in gets a row for each line, and
//! every other account it touches gets one row naming the first. So each
//! account's rows add up to its balance, and both sides of a transfer
//! are there under one transaction number.
//!
//! An investment account's rows add up to its cash: a purchase takes
//! cash out, a sale brings its proceeds in, and a reinvestment is income
//! in and the same amount out. The shares are in their own columns,
//! negative when they leave the account.
//! Quoting and the formula guard are the reports' (RPT-050).

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::accounts::AccountId;
use crate::date::Date;
use crate::error::{Error, Result};
use crate::invest::InvAction;
use crate::ledger::Cleared;
use crate::money::{Money, Price};
use crate::persistence::ledger::{ExportPosting, ExportTrade, export_postings};
use crate::persistence::{accounts, securities};
use crate::reports::csv::line;
use crate::reports::{DatePreset, DateRange, resolve};
use crate::securities::{Security, SecurityId};

/// The file's text and how many rows follow its heading line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransactionsCsv {
    pub text: String,
    pub rows: usize,
}

const HEADER: [&str; 16] = [
    "Transaction",
    "Date",
    "Account",
    "Check number",
    "Payee",
    "Category or transfer account",
    "Tags",
    "Memo",
    "Amount",
    "Cleared",
    "Action",
    "Security",
    "Ticker",
    "Shares",
    "Price",
    "Commission",
];

struct Names {
    /// Name, and whether it is an investment account.
    accounts: BTreeMap<AccountId, (String, bool)>,
    securities: BTreeMap<SecurityId, Security>,
}

impl Names {
    fn account(&self, id: AccountId) -> &str {
        self.accounts.get(&id).map_or("", |a| a.0.as_str())
    }

    fn invests(&self, id: AccountId) -> bool {
        self.accounts.get(&id).is_some_and(|a| a.1)
    }

    /// The category's path, or a transfer's account in brackets, as the
    /// registers show it.
    fn target(&self, p: &ExportPosting) -> String {
        match p.account {
            Some(a) => format!("[{}]", self.account(a)),
            None => p.category.clone(),
        }
    }
}

/// One row before it is written.
struct Line<'a> {
    account: AccountId,
    /// The category, or `[Account]`; empty for a trade.
    target: String,
    amount: Money,
    /// The split line's own memo.
    memo: &'a str,
    tags: Vec<&'a str>,
    cleared: Cleared,
    action: String,
    /// Shares, price, and the rest go on one row only, so a column of
    /// shares adds up.
    trade: Option<&'a ExportTrade>,
}

fn add(a: Money, b: Money) -> Result<Money> {
    a.checked_add(b).ok_or(Error::Overflow("export"))
}

fn negate(a: Money) -> Result<Money> {
    Money::ZERO.checked_sub(a).ok_or(Error::Overflow("export"))
}

fn tags<'a>(of: &[&'a ExportPosting]) -> Vec<&'a str> {
    let mut all: Vec<&str> = of
        .iter()
        .flat_map(|p| p.tags.iter().map(String::as_str))
        .collect();
    all.sort_unstable();
    all.dedup();
    all
}

/// A row of `account`'s for `line`, the other side of its money.
fn counter<'a>(
    names: &Names,
    account: AccountId,
    own: Option<&'a ExportPosting>,
    line: &'a ExportPosting,
) -> Result<Line<'a>> {
    let mut from = vec![line];
    from.extend(own);
    Ok(Line {
        account,
        target: names.target(line),
        amount: negate(line.amount)?,
        memo: &line.memo,
        tags: tags(&from),
        cleared: own.map_or(Cleared::Unmarked, |p| p.cleared),
        action: String::new(),
        trade: None,
    })
}

/// The row an account other than the first gets: its own amount, and the
/// first account.
fn far_side<'a>(
    names: &Names,
    main: AccountId,
    own: Option<&'a ExportPosting>,
    account: AccountId,
    line: &'a ExportPosting,
) -> Line<'a> {
    let mut from = vec![line];
    from.extend(own);
    Line {
        account,
        target: format!("[{}]", names.account(main)),
        amount: line.amount,
        memo: &line.memo,
        tags: tags(&from),
        cleared: line.cleared,
        action: String::new(),
        trade: None,
    }
}

fn plain<'a>(names: &Names, postings: &[&'a ExportPosting]) -> Result<Vec<Line<'a>>> {
    let Some((at, main, account)) = postings
        .iter()
        .enumerate()
        .find_map(|(i, p)| p.account.map(|a| (i, *p, a)))
    else {
        return Ok(Vec::new());
    };
    let others: Vec<&ExportPosting> = postings
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != at)
        .map(|(_, p)| *p)
        .collect();
    if others.is_empty() {
        return Ok(vec![Line {
            account,
            target: String::new(),
            amount: main.amount,
            memo: &main.memo,
            tags: tags(&[main]),
            cleared: main.cleared,
            action: String::new(),
            trade: None,
        }]);
    }
    let mut out = Vec::with_capacity(others.len() + 1);
    for o in &others {
        out.push(counter(names, account, Some(main), o)?);
    }
    for o in &others {
        if let Some(a) = o.account {
            out.push(far_side(names, account, Some(main), a, o));
        }
    }
    Ok(out)
}

fn action_name(t: &ExportTrade) -> String {
    match t.split {
        Some(s) => format!("{} {}:{}", t.action.label(), s.new, s.old),
        None if t.action == InvAction::TransferShares => "Transfer out".into(),
        None => t.action.label().into(),
    }
}

/// What the other account's row calls the same transaction, as its
/// register does (INV-030).
fn incoming_name(action: InvAction) -> &'static str {
    match action {
        InvAction::RothConversion => "Conversion in",
        InvAction::CashOut => InvAction::CashIn.label(),
        InvAction::CashIn => InvAction::CashOut.label(),
        _ => "Transfer in",
    }
}

fn invested<'a>(
    names: &Names,
    trade: &'a ExportTrade,
    postings: &[&'a ExportPosting],
) -> Result<Vec<Line<'a>>> {
    let main = trade.account;
    // Holdings are carried at cost, which is not money moving; only the
    // cash postings make rows.
    let cash: Vec<&ExportPosting> = postings.iter().copied().filter(|p| !p.holding).collect();
    let own = cash.iter().copied().find(|p| p.account == Some(main));
    let mut left = Money::ZERO;
    let mut out = Vec::new();
    let mut far = Vec::new();
    for p in &cash {
        if p.account == Some(main) {
            left = add(left, p.amount)?;
            continue;
        }
        // A sale's row is its proceeds; the gain is part of them.
        if p.account.is_none() && trade.action == InvAction::Sell {
            continue;
        }
        let row = counter(names, main, own, p)?;
        left = add(left, p.amount)?;
        out.push(row);
        if let Some(a) = p.account {
            far.push(far_side(names, main, own, a, p));
        }
    }
    // What the lines above leave is the trade itself.
    if !left.is_zero() || out.is_empty() || trade.quantity.is_some() {
        out.push(Line {
            account: main,
            target: trade.to_account.map_or(String::new(), |a| {
                if out.is_empty() {
                    format!("[{}]", names.account(a))
                } else {
                    String::new()
                }
            }),
            amount: left,
            memo: "",
            tags: own.map_or(Vec::new(), |p| tags(&[p])),
            cleared: own.map_or(Cleared::Unmarked, |p| p.cleared),
            action: String::new(),
            trade: Some(trade),
        });
    } else if let Some(first) = out.first_mut() {
        first.trade = Some(trade);
    }
    for row in &mut out {
        row.action = action_name(trade);
    }
    // The money's other end: another investment account names its own
    // side; a bank account has no actions.
    for row in &mut far {
        if names.invests(row.account) {
            row.action = incoming_name(trade.action).into();
        }
    }
    // Shares arriving from the first account, with no cash of their own.
    if let Some(to) = trade.to_account
        && !far.iter().any(|r| r.account == to)
    {
        far.push(Line {
            account: to,
            target: format!("[{}]", names.account(main)),
            amount: Money::ZERO,
            memo: "",
            tags: Vec::new(),
            cleared: Cleared::Unmarked,
            action: incoming_name(trade.action).into(),
            trade: Some(trade),
        });
    }
    out.extend(far);
    Ok(out)
}

fn write(out: &mut String, names: &Names, head: &ExportPosting, row: &Line<'_>) {
    // A split line's own memo, after the transaction's.
    let memo = match (head.txn_memo.as_str(), row.memo) {
        (t, "") => t.to_string(),
        ("", l) => l.to_string(),
        (t, l) if t == l => t.to_string(),
        (t, l) => format!("{t} / {l}"),
    };
    let sec = row
        .trade
        .and_then(|t| t.security)
        .and_then(|s| names.securities.get(&s));
    let shown = |on: Option<String>| on.unwrap_or_default();
    // Negative when they leave this account, so a column of them adds up.
    let shares = row.trade.and_then(|t| {
        let leaving = t.action.disposes() && t.account == row.account;
        t.quantity.map(|q| if leaving { -q } else { q })
    });
    let cells = [
        head.date.to_string(),
        names.account(row.account).to_string(),
        head.check_num.clone(),
        head.payee.clone(),
        row.target.clone(),
        row.tags.join(", "),
        memo,
        row.amount.to_string(),
        match row.cleared {
            _ if head.void => "Void".into(),
            Cleared::Reconciled => "R".into(),
            Cleared::Cleared => "c".into(),
            Cleared::Unmarked => String::new(),
        },
        row.action.clone(),
        shown(sec.map(|s| s.fields.name.clone())),
        shown(sec.and_then(|s| s.fields.ticker.clone())),
        shown(shares.map(|q| q.to_string())),
        shown(row.trade.and_then(|t| t.price).map(|p| p.to_string())),
        shown(
            row.trade
                .map(|t| t.commission)
                .filter(|c| !c.is_zero())
                .map(|c| c.to_string()),
        ),
    ];
    line(out, &head.txn.0.to_string(), &cells);
}

/// The trade with the price its value gives, for a conversion in kind
/// entered by its value: the value is on no row, being the Roth IRA's cost.
fn priced(trade: &ExportTrade, postings: &[&ExportPosting]) -> Result<ExportTrade> {
    let mut t = trade.clone();
    if t.action == InvAction::RothConversion
        && t.price.is_none()
        && let Some(q) = t.quantity
        && let Some(value) = postings
            .iter()
            .find(|p| p.holding && p.account.is_some() && p.account == t.to_account)
    {
        t.price = Price::per_share(value.amount, q)?;
    }
    Ok(t)
}

/// Every transaction in the book dated in `range` (both ends included;
/// "All dates" has those dated ahead too), oldest first: closed accounts
/// and void transactions too. The first
/// line names the columns.
pub fn transactions_csv(
    conn: &Connection,
    range: &DateRange,
    today: Date,
) -> Result<TransactionsCsv> {
    let dates = resolve(conn, range, today)?;
    // For the reports "All dates" is the first normal transaction through
    // today; here it is everything, older void ones and later ones too.
    let (from, to) = if range.preset == DatePreset::AllDates {
        (None, None)
    } else {
        (dates.from, Some(dates.to))
    };
    let names = Names {
        accounts: accounts::list(conn)?
            .into_iter()
            .map(|a| (a.id, (a.fields.name, a.fields.investment.is_some())))
            .collect(),
        securities: securities::list(conn)?
            .into_iter()
            .map(|s| (s.id, s))
            .collect(),
    };
    let postings = export_postings(conn, from, to)?;
    let mut text = String::with_capacity(postings.len() * 96);
    let header: Vec<String> = HEADER[1..].iter().map(|h| (*h).to_string()).collect();
    line(&mut text, HEADER[0], &header);
    let mut rows = 0;
    for txn in postings.chunk_by(|a, b| a.txn == b.txn) {
        let Some(head) = txn.first() else { continue };
        let real: Vec<&ExportPosting> = txn
            .iter()
            .filter(|p| p.account.is_some() || !p.category.is_empty())
            .collect();
        let trade = match &head.investment {
            Some(t) => Some(priced(t, &real)?),
            None => None,
        };
        let lines = match &trade {
            Some(t) => invested(&names, t, &real)?,
            None => plain(&names, &real)?,
        };
        for l in &lines {
            write(&mut text, &names, head, l);
        }
        rows += lines.len();
    }
    Ok(TransactionsCsv { text, rows })
}
