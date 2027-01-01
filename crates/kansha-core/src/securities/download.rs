//! Price download (PRC-040, D-40): each security's latest price, or its
//! close on a past day (the last trading day on or before it), dated the
//! market day it belongs to.
//!
//! Only the application shell touches the network (SECU-070), and only
//! when the book's `price_download` setting is on. This module says what
//! to fetch ([`targets`], [`Provider::url`]), reads the reply
//! ([`Provider::parse`]), and stores the prices ([`store`]). Providers
//! sit behind [`Provider`] because free quote sources change or
//! disappear; a keyed provider can be added beside Yahoo later.
//!
//! Numbers from the reply are read as the text they are written in, never
//! through binary floating point (NFR-030), and rounded half-even to 4
//! decimals (a provider's closes carry float noise: 312.4700012207031).

use std::borrow::Cow;
use std::str::FromStr;

use rusqlite::Connection;
use rust_decimal::{Decimal, RoundingStrategy};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;

use super::{PricePoint, PriceSource, SecurityId, SecurityType};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::invest::Splits;
use crate::money::Price;
use crate::persistence::{Tx, securities as repo};
use crate::text_enum::text_enum;

text_enum! {
    /// Where prices come from.
    pub enum Provider {
        /// Yahoo Finance's chart service: no key, covers stocks, ETFs,
        /// and mutual funds. Unofficial, so it may change without notice.
        Yahoo = "yahoo",
    }
}

/// One price from a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quote {
    pub price: Price,
    /// The market day the price belongs to (exchange time zone).
    pub date: Date,
}

/// A security to fetch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Target {
    pub security: SecurityId,
    pub ticker: String,
}

/// Why a security got no price; the text is for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Miss {
    /// The provider answered that it has none.
    NoPrice(String),
    /// Anything else: no connection, another currency, a reply not
    /// understood.
    Failed(String),
}

impl Miss {
    pub fn reason(&self) -> &str {
        match self {
            Miss::NoPrice(r) | Miss::Failed(r) => r,
        }
    }
}

impl From<String> for Miss {
    fn from(reason: String) -> Self {
        Miss::Failed(reason)
    }
}

/// What came back for one security: a quote, or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fetched {
    pub target: Target,
    pub result: std::result::Result<Quote, Miss>,
}

/// A ticker that got no price, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DownloadFailure {
    pub ticker: String,
    pub reason: String,
}

/// The outcome of a download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DownloadSummary {
    /// Prices stored (a price already stored for that day is replaced).
    pub stored: i64,
    pub failed: Vec<DownloadFailure>,
}

/// Every security that is not hidden and has a ticker; refused while the
/// book's price download setting is off (SECU-070).
pub fn targets(conn: &Connection) -> Result<Vec<Target>> {
    if !crate::settings::load(conn)?.price_download {
        return Err(Error::Invalid(
            "price download is off; turn it on in Settings".into(),
        ));
    }
    Ok(repo::list(conn)?
        .into_iter()
        .filter(|s| !s.fields.hidden)
        .filter_map(|s| {
            let ticker = s.fields.ticker.clone()?.trim().to_string();
            (!ticker.is_empty()).then_some(Target {
                security: s.id,
                ticker,
            })
        })
        .collect())
}

/// Characters a ticker keeps in a URL path; others are %-encoded (`^`
/// in index symbols).
fn encode(ticker: &str) -> String {
    ticker
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'=' => {
                char::from(b).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
struct YahooReply<'a> {
    #[serde(borrow)]
    chart: YahooChart<'a>,
}

#[derive(Deserialize)]
struct YahooChart<'a> {
    #[serde(borrow)]
    result: Option<Vec<YahooResult<'a>>>,
    error: Option<YahooError>,
}

#[derive(Deserialize)]
struct YahooResult<'a> {
    #[serde(borrow)]
    meta: YahooMeta<'a>,
    /// Daily bars (a past day's request): start times and closes.
    timestamp: Option<Vec<Option<i64>>>,
    #[serde(borrow)]
    indicators: Option<YahooIndicators<'a>>,
}

#[derive(Deserialize)]
struct YahooIndicators<'a> {
    #[serde(borrow)]
    quote: Vec<YahooQuote<'a>>,
}

#[derive(Deserialize)]
struct YahooQuote<'a> {
    #[serde(borrow)]
    close: Option<Vec<Option<&'a RawValue>>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct YahooMeta<'a> {
    #[serde(borrow)]
    regular_market_price: Option<&'a RawValue>,
    regular_market_time: Option<i64>,
    gmtoffset: Option<i64>,
    /// "USD", "CAD", "GBp" (pence), …
    #[serde(borrow)]
    currency: Option<Cow<'a, str>>,
}

