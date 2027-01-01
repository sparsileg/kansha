//! The holdings file for a linked spreadsheet (INV-085, #56):
//! `kansha-holdings.csv`, which a spreadsheet links to as a sheet, so
//! its shares and prices follow the book. One row per investment
//! account and security with open shares today (future-dated entries
//! left out), each with its latest price; then the account's cash, when
//! it keeps its own and holds any, as shares at a price of 1.
//!
//! The first line is the header and every other line a row: nothing
//! else, so a lookup can read whole columns. Shares and prices are
//! written as stored (trailing zeros trimmed), cash as a plain decimal,
//! dates ISO; text is quoted and guarded as the reports' (RPT-050).
//!
//! [`write_holdings`] rewrites the file only when its text changed,
//! through a temporary file and a rename, so a spreadsheet never reads
//! half a file.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use super::portfolio::portfolio;
use super::reads::labels;
use crate::date::Date;
use crate::error::{Error, Result};
use crate::money::Money;
use crate::persistence::accounts;
use crate::reports::csv::line;
use crate::security::write_atomic;

pub const HOLDINGS_FILE: &str = "kansha-holdings.csv";

const HOLDINGS_HEADER: [&str; 8] = [
    "Account",
    "Account number",
    "Ticker",
    "Security",
    "Asset class",
    "Shares",
    "Price",
    "Price date",
];

fn header(out: &mut String, names: &[&str]) {
    let rest: Vec<String> = names[1..].iter().map(|h| (*h).to_string()).collect();
    line(out, names[0], &rest);
}

fn opt<T: ToString>(v: Option<T>) -> String {
    v.map_or_else(String::new, |v| v.to_string())
}

/// The holdings file's text on `today`: accounts in the account list's
/// order, each one's securities by ticker (else name), then its cash. A
/// money market fund valued at $1.00 without a price shows 1, no date.
pub fn holdings_csv(conn: &Connection, today: Date) -> Result<String> {
    let secs = labels(conn)?;
    let mut out = String::new();
    header(&mut out, &HOLDINGS_HEADER);
    for acct in accounts::list(conn)? {
        if !acct.fields.account_type.is_investment() {
            continue;
        }
        let pf = portfolio(conn, &[acct.id], None, today, false)?;
        let Some(held) = pf.accounts.into_iter().next() else {
            continue;
        };
        let mut positions: Vec<_> = held
            .positions
            .into_iter()
            .filter(|p| p.shares.raw() != 0)
            .collect();
        positions.sort_by(|a, b| {
            let key = |p: &super::PortfolioPosition| {
                p.ticker
                    .clone()
                    .unwrap_or_else(|| p.name.clone())
                    .to_lowercase()
            };
            key(a).cmp(&key(b))
        });
        let name = &acct.fields.name;
        let number = &acct.fields.account_number;
        for p in positions {
            let class = secs
                .get(&p.security)
                .map_or("", |s| s.fields.asset_class.label());
            line(
                &mut out,
                name,
                &[
                    number.clone(),
                    p.ticker.clone().unwrap_or_default(),
                    p.name.clone(),
                    class.to_string(),
                    p.shares.to_string(),
                    opt(p.price),
                    opt(p.price_date),
                ],
            );
        }
        if let Some(cash) = held.cash.filter(|c| *c != Money::ZERO) {
            line(
                &mut out,
                name,
                &[
                    number.clone(),
                    String::new(),
                    "Cash".into(),
                    crate::securities::AssetClass::Cash.label().into(),
                    cash.to_string(),
                    "1".into(),
                    String::new(),
                ],
            );
        }
    }
    Ok(out)
}

/// Write the holdings file into `folder` when its text differs from
/// what is there; returns its path when it was rewritten. A folder that
/// does not exist is refused, not made: a spreadsheet links to a fixed
/// place.
pub fn write_holdings(conn: &Connection, folder: &Path, today: Date) -> Result<Option<PathBuf>> {
    write_holdings_text(&holdings_csv(conn, today)?, folder)
}

/// [`write_holdings`] for the text already read from the book, so that a
/// slow folder does not hold the book.
pub fn write_holdings_text(text: &str, folder: &Path) -> Result<Option<PathBuf>> {
    if !folder.is_dir() {
        return Err(Error::Io(format!(
            "the folder {} does not exist",
            folder.display()
        )));
    }
    let path = folder.join(HOLDINGS_FILE);
    if std::fs::read(&path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(None);
    }
    write_atomic(&path, text.as_bytes())?;
    Ok(Some(path))
}
