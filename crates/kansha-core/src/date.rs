//! Calendar dates and the injected clock (NFR-090, TEST-020).
//!
//! Financial dates are date-only: no time, no time zone. The engine never
//! reads system time; "today" always comes from a [`Clock`].

use std::fmt;
use std::str::FromStr;

use jiff::civil::DateTime;
use jiff::tz::Offset;
use jiff::{SignedDuration, Span, ZonedDateTime};

use crate::error::{Error, Result};

/// The calendar's years: those the text form can write.
const YEARS: std::ops::RangeInclusive<i16> = 0..=9999;

/// A calendar date. Text form is ISO `YYYY-MM-DD`, exactly 10 characters,
/// so the calendar ends on 9999-12-31.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(jiff::civil::Date);

impl Date {
    pub fn from_ymd(year: i32, month: u32, day: u32) -> Result<Date> {
        let date = || {
            jiff::civil::Date::new(
                i16::try_from(year).ok()?,
                i8::try_from(month).ok()?,
                i8::try_from(day).ok()?,
            )
            .ok()
        };
        date().and_then(Date::in_range).ok_or_else(|| Error::Parse {
            kind: "date",
            input: format!("{year:04}-{month:02}-{day:02}"),
            reason: "no such calendar date".into(),
        })
    }

    pub fn year(self) -> i32 {
        i32::from(self.0.year())
    }

    pub fn month(self) -> u32 {
        u32::from(self.0.month().unsigned_abs())
    }

    pub fn day(self) -> u32 {
        u32::from(self.0.day().unsigned_abs())
    }

    /// Monday 1 to Sunday 7.
    pub fn weekday(self) -> u32 {
        u32::from(self.0.weekday().to_monday_one_offset().unsigned_abs())
    }

    /// 1 January is 1.
    pub fn day_of_year(self) -> u32 {
        u32::from(self.0.day_of_year().unsigned_abs())
    }

    /// The last day of this date's month.
    pub fn last_of_month(self) -> Date {
        Date(self.0.last_of_month())
    }

    /// `days` later (negative: earlier); `None` outside the calendar.
    pub fn add_days(self, days: i64) -> Option<Date> {
        self.add(Span::new().try_days(days).ok()?)
    }

    /// The same day `months` later (negative: earlier), or that month's
    /// last day if it is shorter; `None` outside the calendar.
    pub fn add_months(self, months: i64) -> Option<Date> {
        self.add(Span::new().try_months(months).ok()?)
    }

    /// Days from `earlier` to `self` (negative when `self` is the
    /// earlier one).
    pub fn days_since(self, earlier: Date) -> i64 {
        self.0.duration_since(earlier.0).as_secs() / 86_400
    }

    fn add(self, span: Span) -> Option<Date> {
        self.0.checked_add(span).ok().and_then(Date::in_range)
    }

    fn in_range(date: jiff::civil::Date) -> Option<Date> {
        YEARS.contains(&date.year()).then_some(Date(date))
    }
}

/// The number that `b`'s digits write; `None` if any isn't a digit.
fn digits(b: &[u8]) -> Option<u32> {
    b.iter().try_fold(0u32, |n, c| {
        let d = c.is_ascii_digit().then(|| u32::from(c - b'0'))?;
        n.checked_mul(10)?.checked_add(d)
    })
}

/// Year, month and day from exactly `YYYY-MM-DD`.
fn ymd(b: &[u8]) -> Option<(i32, u32, u32)> {
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let year = i32::try_from(digits(&b[..4])?).ok()?;
    Some((year, digits(&b[5..7])?, digits(&b[8..])?))
}

impl FromStr for Date {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let err = |reason: &str| Error::Parse {
            kind: "date",
            input: s.to_string(),
            reason: reason.into(),
        };
        let (y, m, d) = ymd(s.as_bytes()).ok_or_else(|| err("expected YYYY-MM-DD"))?;
        Date::from_ymd(y, m, d).map_err(|_| err("no such calendar date"))
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02}",
            self.year(),
            self.month(),
            self.day()
        )
    }
}

/// A UTC instant to the second, for record-keeping (audit log, created_at).
/// Never used for financial dates. Text form is `YYYY-MM-DDTHH:MM:SSZ`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Timestamp(DateTime);

impl Timestamp {
    /// Midnight UTC at the start of `date`.
    pub fn start_of(date: Date) -> Timestamp {
        Timestamp(date.0.at(0, 0, 0, 0))
    }

    /// Whole seconds from `earlier` to `self` (negative when `self` is
    /// the earlier one).
    pub fn seconds_since(self, earlier: Timestamp) -> i64 {
        self.0.duration_since(earlier.0).as_secs()
    }