#[derive(Deserialize)]
struct YahooError {
    description: Option<String>,
}

/// A decimal number as written in JSON, rounded half-even to a price.
fn price_from_text(text: &str) -> std::result::Result<Price, String> {
    let d = Decimal::from_str(text)
        .or_else(|_| Decimal::from_scientific(text))
        .map_err(|_| format!("price {text} is not a number"))?;
    let d = d.round_dp_with_strategy(4, RoundingStrategy::MidpointNearestEven);
    if d <= Decimal::ZERO {
        return Err(format!("price {text} is not above zero"));
    }
    Price::from_str(&d.normalize().to_string()).map_err(|e| e.to_string())
}

/// The day Unix time counts from.
fn unix_epoch() -> std::result::Result<Date, String> {
    Date::from_ymd(1970, 1, 1).map_err(|e| e.to_string())
}

/// The calendar day of a Unix time at a UTC offset in seconds.
fn market_day(time: i64, offset: i64) -> std::result::Result<Date, String> {
    let days = time
        .checked_add(offset)
        .map(|t| t.div_euclid(86_400))
        .ok_or("market time out of range")?;
    unix_epoch()?
        .add_days(days)
        .ok_or_else(|| "market time out of range".to_string())
}

fn none_by(day: Date) -> Miss {
    Miss::NoPrice(format!("no price on or before {day}"))
}

/// The close of the last daily bar dated on or before `day`.
fn close_on_or_before(r: &YahooResult<'_>, day: Date) -> std::result::Result<Quote, Miss> {
    let offset = r.meta.gmtoffset.unwrap_or(0);
    let times = r.timestamp.as_deref().unwrap_or_default();
    let closes = r
        .indicators
        .as_ref()
        .and_then(|i| i.quote.first())
        .and_then(|q| q.close.as_deref())
        .unwrap_or_default();
    let mut best: Option<(Date, &RawValue)> = None;
    for (time, close) in times.iter().zip(closes) {
        let (Some(time), Some(close)) = (time, close) else {
            continue;
        };
        let date = market_day(*time, offset)?;
        if date <= day && best.is_none_or(|(b, _)| date >= b) {
            best = Some((date, close));
        }
    }
    let (date, close) = best.ok_or_else(|| none_by(day))?;
    Ok(Quote {
        price: price_from_text(close.get())?,
        date,
    })
}

impl Provider {
    /// Where to ask for `ticker`'s latest price (`on` is `None`), or its
    /// daily closes for the week up to `on`.
    pub fn url(self, ticker: &str, on: Option<Date>) -> String {
        match (self, on) {
            (Provider::Yahoo, None) => format!(
                "https://query1.finance.yahoo.com/v8/finance/chart/{}?range=1d&interval=1d",
                encode(ticker)
            ),
            (Provider::Yahoo, Some(day)) => {
                // Midnight UTC a week before to two days after: every
                // exchange's bar for `day` falls inside.
                let at = |days: i64| {
                    day.add_days(days)
                        .zip(unix_epoch().ok())
                        .map_or(0, |(d, epoch)| d.days_since(epoch) * 86_400)
                };
                format!(
                    "https://query1.finance.yahoo.com/v8/finance/chart/{}?period1={}&period2={}&interval=1d",
                    encode(ticker),
                    at(-7),
                    at(2)
                )
            }
        }
    }

    /// Read a reply: the latest price, or with `on` the close of the last
    /// trading day on or before it. `Err` holds text for the user.
    pub fn parse(self, body: &str, on: Option<Date>) -> std::result::Result<Quote, Miss> {
        match self {
            Provider::Yahoo => {
                let reply: YahooReply<'_> = serde_json::from_str(body)
                    .map_err(|_| "the reply was not understood".to_string())?;
                if let Some(e) = reply.chart.error {
                    let why = e.description.unwrap_or_else(|| "no data".into());
                    return Err(match on {
                        // "Data doesn't exist for startDate = 1791417600, …"
                        Some(day) if why.starts_with("Data doesn't exist") => none_by(day),
                        _ => Miss::NoPrice(why),
                    });
                }
                let result = reply
                    .chart
                    .result
                    .and_then(|r| r.into_iter().next())
                    .ok_or_else(|| Miss::NoPrice("no data".into()))?;
                // Kansha keeps US dollars only (§1): a price in pence or
                // another currency would be stored as dollars.
                if let Some(c) = &result.meta.currency
                    && !c.eq_ignore_ascii_case("USD")
                {
                    return Err(Miss::Failed(format!(
                        "the price is in {c}, not US dollars; check the ticker"
                    )));
                }
                if let Some(day) = on {
                    return close_on_or_before(&result, day);
                }
                let meta = result.meta;
                let price = meta
                    .regular_market_price
                    .ok_or_else(|| "no price in the reply".to_string())?;
                let time = meta
                    .regular_market_time
                    .ok_or_else(|| "no date in the reply".to_string())?;
                Ok(Quote {
                    price: price_from_text(price.get())?,
                    date: market_day(time, meta.gmtoffset.unwrap_or(0))?,
                })
            }
        }
    }
}

