//! Reading Vanguard's transaction download (MIG-205): two parts, each
//! found by its header, numbers read as decimal text. Fidelity's account
//! history (MIG-206) is read into the same rows, its Actions given
//! Vanguard's type names, so one plan serves both.

use std::collections::HashMap;

use crate::csv::{self, Table};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::money::{Money, Price, Quantity};

const HOLDINGS: [&str; 6] = [
    "Account Number",
    "Investment Name",
    "Symbol",
    "Shares",
    "Share Price",
    "Total Value",
];

const TRANSACTIONS: [&str; 14] = [
    "Account Number",
    "Trade Date",
    "Settlement Date",
    "Transaction Type",
    "Transaction Description",
    "Investment Name",
    "Symbol",
    "Shares",
    "Share Price",
    "Principal Amount",
    "Commissions and Fees",
    "Net Amount",
    "Accrued Interest",
    "Account Type",
];

const FIDELITY: [&str; 14] = [
    "Run Date",
    "Account",
    "Account Number",
    "Action",
    "Symbol",
    "Description",
    "Type",
    "Price ($)",
    "Quantity",
    "Commission ($)",
    "Fees ($)",
    "Accrued Interest ($)",
    "Amount ($)",
    "Settlement Date",
];

/// A line of the holdings part.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Holding {
    pub file: usize,
    pub line: usize,
    pub account: String,
    pub name: String,
    /// `None` for the cash line (symbol `null`).
    pub symbol: Option<String>,
    pub shares: Quantity,
    /// `None` when empty or zero.
    pub price: Option<Price>,
    /// The day the file's holdings are of; `None` when it gives none
    /// (the CSV).
    pub as_of: Option<Date>,
}

/// A line of the transactions part, as the file gives it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Row {
    /// Sequential over all files of the import, in file then line order.
    pub id: i64,
    pub file: usize,
    pub line: usize,
    pub account: String,
    pub trade: Date,
    pub settle: Date,
    pub kind: String,
    pub name: String,
    /// Upper case; `None` for `CASH` rows.
    pub symbol: Option<String>,
    /// Signed: negative for shares leaving.
    pub shares: Quantity,
    /// Decimal places the file wrote the shares with.
    pub shares_places: u32,
    pub price: Price,
    pub principal: Money,
    pub fees: Money,
    pub net: Money,
    /// A QFX row's FITID (MIG-208); `None` for CSV rows.
    pub fitid: Option<Fitid>,
}

/// A QFX row's id: broker and account (`BROKERID|ACCTID`), and the
/// FITID, with a suffix for the rows one transaction makes beyond its
/// first (`#cash`, `#tax`, `#div`).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Fitid {
    pub key: String,
    pub id: String,
}

/// A line that could not be read, or has something to say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BadLine {
    pub file: usize,
    pub line: usize,
    pub account: String,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Parsed {
    pub holdings: Vec<Holding>,
    pub rows: Vec<Row>,
    pub bad: Vec<BadLine>,
    /// What to know about an account's holdings: shown when that file's
    /// are the ones checked.
    pub holdings_notes: Vec<BadLine>,
}

fn key(s: &str) -> String {
    s.trim().to_lowercase()
}

/// Whether a line's fields, trailing empty ones left out, are `names`.
fn is_header(line: &str, names: &[&str]) -> bool {
    let mut fields: Vec<&str> = line.trim_end_matches(['\r', '\n']).split(',').collect();
    while fields.last().is_some_and(|f| f.trim().is_empty()) {
        fields.pop();
    }
    fields.len() == names.len()
        && fields
            .iter()
            .zip(names)
            .all(|(f, n)| key(f.trim_matches('"')) == key(n))
}