    /// Whole seconds since 1970-01-01T00:00:00Z.
    pub fn unix(self) -> i64 {
        self.0
            .duration_since(DateTime::constant(1970, 1, 1, 0, 0, 0, 0))
            .as_secs()
    }

    /// The instant `seconds` after 1970-01-01T00:00:00Z; `None` when that
    /// is past the last year there is.
    pub fn from_unix(seconds: i64) -> Option<Timestamp> {
        DateTime::constant(1970, 1, 1, 0, 0, 0, 0)
            .checked_add(SignedDuration::from_secs(seconds))
            .ok()
            .map(Timestamp)
    }

    /// The local clock time of this instant, `offset` seconds east of
    /// UTC: "2:32 PM". For display only.
    pub fn time_of_day(self, offset: i32) -> String {
        let local = self
            .0
            .saturating_add(SignedDuration::from_secs(i64::from(offset)));
        let (hour, minute) = (local.hour(), local.minute());
        let half = if hour < 12 { "AM" } else { "PM" };
        let hour = if hour % 12 == 0 { 12 } else { hour % 12 };
        format!("{hour}:{minute:02} {half}")
    }

    pub fn from_ymd_hms(
        year: i32,
        month: u32,
        day: u32,
        h: u32,
        m: u32,
        s: u32,
    ) -> Result<Timestamp> {
        let instant = || {
            let date = Date::from_ymd(year, month, day).ok()?;
            let time = jiff::civil::Time::new(
                i8::try_from(h).ok()?,
                i8::try_from(m).ok()?,
                i8::try_from(s).ok()?,
                0,
            );
            Some(Timestamp(date.0.to_datetime(time.ok()?)))
        };
        instant().ok_or_else(|| Error::Parse {
            kind: "timestamp",
            input: format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z"),
            reason: "no such instant".into(),
        })
    }
}

impl FromStr for Timestamp {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let parse = || {
            let b = s.as_bytes();
            let marks = [(10, b'T'), (13, b':'), (16, b':'), (19, b'Z')];
            if b.len() != 20 || marks.iter().any(|&(i, c)| b[i] != c) {
                return None;
            }
            let (year, month, day) = ymd(&b[..10])?;
            let (h, m, sec) = (
                digits(&b[11..13])?,
                digits(&b[14..16])?,
                digits(&b[17..19])?,
            );
            Timestamp::from_ymd_hms(year, month, day, h, m, sec).ok()
        };
        parse().ok_or_else(|| Error::Parse {
            kind: "timestamp",
            input: s.to_string(),
            reason: "expected YYYY-MM-DDTHH:MM:SSZ".into(),
        })
    }
}

impl fmt::Display for Timestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m, s) = (self.0.hour(), self.0.minute(), self.0.second());
        write!(f, "{}T{h:02}:{m:02}:{s:02}Z", Date(self.0.date()))
    }
}

/// Source of "today" and "now". Inject everywhere the engine needs the
/// current date or time.
pub trait Clock: Send + Sync {
    /// The current calendar date (local), for financial logic.
    fn today(&self) -> Date;

    /// The current UTC instant, for record-keeping only.
    fn now(&self) -> Timestamp;

    /// Seconds east of UTC of local time now, to show an instant as a
    /// local clock time.
    fn utc_offset(&self) -> i32;
}

/// A clock that always returns the same date and instant. Used by tests
/// and scenarios.
#[derive(Debug, Clone, Copy)]
pub struct FixedClock {
    today: Date,
    now: Timestamp,
    offset: i32,
}

impl FixedClock {
    /// `now` is midnight UTC at the start of `today`.
    pub fn new(today: Date) -> Self {
        FixedClock::with_now(today, Timestamp::start_of(today))
    }

    /// Local time is UTC.
    pub fn with_now(today: Date, now: Timestamp) -> Self {
        FixedClock {
            today,
            now,
            offset: 0,
        }
    }

    /// Local time is `offset` seconds east of UTC.
    pub fn with_offset(self, offset: i32) -> Self {
        FixedClock { offset, ..self }
    }
}

impl Clock for FixedClock {
    fn today(&self) -> Date {
        self.today
    }

    fn now(&self) -> Timestamp {
        self.now
    }

    fn utc_offset(&self) -> i32 {
        self.offset
    }
}