/// Store every quote fetched, in one transaction, with source
/// `download`; list the tickers that got none. A money market fund the
/// provider has no price for is not listed: it is worth $1.00 without
/// one (PRC-050). Nothing is stored in its place. The provider divides
/// its past closes by every split since; one from before a split entered
/// in the book, up to `today`, is multiplied back to what the shares
/// traded at that day.
pub fn store(tx: &Tx<'_>, fetched: &[Fetched], today: Date) -> Result<DownloadSummary> {
    let mut stored = 0;
    let mut failed = Vec::new();
    for f in fetched {
        match &f.result {
            Ok(q) => {
                repo::set_price(
                    tx,
                    &PricePoint {
                        security: f.target.security,
                        date: q.date,
                        price: Splits::load(tx.conn(), f.target.security)?
                            .back(q.price, q.date, today)?,
                        source: PriceSource::Download,
                    },
                )?;
                stored += 1;
            }
            Err(Miss::NoPrice(_))
                if repo::get(tx.conn(), f.target.security)?
                    .fields
                    .security_type
                    == SecurityType::MoneyMarket => {}
            Err(miss) => failed.push(DownloadFailure {
                ticker: f.target.ticker.clone(),
                reason: miss.reason().to_string(),
            }),
        }
    }
    Ok(DownloadSummary { stored, failed })
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPLY: &str = r#"{"chart":{"result":[{"meta":{"currency":"USD","symbol":"VTSAX","instrumentType":"MUTUALFUND","regularMarketTime":1790726918,"gmtoffset":-14400,"regularMarketPrice":182.65,"chartPreviousClose":185.57}}],"error":null}}"#;

    /// Daily bars at 13:30 UTC on Thu 2026-09-24, Fri 09-25, Mon 09-28.
    const DAILY: &str = r#"{"chart":{"result":[{"meta":{"symbol":"VTI","gmtoffset":-14400,"regularMarketPrice":99.0,"regularMarketTime":1790626000},"timestamp":[1790256600,1790343000,1790602200],"indicators":{"quote":[{"close":[100.12345,101.5000061035156,99.0]}]}}],"error":null}}"#;

    fn day(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn a_past_day_takes_its_close_or_the_last_trading_day_before_it() {
        // Sunday: Friday's close, dated Friday; float noise rounded away.
        let q = Provider::Yahoo
            .parse(DAILY, Some(day("2026-09-27")))
            .unwrap();
        assert_eq!(
            (q.price.to_string(), q.date.to_string()),
            ("101.5".into(), "2026-09-25".into())
        );
        // A trading day: its own close, half-even to 4 decimals.
        let q = Provider::Yahoo
            .parse(DAILY, Some(day("2026-09-24")))
            .unwrap();
        assert_eq!(
            (q.price.to_string(), q.date.to_string()),
            ("100.1234".into(), "2026-09-24".into())
        );
        // Nothing on or before the day.
        let e = Provider::Yahoo
            .parse(DAILY, Some(day("2026-09-23")))
            .unwrap_err();
        assert_eq!(e, Miss::NoPrice("no price on or before 2026-09-23".into()));
    }

    #[test]
    fn a_day_before_the_providers_first_price_has_none() {
        // SPAXX before Nov 24, 2026 (#137), answered with status 400.
        let e = Provider::Yahoo
            .parse(
                r#"{"chart":{"result":null,"error":{"code":"Bad Request","description":"Data doesn't exist for startDate = 1791417600, endDate = 1792195200"}}}"#,
                Some(day("2026-10-15")),
            )
            .unwrap_err();
        assert_eq!(e, Miss::NoPrice("no price on or before 2026-10-15".into()));
    }

    #[test]
    fn a_day_without_a_close_is_passed_over() {
        let gap = DAILY.replace("101.5000061035156", "null");
        let q = Provider::Yahoo
            .parse(&gap, Some(day("2026-09-25")))
            .unwrap();
        assert_eq!(q.date.to_string(), "2026-09-24");
    }

    #[test]
    fn a_past_day_asks_for_the_week_before_it() {
        let url = Provider::Yahoo.url("VTI", Some(day("2026-09-27")));
        // 2026-09-20 00:00 UTC to 2026-09-29 00:00 UTC.
        assert!(url.contains("period1=1789862400"), "{url}");
        assert!(url.contains("period2=1790640000"), "{url}");
        assert!(url.contains("interval=1d"), "{url}");
        assert!(Provider::Yahoo.url("VTI", None).contains("range=1d"));
    }

    #[test]
    fn reads_the_price_as_written_and_the_market_day() {
        let q = Provider::Yahoo.parse(REPLY, None).unwrap();
        assert_eq!(q.price.to_string(), "182.65");
        assert_eq!(q.date.to_string(), "2026-09-29");
    }

    #[test]
    fn a_price_in_another_currency_is_refused() {
        // Kansha keeps US dollars only: pence stored as dollars would be
        // 100× too high (issue #39).
        let pence = REPLY.replace(r#""currency":"USD""#, r#""currency":"GBp""#);
        assert_eq!(
            Provider::Yahoo.parse(&pence, None).unwrap_err(),
            Miss::Failed("the price is in GBp, not US dollars; check the ticker".into())
        );
        let cad = DAILY.replace(r#""symbol":"VTI""#, r#""currency":"CAD","symbol":"VTI""#);
        let e = Provider::Yahoo
            .parse(&cad, Some(day("2026-09-25")))
            .unwrap_err();
        assert!(e.reason().contains("CAD"), "{e:?}");
        // USD in any case, or no currency at all, as before.
        let lower = REPLY.replace(r#""currency":"USD""#, r#""currency":"usd""#);
        assert!(Provider::Yahoo.parse(&lower, None).is_ok());
        assert!(Provider::Yahoo.parse(REPLY, None).is_ok());
        let usd = DAILY.replace(r#""symbol":"VTI""#, r#""currency":"USD","symbol":"VTI""#);
        assert!(Provider::Yahoo.parse(&usd, Some(day("2026-09-25"))).is_ok());
        assert!(
            Provider::Yahoo
                .parse(DAILY, Some(day("2026-09-25")))
                .is_ok()
        );
    }

    #[test]
    fn reports_a_missing_symbol_and_junk() {
        let e = Provider::Yahoo
            .parse(r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data found, symbol may be delisted"}}}"#, None)
            .unwrap_err();
        assert!(
            matches!(&e, Miss::NoPrice(r) if r.contains("delisted")),
            "{e:?}"
        );
        assert!(matches!(
            Provider::Yahoo.parse("<html>", None),
            Err(Miss::Failed(_))
        ));
        assert!(
            Provider::Yahoo
                .parse(r#"{"chart":{"result":[{"meta":{}}],"error":null}}"#, None)
                .is_err()
        );
    }

    #[test]
    fn rounds_half_even_to_four_decimals_without_floats() {
        assert_eq!(price_from_text("12.34565").unwrap().to_string(), "12.3456");
        assert_eq!(price_from_text("12.34575").unwrap().to_string(), "12.3458");
        assert_eq!(
            price_from_text("312.4700012207031").unwrap().to_string(),
            "312.47"
        );
        assert_eq!(price_from_text("0.1").unwrap().to_string(), "0.1");
        assert_eq!(price_from_text("1.5e2").unwrap().to_string(), "150");
        assert!(price_from_text("0").is_err());
        assert!(price_from_text("-3").is_err());
    }

    #[test]
    fn market_day_uses_the_exchange_offset() {
        // 2026-09-29 02:00 UTC is still 2026-09-28 in New York.
        let t = 1_790_647_200;
        assert_eq!(market_day(t, 0).unwrap().to_string(), "2026-09-29");
        assert_eq!(market_day(t, -14_400).unwrap().to_string(), "2026-09-28");
    }

    #[test]
    fn index_symbols_are_encoded() {
        assert!(Provider::Yahoo.url("^IXIC", None).contains("/%5EIXIC?"));
        assert!(Provider::Yahoo.url("BRK-B", None).contains("/BRK-B?"));
    }
}
