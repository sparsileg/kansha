//! Prices across a stock split (PRC-050, LOT-120). A price is per share
//! as shares were on its own date, so one from before a split is divided
//! by the split's ratio to value the shares held after it. A provider's
//! past closes are the other way round: already divided by every split
//! since, and multiplied back before they are stored (PRC-040).
//!
//! The splits are those entered in the book. A split is the security's,
//! not the account's: entered in two accounts it is one split, even some
//! days apart ([`SAME_SPLIT_DAYS`]).

use rusqlite::Connection;

use super::SplitRatio;
use crate::accounts::AccountId;
use crate::date::Date;
use crate::error::Result;
use crate::money::{Price, mul_div};
use crate::persistence::{invest as repo, securities};
use crate::securities::{PricePoint, SecurityId};

/// The same ratio in another account within this many days is the same
/// split.
const SAME_SPLIT_DAYS: i64 = 10;

/// A security's splits, oldest first.
#[derive(Debug, Clone, Default)]
pub(crate) struct Splits(Vec<(Date, SplitRatio)>);

impl Splits {
    pub(crate) fn load(conn: &Connection, security: SecurityId) -> Result<Splits> {
        Ok(Splits::merge(repo::splits(conn, security)?))
    }

    /// `rows` oldest first.
    fn merge(rows: Vec<(Date, AccountId, SplitRatio)>) -> Splits {
        let mut kept: Vec<(Date, SplitRatio, Vec<AccountId>)> = Vec::new();
        for (date, account, ratio) in rows {
            let same = kept.iter_mut().find(|(d, r, accounts)| {
                *r == ratio
                    && date.days_since(*d) <= SAME_SPLIT_DAYS
                    && !accounts.contains(&account)
            });
            match same {
                Some((_, _, accounts)) => accounts.push(account),
                None => kept.push((date, ratio, vec![account])),
            }
        }
        Splits(kept.into_iter().map(|(d, r, _)| (d, r)).collect())
    }

    fn between(&self, after: Date, to: Date) -> impl Iterator<Item = SplitRatio> + '_ {
        self.0
            .iter()
            .filter(move |(d, _)| *d > after && *d <= to)
            .map(|(_, r)| *r)
    }

    /// `price`, dated `from`, per share as shares are on `to`.
    pub(crate) fn forward(&self, price: Price, from: Date, to: Date) -> Result<Price> {
        self.between(from, to).try_fold(price, |p, r| {
            mul_div(p.raw(), r.old, r.new).map(Price::from_raw)
        })
    }

    /// `price`, per share as shares are on `to`, as it was on `from`.
    pub(crate) fn back(&self, price: Price, from: Date, to: Date) -> Result<Price> {
        self.between(from, to).try_fold(price, |p, r| {
            mul_div(p.raw(), r.new, r.old).map(Price::from_raw)
        })
    }
}

/// The most recent price on or before `as_of`, per share as shares are on
/// `as_of` (PRC-050). Its date stays the day the price is from.
pub(crate) fn price_on(
    conn: &Connection,
    security: SecurityId,
    as_of: Date,
) -> Result<Option<PricePoint>> {
    let Some(mut p) = securities::latest_price(conn, security, as_of)? else {
        return Ok(None);
    };
    if p.date < as_of {
        p.price = Splits::load(conn, security)?.forward(p.price, p.date, as_of)?;
    }
    Ok(Some(p))
}