/// Read one file's text into `out`, numbering rows from `next_id`. A
/// file without the transactions header is refused whole; a line that
/// cannot be read is listed and left out.
pub(crate) fn parse(text: &str, file: usize, next_id: &mut i64, out: &mut Parsed) -> Result<()> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    if crate::import::ofx_invest::is_ofx(text) {
        return super::qfx::read(text, file, next_id, out);
    }
    if let Some((start, line)) = fidelity_header(text) {
        // The rows end at the first blank line; Fidelity's notice and
        // download time follow it.
        let rest = &text[start..];
        let mut end = rest.len();
        let mut at = 0;
        for (n, l) in rest.split_inclusive('\n').enumerate() {
            if n > 0 && l.trim().is_empty() {
                end = at;
                break;
            }
            at += l.len();
        }
        let table = csv::parse(&rest[..end])?;
        let shift = line - table.header_line;
        return read_fidelity(&table, file, shift, next_id, out);
    }
    // (byte offset, 1-based line, is the transactions header)
    let mut headers: Vec<(usize, usize, bool)> = Vec::new();
    let mut offset = 0;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if is_header(line, &TRANSACTIONS) {
            headers.push((offset, n + 1, true));
        } else if is_header(line, &HOLDINGS) {
            headers.push((offset, n + 1, false));
        }
        offset += line.len();
    }
    if !headers.iter().any(|h| h.2) {
        return Err(Error::Invalid(
            "this is not a Vanguard or Fidelity transaction download: it has \
             no \"Account Number,Trade Date,…\" or \"Run Date,Account,…\" header, \
             and is not a QFX or OFX file"
                .into(),
        ));
    }
    for (i, &(start, line, transactions)) in headers.iter().enumerate() {
        let end = headers.get(i + 1).map_or(text.len(), |h| h.0);
        let table = csv::parse(&text[start..end])?;
        // The table's lines count from its own first line.
        let shift = line - table.header_line;
        if transactions {
            read_transactions(&table, file, shift, next_id, out)?;
        } else {
            read_holdings(&table, file, shift, out)?;
        }
    }
    Ok(())
}

/// Fidelity's header: its byte offset and 1-based line.
fn fidelity_header(text: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        if is_header(line, &FIDELITY) {
            return Some((offset, n + 1));
        }
        offset += line.len();
    }
    None
}

/// Vanguard's type name for a Fidelity Action: its words before the
/// fund's name (the Description). `None` when not understood.
fn fidelity_kind(action: &str, description: &str) -> (String, Option<&'static str>) {
    let action = action.trim();
    let description = description.trim();
    let what = match action.find(description).filter(|_| !description.is_empty()) {
        Some(i) => action[..i].trim(),
        None => action,
    };
    let exchange = what.split_whitespace().any(|w| w == "EXCHANGE");
    let kind = if what.starts_with("DIVIDEND RECEIVED") {
        Some("Dividend")
    } else if what.starts_with("REINVESTMENT") {
        Some("Reinvestment")
    } else if what.starts_with("YOU SOLD") {
        Some(if exchange { "Sell (exchange)" } else { "Sell" })
    } else if what.starts_with("YOU BOUGHT") {
        Some(if exchange { "Buy (exchange)" } else { "Buy" })
    } else if what.starts_with("PURCHASE INTO CORE ACCOUNT") {
        Some("Sweep in")
    } else if what.starts_with("REDEMPTION FROM CORE ACCOUNT") {
        Some("Sweep out")
    } else if what.contains("TAX W/H") {
        Some("Tax withheld")
    } else if what.starts_with("NORMAL DISTR") || what.starts_with("RETURN EXCESS CONTR") {
        Some("Withdrawal")
    } else if what.starts_with("TRANSFER OF ASSETS") {
        Some("Funds received")
    } else if what.starts_with("ROLLOVER SHARES") {
        Some("Shares received")
    } else {
        None
    };
    (what.to_string(), kind)
}

/// The date in an Action's "as of YYYY-MM-DD", when it has one.
fn as_of(what: &str) -> Option<Date> {
    let i = what.find("as of ")?;
    csv::date(what.get(i + 6..i + 16)?).ok()
}