/// The real clock: the local calendar date. Constructed only by the app
/// shell; engine code receives it as `&dyn Clock`.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn today(&self) -> Date {
        // Screenshot runs (#63) pin "today" so sample data and shots are
        // the same every time. Debug builds only; never in a release.
        #[cfg(debug_assertions)]
        if let Some(day) = std::env::var("KANSHA_TODAY")
            .ok()
            .and_then(|s| s.parse::<Date>().ok())
        {
            return day;
        }
        Date(ZonedDateTime::now().date())
    }

    fn now(&self) -> Timestamp {
        // Truncated to whole seconds to match the stored text form.
        let now = Offset::UTC.to_datetime(jiff::Timestamp::now());
        Timestamp(now.date().at(now.hour(), now.minute(), now.second(), 0))
    }

    fn utc_offset(&self) -> i32 {
        ZonedDateTime::now().offset().seconds()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_of_day_is_local_twelve_hour() {
        let t = Timestamp::from_ymd_hms(2026, 10, 4, 18, 32, 9).unwrap();
        assert_eq!(t.time_of_day(0), "6:32 PM");
        assert_eq!(t.time_of_day(-4 * 3600), "2:32 PM");
        assert_eq!(t.time_of_day(-18 * 3600 - 32 * 60), "12:00 AM");
        assert_eq!(t.time_of_day(-6 * 3600 - 32 * 60), "12:00 PM");
        assert_eq!(t.time_of_day(5 * 3600 + 30 * 60), "12:02 AM");
        let early = Timestamp::from_ymd_hms(2026, 10, 4, 9, 5, 0).unwrap();
        assert_eq!(early.time_of_day(0), "9:05 AM");
    }

    #[test]
    fn parses_and_displays_iso() {
        let d: Date = "2026-02-28".parse().unwrap();
        assert_eq!((d.year(), d.month(), d.day()), (2026, 2, 28));
        assert_eq!(d.to_string(), "2026-02-28");
        assert_eq!(
            Date::from_ymd(2024, 2, 29).unwrap().to_string(),
            "2024-02-29"
        );
    }

    #[test]
    fn rejects_bad_dates() {
        for bad in [
            "",
            "2026-2-28",
            "2026/02/28",
            " 2026-02-28",
            "2026-02-28 ",
            "2026-02-30",
            "2025-02-29",
            "2026-13-01",
            "26-02-28xx",
            "2026-02-2a",
        ] {
            assert!(bad.parse::<Date>().is_err(), "accepted {bad:?}");
        }
        assert!(Date::from_ymd(2026, 2, 30).is_err());
    }

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn months_clamp_to_the_months_last_day() {
        let add = |s: &str, n| d(s).add_months(n).unwrap().to_string();
        assert_eq!(add("2026-01-31", 1), "2026-02-28");
        assert_eq!(add("2024-01-31", 1), "2024-02-29");
        assert_eq!(add("2026-03-31", -1), "2026-02-28");
        assert_eq!(add("2026-05-31", 1), "2026-06-30");
        assert_eq!(add("2026-02-28", 1), "2026-03-28");
        assert_eq!(add("2024-02-29", 12), "2025-02-28");
        assert_eq!(add("2024-02-29", 48), "2028-02-29");
        assert_eq!(add("2024-02-29", -12), "2023-02-28");
        assert_eq!(add("2026-12-15", 1), "2027-01-15");
        assert_eq!(add("2026-01-15", -1), "2025-12-15");
        assert_eq!(add("2026-07-04", 0), "2026-07-04");
        assert_eq!(add("2026-08-31", -120), "2016-08-31");
    }

    #[test]
    fn leap_years_follow_the_century_rule() {
        for (year, leap) in [
            (1900, false),
            (2000, true),
            (2024, true),
            (2026, false),
            (2100, false),
        ] {
            assert_eq!(Date::from_ymd(year, 2, 29).is_ok(), leap, "{year}");
            let end = Date::from_ymd(year, 2, 1).unwrap().last_of_month();
            assert_eq!(end.day(), if leap { 29 } else { 28 }, "{year}");
            let last = Date::from_ymd(year, 12, 31).unwrap();
            assert_eq!(last.day_of_year(), if leap { 366 } else { 365 }, "{year}");
        }
        assert_eq!(d("2026-01-01").day_of_year(), 1);
        assert_eq!(d("2026-04-30").last_of_month(), d("2026-04-30"));
        assert_eq!(d("2026-12-02").last_of_month(), d("2026-12-31"));
    }

    #[test]
    fn days_count_across_months_and_years() {
        assert_eq!(d("2026-02-28").add_days(1), Some(d("2026-03-01")));
        assert_eq!(d("2024-03-01").add_days(-1), Some(d("2024-02-29")));
        assert_eq!(d("2025-12-31").add_days(1), Some(d("2026-01-01")));
        assert_eq!(d("2026-01-01").add_days(0), Some(d("2026-01-01")));
        assert_eq!(d("2027-01-01").days_since(d("2026-01-01")), 365);
        assert_eq!(d("2024-02-28").days_since(d("2024-03-01")), -2);
        assert_eq!(d("2026-06-30").days_since(d("2026-06-30")), 0);
        // The Unix epoch, which online prices count from.
        assert_eq!(d("2026-12-25").days_since(d("1970-01-01")), 20_812);
        assert_eq!(d("1970-01-01").add_days(20_812), Some(d("2026-12-25")));
    }

    #[test]
    fn weekdays_run_monday_1_to_sunday_7() {
        assert_eq!(d("2026-12-21").weekday(), 1);
        assert_eq!(d("2026-12-25").weekday(), 5);
        assert_eq!(d("2026-12-27").weekday(), 7);
        assert_eq!(d("2000-02-29").weekday(), 2);
        assert_eq!(d("1970-01-01").weekday(), 4);
    }

    #[test]
    fn the_calendar_ends_with_9999() {
        let last = d("9999-12-31");
        assert_eq!(last.weekday(), 5);
        assert_eq!(last.last_of_month(), last);
        assert_eq!(last.add_days(1), None);
        assert_eq!(last.add_months(1), None);
        assert_eq!(last.add_months(-1), Some(d("9999-11-30")));
        assert!(Date::from_ymd(10_000, 1, 1).is_err());
        let first = d("0000-01-01");
        assert_eq!(first.add_days(-1), None);
        assert_eq!(first.add_months(-1), None);
        assert!(Date::from_ymd(-1, 12, 31).is_err());
        assert_eq!(last.days_since(first), 3_652_424);
        assert_eq!(first.add_days(3_652_424), Some(last));
        for n in [i64::MAX, i64::MIN, 1 << 40, -(1 << 40)] {
            assert_eq!(d("2026-01-01").add_days(n), None, "{n}");
            assert_eq!(d("2026-01-01").add_months(n), None, "{n}");
        }
    }

    #[test]
    fn seconds_count_across_days() {
        let t = |s: &str| s.parse::<Timestamp>().unwrap();
        let start = Timestamp::start_of(d("2026-03-01"));
        assert_eq!(start.to_string(), "2026-03-01T00:00:00Z");
        assert_eq!(start.seconds_since(t("2026-02-28T23:59:58Z")), 2);
        assert_eq!(t("2026-02-28T00:00:00Z").seconds_since(start), -86_400);
        assert_eq!(
            Timestamp::start_of(d("2026-12-25"))
                .seconds_since(Timestamp::start_of(d("1970-01-01"))),
            20_812 * 86_400
        );
        assert!(Timestamp::from_ymd_hms(2026, 2, 29, 0, 0, 0).is_err());
        assert!(Timestamp::from_ymd_hms(2026, 2, 28, 24, 0, 0).is_err());
    }

    /// The local date is the UTC instant moved by the offset, whatever
    /// zone the machine is in.
    #[test]
    fn system_clock_date_and_offset_agree() {
        let clock = SystemClock;
        let at = |clock: &SystemClock| {
            let secs = clock
                .now()
                .seconds_since(Timestamp::start_of(d("1970-01-01")));
            let local = secs + i64::from(clock.utc_offset());
            d("1970-01-01").add_days(local.div_euclid(86_400)).unwrap()
        };
        assert!(clock.utc_offset().abs() <= 14 * 3600);
        // Midnight can pass between two readings.
        let before = at(&clock);
        let today = clock.today();
        assert!(before == today || at(&clock) == today);
    }

    #[test]
    fn orders_chronologically() {
        let a: Date = "2025-12-31".parse().unwrap();
        let b: Date = "2026-01-01".parse().unwrap();
        assert!(a < b);
    }

    #[test]
    fn fixed_clock_returns_its_date() {
        let d: Date = "2026-06-30".parse().unwrap();
        let clock: &dyn Clock = &FixedClock::new(d);
        assert_eq!(clock.today(), d);
        assert_eq!(clock.now().to_string(), "2026-06-30T00:00:00Z");
    }

    #[test]
    fn timestamp_round_trips_and_rejects_bad_forms() {
        let t: Timestamp = "2026-09-24T01:55:25Z".parse().unwrap();
        assert_eq!(t.to_string(), "2026-09-24T01:55:25Z");
        assert_eq!(Timestamp::from_ymd_hms(2026, 9, 24, 1, 55, 25).unwrap(), t);
        for bad in [
            "",
            "2026-09-24T01:55:25",
            "2026-09-24 01:55:25Z",
            "2026-9-24T01:55:25Z",
            "2026-02-30T00:00:00Z",
            "2026-09-24T24:00:00Z",
            "2026-09-24T01:55:25.5Z",
        ] {
            assert!(bad.parse::<Timestamp>().is_err(), "accepted {bad:?}");
        }
    }

    #[test]
    fn system_clock_now_has_whole_seconds() {
        let now = SystemClock.now().to_string();
        assert_eq!(now.parse::<Timestamp>().unwrap().to_string(), now);
    }
}