/// Fidelity's rows (MIG-206). The fund comes from Symbol, never from
/// Action; Amount is net, commission and fees within it, so it is also
/// the principal the price check reads. A row dated "as of" an earlier
/// day takes that day. A transfer of assets with a fund and shares is
/// shares received. A core purchase of a dividend's
/// amount on its day, with no Reinvestment of it, is that dividend
/// reinvested; any other core purchase is a sweep.
fn read_fidelity(
    t: &Table,
    file: usize,
    shift: usize,
    next_id: &mut i64,
    out: &mut Parsed,
) -> Result<()> {
    let col = |n: &str| t.require(&[n]);
    let (run, account, action, sym, description) = (
        col("Run Date")?,
        col("Account Number")?,
        col("Action")?,
        col("Symbol")?,
        col("Description")?,
    );
    let (price, qty, commission, fees, amount, settle) = (
        col("Price ($)")?,
        col("Quantity")?,
        col("Commission ($)")?,
        col("Fees ($)")?,
        col("Amount ($)")?,
        col("Settlement Date")?,
    );
    let first = out.rows.len();
    for r in &t.rows {
        let line = r.line + shift;
        let number = r.get(account).to_string();
        if number.is_empty() {
            continue;
        }
        let read = || -> Result<Row> {
            let (what, mut kind) = fidelity_kind(r.get(action), r.get(description));
            let run_date = csv::date(r.get(run))?;
            let trade = as_of(&what).filter(|&d| d <= run_date).unwrap_or(run_date);
            let settle_text = r.get(settle);
            let settle = if settle_text.is_empty() {
                trade
            } else {
                csv::date(settle_text)?
            };
            let shares: Quantity = num(r.get(qty), csv::quantity)?;
            if kind == Some("Funds received") && symbol(r.get(sym)).is_some() && !shares.is_zero() {
                kind = Some("Shares received");
            }
            let net: Money = num(r.get(amount), csv::money)?;
            let costs =
                num(r.get(commission), csv::money)?.cents() + num(r.get(fees), csv::money)?.cents();
            Ok(Row {
                id: 0,
                file,
                line,
                account: number.clone(),
                trade,
                settle,
                kind: kind.map_or_else(|| format!("Fidelity: {what}"), str::to_string),
                name: r.get(description).to_string(),
                symbol: symbol(r.get(sym)),
                shares,
                shares_places: places(r.get(qty)),
                price: num(r.get(price), csv::price)?,
                principal: net,
                fees: Money::from_cents(costs),
                net,
                fitid: None,
            })
        };
        match read() {
            Ok(mut row) => {
                row.id = *next_id;
                *next_id += 1;
                out.rows.push(row);
            }
            Err(e) => out.bad.push(BadLine {
                file,
                line,
                account: number,
                message: e.to_string(),
            }),
        }
    }
    // Dividends not reinvested by a Reinvestment, by account, day, fund
    // and amount.
    type Key = (String, Date, Option<String>, i64);
    let key = |r: &Row| -> Key {
        (
            r.account.clone(),
            r.trade,
            r.symbol.clone(),
            r.net.cents().abs(),
        )
    };
    let mut open: HashMap<Key, i64> = HashMap::new();
    for r in &out.rows[first..] {
        match r.kind.as_str() {
            "Dividend" if r.net.cents() > 0 => *open.entry(key(r)).or_default() += 1,
            "Reinvestment" if r.net.cents() < 0 => *open.entry(key(r)).or_default() -= 1,
            _ => {}
        }
    }
    for r in &mut out.rows[first..] {
        if r.kind == "Sweep in"
            && r.net.cents() < 0
            && let Some(n) = open.get_mut(&key(r))
            && *n > 0
        {
            *n -= 1;
            r.kind = "Reinvestment".into();
        }
    }
    Ok(())
}

/// A number field; empty is zero.
fn num<T: Default>(s: &str, read: fn(&str) -> Result<T>) -> Result<T> {
    if s.trim().is_empty() {
        Ok(T::default())
    } else {
        read(s)
    }
}

fn symbol(s: &str) -> Option<String> {
    let s = s.trim();
    (!s.is_empty() && !s.eq_ignore_ascii_case("null")).then(|| s.to_uppercase())
}

fn places(s: &str) -> u32 {
    s.trim().split_once('.').map_or(0, |(_, f)| {
        u32::try_from(f.trim().len()).unwrap_or(6).min(6)
    })
}

fn read_holdings(t: &Table, file: usize, shift: usize, out: &mut Parsed) -> Result<()> {
    let account = t.require(&["Account Number"])?;
    let name = t.require(&["Investment Name"])?;
    let sym = t.require(&["Symbol"])?;
    let shares = t.require(&["Shares"])?;
    let price = t.require(&["Share Price"])?;
    for r in &t.rows {
        let line = r.line + shift;
        let number = r.get(account).to_string();
        if number.is_empty() {
            continue;
        }
        let read = || -> Result<(Quantity, Price)> {
            Ok((
                num(r.get(shares), csv::quantity)?,
                num(r.get(price), csv::price)?,
            ))
        };
        match read() {
            Ok((q, p)) => out.holdings.push(Holding {
                file,
                line,
                account: number,
                name: r.get(name).to_string(),
                symbol: symbol(r.get(sym)),
                shares: q,
                price: (p.raw() > 0).then_some(p),
                as_of: None,
            }),
            Err(e) => out.bad.push(BadLine {
                file,
                line,
                account: number,
                message: format!("holdings: {e}"),
            }),
        }
    }
    Ok(())
}

fn read_transactions(
    t: &Table,
    file: usize,
    shift: usize,
    next_id: &mut i64,
    out: &mut Parsed,
) -> Result<()> {
    let col = |n: &str| t.require(&[n]);
    let (account, trade, settle, kind) = (
        col("Account Number")?,
        col("Trade Date")?,
        col("Settlement Date")?,
        col("Transaction Type")?,
    );
    let (name, sym, shares, price) = (
        col("Investment Name")?,
        col("Symbol")?,
        col("Shares")?,
        col("Share Price")?,
    );
    let (principal, fees, net) = (
        col("Principal Amount")?,
        col("Commissions and Fees")?,
        col("Net Amount")?,
    );
    for r in &t.rows {
        let line = r.line + shift;
        let number = r.get(account).to_string();
        if number.is_empty() {
            continue;
        }
        let read = || -> Result<Row> {
            let trade = csv::date(r.get(trade))?;
            let settle_text = r.get(settle);
            let settle = if settle_text.is_empty() {
                trade
            } else {
                csv::date(settle_text)?
            };
            Ok(Row {
                id: 0,
                file,
                line,
                account: number.clone(),
                trade,
                settle,
                kind: r.get(kind).to_string(),
                name: r.get(name).to_string(),
                symbol: symbol(r.get(sym)),
                shares: num(r.get(shares), csv::quantity)?,
                shares_places: places(r.get(shares)),
                price: num(r.get(price), csv::price)?,
                principal: num(r.get(principal), csv::money)?,
                fees: num(r.get(fees), csv::money)?,
                net: num(r.get(net), csv::money)?,
                fitid: None,
            })
        };
        match read() {
            Ok(mut row) => {
                row.id = *next_id;
                *next_id += 1;
                out.rows.push(row);
            }
            Err(e) => out.bad.push(BadLine {
                file,
                line,
                account: number,
                message: e.to_string(),
            }),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "\u{feff}Account Number,Investment Name,Symbol,Shares,Share Price,Total Value,,,,\n\
        90001234,VANGUARD FEDERAL MONEY MARKET INVESTOR CL,VMFXX,1.5,1,1.5,,,,\n\
        90001234,VANGUARD CASH DEPOSIT,null,0.02,1,0.02,,,,\n\
        ,,,,,,,,,\n\
        ,,,,,,,,,\n\
        Account Number,Trade Date,Settlement Date,Transaction Type,Transaction Description,Investment Name,Symbol,Shares,Share Price,Principal Amount,Commissions and Fees,Net Amount,Accrued Interest,Account Type\r\n\
        90001234,2026-02-24,2026-02-25,Buy,Buy,SOME FUND,abc,45.427,165.1,-7500,0,-7500,0,CASH\r\n\
        90001234,2026-02-25,2026-02-25,Contribution,Contribution,CASH,,0,0,7500,0,7500,0,CASH\r\n\
        90001234,02/30/2026,2026-02-25,Buy,Buy,SOME FUND,ABC,1,1,-1,0,-1,0,CASH\r\n";

    #[test]
    fn reads_both_parts_by_their_headers() {
        let mut out = Parsed::default();
        let mut id = 1;
        parse(FILE, 0, &mut id, &mut out).unwrap();
        assert_eq!(out.holdings.len(), 2);
        assert_eq!(out.holdings[1].symbol, None);
        assert_eq!(out.holdings[1].line, 3);
        assert_eq!(out.rows.len(), 2);
        let buy = &out.rows[0];
        assert_eq!((buy.id, buy.line), (1, 7));
        assert_eq!(buy.symbol.as_deref(), Some("ABC"));
        assert_eq!(buy.shares, "45.427".parse().unwrap());
        assert_eq!(buy.shares_places, 3);
        assert_eq!(buy.net, "-7500".parse().unwrap());
        assert_eq!(out.rows[1].symbol, None);
        assert_eq!(out.bad.len(), 1);
        assert_eq!(out.bad[0].line, 9);
        assert_eq!(id, 3);
    }

    #[test]
    fn refuses_a_file_without_the_transactions_header() {
        let mut out = Parsed::default();
        let mut id = 1;
        let e = parse("Date,Amount\n2026-01-01,5\n", 0, &mut id, &mut out).unwrap_err();
        assert!(e.to_string().contains("not a Vanguard"), "{e}");
    }
}
