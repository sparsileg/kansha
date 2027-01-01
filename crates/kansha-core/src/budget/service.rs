//! Budget writes (BUD-020 … BUD-080): creating one from past
//! actuals, copying, years, and the amount edits of both views.

use std::collections::{BTreeMap, BTreeSet};

use super::period::{self, GraphAt, GraphPeriod};
use super::{Budget, BudgetCell, BudgetChoice, BudgetChoices, BudgetId, BudgetSource, CopyScope};
use crate::categories::{CategoryId, CategoryKind, SystemCategory};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::money::Money;
use crate::persistence::{Tx, budgets as repo, categories, settings};
use crate::reports::budget_actuals;

/// Actual in its usual sign (BUD-030): spending and money received both
/// positive. `amount` is in report sign (income positive).
pub(super) fn usual(kind: CategoryKind, amount: Money) -> Result<Money> {
    match kind {
        CategoryKind::Expense => amount.checked_neg().ok_or(Error::Overflow("budget")),
        _ => Ok(amount),
    }
}

/// The total of `months` months ÷ their number, whole dollars, half-even
/// (BUD-020). Rounded once: to cents first would lose the part that
/// decides a half.
fn average(total: Money, months: usize) -> Result<Money> {
    let avg = total.to_decimal() / rust_decimal::Decimal::from(months);
    Money::from_decimal(
        avg.round_dp_with_strategy(0, rust_decimal::RoundingStrategy::MidpointNearestEven),
    )
}

/// The 12 whole months before `year`-`month`, moved back so that none
/// is after the last whole month before `today` (BUD-020, BUD-070): a
/// month still to come has no spending to average.
fn average_window(year: i32, month: u32, today: Date) -> Result<(Date, Date)> {
    let (y, m) = (year, month).min((today.year(), today.month()));
    let first = Date::from_ymd(y, m, 1)?;
    let to = first.add_days(-1).ok_or(Error::Overflow("budget dates"))?;
    let from = first
        .add_months(-12)
        .ok_or(Error::Overflow("budget dates"))?;
    Ok((from, to))
}

/// Each category's actual from `from` to `to`, in report sign.
fn totals(
    conn: &rusqlite::Connection,
    from: Date,
    to: Date,
) -> Result<BTreeMap<CategoryId, Money>> {
    let mut out: BTreeMap<CategoryId, Money> = BTreeMap::new();
    for ((c, ..), amount) in budget_actuals(conn, from, to)? {
        let v = out.entry(c).or_insert(Money::ZERO);
        *v = v.checked_add(amount).ok_or(Error::Overflow("budget"))?;
    }
    Ok(out)
}

/// How far ahead Create Budget… goes: this year and the next two.
const YEARS_AHEAD: i32 = 2;

/// A category's actuals by calendar month, January first, in usual
/// sign.
type YearMonths = [Money; 12];

/// The 12 months a [`BudgetSource`] covers.
struct Window {
    from: Date,
    to: Date,
    /// The last day averaged: before `to` in a year that isn't over.
    done: Date,
}

impl Window {
    fn new(today: Date, source: BudgetSource) -> Result<Window> {
        let (from, before) = average_window(today.year(), today.month(), today)?;
        let year = match source {
            BudgetSource::Recent => {
                return Ok(Window {
                    from,
                    to: before,
                    done: before,
                });
            }
            BudgetSource::Year { year } => year,
        };
        let from = Date::from_ymd(year, 1, 1)?;
        if from > before {
            return Err(Error::Invalid(format!("{year} has no finished month yet")));
        }
        let to = Date::from_ymd(year, 12, 31)?;
        Ok(Window {
            from,
            to,
            done: to.min(before),
        })
    }

    /// How many months are averaged.
    fn months(&self) -> usize {
        if self.done == self.to {
            12
        } else {
            self.done.month() as usize
        }
    }

    /// The month's budget of an averaged category.
    fn average(&self, months: &YearMonths) -> Result<Money> {
        let n = self.months();
        let total = months
            .iter()
            .take(n)
            .try_fold(Money::ZERO, |sum, m| sum.checked_add(*m))
            .ok_or(Error::Overflow("budget"))?;
        average(total, n)
    }
}

/// The years Create Budget… can take amounts from (BUD-020), latest
/// first: those with income or spending and a finished month.
pub fn source_years(conn: &rusqlite::Connection, today: Date) -> Result<Vec<i32>> {
    let last = if today.month() == 1 {
        today.year() - 1
    } else {
        today.year()
    };
    repo::actual_years(conn, last)
}

/// The income and expense categories used in `source`'s months and their
/// actuals. The 12 months before this one also list the categories first
/// used this month, at zero: they belong in the budget. Balance
/// Adjustment fixes the books, not spending: never picked.
fn actuals(
    conn: &rusqlite::Connection,
    today: Date,
    source: BudgetSource,
    window: &Window,
) -> Result<BTreeMap<CategoryId, YearMonths>> {
    let picked = pickable(conn)?;
    let to = match source {
        BudgetSource::Recent => today,
        BudgetSource::Year { .. } => window.to,
    };
    let last = (window.to.year(), window.to.month());
    let mut out: BTreeMap<CategoryId, YearMonths> = BTreeMap::new();
    for ((c, year, month), total) in budget_actuals(conn, window.from, to)? {
        let Some(kind) = picked.get(&c) else { continue };
        let row = out.entry(c).or_insert([Money::ZERO; 12]);
        if (year, month) > last {
            continue;
        }
        if let Some(cell) = row.get_mut(month as usize - 1) {
            *cell = usual(*kind, total)?;
        }
    }
    Ok(out)
}

/// The kind of each category a new budget may pick.
fn pickable(conn: &rusqlite::Connection) -> Result<BTreeMap<CategoryId, CategoryKind>> {
    Ok(categories::list(conn)?
        .into_iter()
        .filter(|c| c.system != Some(SystemCategory::BalanceAdjustment))
        .map(|c| (c.id, c.fields.kind))
        .collect())
}

/// The categories Create Budget… offers from `source`, and what each
/// would be budgeted (BUD-020).
pub fn choices(
    conn: &rusqlite::Connection,
    today: Date,
    source: BudgetSource,
) -> Result<BudgetChoices> {
    let window = Window::new(today, source)?;
    let spikes = settings::budget_spikes(conn)?;
    let size = |m: Money| m.cents().unsigned_abs();
    let mut rows: Vec<BudgetChoice> = Vec::new();
    for (category, months) in actuals(conn, today, source, &window)? {
        // The first of equal months.
        let (largest_month, largest) =
            (2..)
                .zip(months.iter().skip(1))
                .fold((1, months[0]), |best, (n, m)| {
                    if size(*m) > size(best.1) {
                        (n, *m)
                    } else {
                        best
                    }
                });
        rows.push(BudgetChoice {
            category,
            average: window.average(&months)?,
            largest: largest.round_to_dollars()?,
            largest_month,
            spike: spikes.contains(&category),
        });
    }
    rows.sort_by_key(|r| std::cmp::Reverse(size(r.largest)));
    Ok(BudgetChoices {
        from: window.from,
        to: window.done,
        rows,
    })
}

/// Create Budget… (BUD-020) for `year`: this one or either of the next
/// two, in whole dollars, from `source`'s months. A category in `spikes`
/// is budgeted each month at that month's actual; any other gets its
/// average in every month. The spikes are remembered for the next
/// budget, with the earlier ones `source` has no use of. Balance
/// Adjustment is left out; it can be added by hand.
pub fn create(
    tx: &Tx<'_>,
    today: Date,
    name: &str,
    year: i32,
    source: BudgetSource,
    spikes: &[CategoryId],
) -> Result<Budget> {
    if !(today.year()..=today.year() + YEARS_AHEAD).contains(&year) {
        return Err(Error::Invalid(format!(
            "a new budget is for {} through {}",
            today.year(),
            today.year() + YEARS_AHEAD
        )));
    }
    let conn = tx.conn();
    let window = Window::new(today, source)?;
    let mut remembered = settings::budget_spikes(conn)?;
    let mut categories: Vec<CategoryId> = Vec::new();
    let mut cells: Vec<BudgetCell> = Vec::new();
    for (category, months) in actuals(conn, today, source, &window)? {
        categories.push(category);
        remembered.retain(|c| *c != category);
        let row = if spikes.contains(&category) {
            remembered.push(category);
            let mut row = months;
            for m in &mut row {
                *m = m.round_to_dollars()?;
            }
            row
        } else {
            [window.average(&months)?; 12]
        };
        cells.extend((1..=12).zip(row).map(|(month, amount)| BudgetCell {
            year,
            month,
            category,
            amount,
        }));
    }
    settings::put_list(tx, settings::BUDGET_SPIKES, &remembered)?;
    repo::insert(tx, name, &categories, &[year], &cells)
}

/// A Budget cell's "Set <Month> budget based on average monthly values"
/// (BUD-070): the category's monthly average over the 12 whole months
/// before `month` (none after the last whole month before `today`),
/// whole dollars, 0 with none. Returns the amount set.
pub fn set_average(
    tx: &Tx<'_>,
    today: Date,
    id: BudgetId,
    category: CategoryId,
    year: i32,
    month: u32,
) -> Result<Money> {
    if !(1..=12).contains(&month) {
        return Err(Error::Invalid(format!("no month {month}")));
    }
    let conn = tx.conn();
    let kind = categories::list(conn)?
        .into_iter()
        .find(|c| c.id == category)
        .map(|c| c.fields.kind)
        .ok_or_else(|| Error::Invalid("no such category".into()))?;
    let (from, to) = average_window(year, month, today)?;
    let total = totals(conn, from, to)?
        .get(&category)
        .copied()
        .unwrap_or(Money::ZERO);
    let amount = average(usual(kind, total)?, 12)?;
    set(tx, id, category, year, month, amount)?;
    Ok(amount)
}

/// Copy this budget… (BUD-040): a new budget with this one's categories
/// and every year's amounts.
pub fn copy(tx: &Tx<'_>, id: BudgetId, name: &str) -> Result<Budget> {
    let from = repo::get(tx.conn(), id)?;
    let cells = repo::cells(tx.conn(), id, None)?;
    repo::insert(tx, name, &from.categories, &from.years, &cells)
}

/// A separate budget for `year` (BUD-050): a new one holding only that
/// year, with this one's categories and its amounts of `from`.
pub fn copy_to_year(tx: &Tx<'_>, id: BudgetId, name: &str, from: i32, year: i32) -> Result<Budget> {
    let cells = moved_cells(tx, id, from, year)?;
    let categories = repo::get(tx.conn(), id)?.categories;
    repo::insert(tx, name, &categories, &[year], &cells)
}

/// The amounts the budget holds in `from`, as amounts of `year`.
fn moved_cells(tx: &Tx<'_>, id: BudgetId, from: i32, year: i32) -> Result<Vec<BudgetCell>> {
    if !repo::get(tx.conn(), id)?.years.contains(&from) {
        return Err(Error::Invalid(format!("the budget does not hold {from}")));
    }
    Ok(repo::cells(tx.conn(), id, Some((from, from)))?
        .into_iter()
        .map(|c| BudgetCell { year, ..c })
        .collect())
}

/// Edit budget name… (BUD-040).
pub fn rename(tx: &Tx<'_>, id: BudgetId, name: &str) -> Result<Budget> {
    repo::rename(tx, id, name)
}

/// Delete this budget… (BUD-040); transactions are untouched.
pub fn delete(tx: &Tx<'_>, id: BudgetId) -> Result<()> {
    repo::delete(tx, id)
}

/// Of the budget's categories not in `keep`, those holding an amount
/// in any year, by path ("Car: Gas"): what [`set_categories`] would
/// delete, for the UI to name before it does (#115).
pub fn losing_amounts(
    conn: &rusqlite::Connection,
    id: BudgetId,
    keep: &[CategoryId],
) -> Result<Vec<String>> {
    let held: BTreeSet<CategoryId> = repo::cells(conn, id, None)?
        .into_iter()
        .filter(|c| !c.amount.is_zero() && !keep.contains(&c.category))
        .map(|c| c.category)
        .collect();
    if held.is_empty() {
        return Ok(Vec::new());
    }
    let all = categories::list(conn)?;
    let by_id: BTreeMap<CategoryId, &crate::categories::Category> =
        all.iter().map(|c| (c.id, c)).collect();
    let mut out: Vec<String> = held
        .into_iter()
        .map(|id| {
            let mut parts = Vec::new();
            let mut cursor = Some(id);
            while let Some(c) = cursor
                && let Some(cat) = by_id.get(&c)
                && parts.len() < 64
            {
                parts.push(cat.fields.name.clone());
                cursor = cat.fields.parent;
            }
            parts.reverse();
            parts.join(": ")
        })
        .collect();
    out.sort_by_key(|s| s.to_lowercase());
    Ok(out)
}

/// Run `f`, a change to budget `id`'s cells in `year` (copy month, set
/// based on average), with what Edit > Undo needs to put every cell of
/// that year back, zeros included (#115, UI-060). No undo when `f`
/// changed nothing.
pub fn with_undo<T>(
    tx: &Tx<'_>,
    id: BudgetId,
    year: i32,
    label: &str,
    f: impl FnOnce(&Tx<'_>) -> Result<T>,
) -> Result<(T, Option<crate::undo::Undo>)> {
    let before = crate::undo::budget_before(tx.conn(), id, year)?;
    let out = f(tx)?;
    Ok((out, crate::undo::budget_after(tx.conn(), before, label)?))
}

/// Select categories to budget… (BUD-040). One taken off loses its
/// amounts, in every year: [`losing_amounts`] names them first.
pub fn set_categories(tx: &Tx<'_>, id: BudgetId, categories: &[CategoryId]) -> Result<Budget> {
    repo::set_categories(tx, id, categories)
}

/// Add `year` (BUD-050): with `copy_from`'s amounts, or with none (only
/// the categories, which every year shares).
pub fn create_year(tx: &Tx<'_>, id: BudgetId, year: i32, copy_from: Option<i32>) -> Result<Budget> {
    let cells = match copy_from {
        None => Vec::new(),
        Some(from) => moved_cells(tx, id, from, year)?,
    };
    repo::add_year(tx, id, year, &cells)
}

/// One month's budget for one category (Annual View, BUD-070).
pub fn set(
    tx: &Tx<'_>,
    id: BudgetId,
    category: CategoryId,
    year: i32,
    month: u32,
    amount: Money,
) -> Result<()> {
    amount.within_limit()?;
    repo::set_cells(
        tx,
        id,
        &[BudgetCell {
            year,
            month,
            category,
            amount,
        }],
    )
}

/// `amount` spread over `months`: equal parts, the remainder to the
/// last. Whole dollars stay whole dollars.
pub(super) fn spread(amount: Money, months: usize) -> Result<Vec<Money>> {
    let n = i64::try_from(months).map_err(|_| Error::Overflow("budget"))?;
    if n == 0 {
        return Ok(Vec::new());
    }
    let unit = if amount.cents() % 100 == 0 { 100 } else { 1 };
    let units = amount.cents() / unit;
    let part = units / n;
    let last = units - part * (n - 1);
    let mut out = vec![Money::from_cents(part * unit); months - 1];
    out.push(Money::from_cents(last * unit));
    Ok(out)
}

/// The Graph View's budget edit (BUD-060): `amount` for the whole
/// period, spread over its months.
pub fn set_period(
    tx: &Tx<'_>,
    today: Date,
    id: BudgetId,
    category: CategoryId,
    period: GraphPeriod,
    at: Option<GraphAt>,
    amount: Money,
) -> Result<()> {
    amount.within_limit()?;
    let held = repo::get(tx.conn(), id)?.years;
    let span = period::resolve(period, at, period::day_in(&held, period, today)?)?;
    if let Some((y, _)) = span.months.iter().find(|(y, _)| !held.contains(y)) {
        return Err(Error::Invalid(format!("the budget has no {y}")));
    }
    let cells: Vec<BudgetCell> = span
        .months
        .iter()
        .zip(spread(amount, span.months.len())?)
        .map(|(&(year, month), amount)| BudgetCell {
            year,
            month,
            category,
            amount,
        })
        .collect();
    repo::set_cells(tx, id, &cells)
}

/// Copy `month`'s budget to the year's other months (BUD-070): every
/// category's (the header's Budget ▾ menu), or one's (a row's ⇉ or a
/// Budget cell's ▾).
pub fn copy_month(
    tx: &Tx<'_>,
    id: BudgetId,
    year: i32,
    month: u32,
    scope: CopyScope,
    category: Option<CategoryId>,
) -> Result<()> {
    if !(1..=12).contains(&month) {
        return Err(Error::Invalid(format!("no month {month}")));
    }
    let budget = repo::get(tx.conn(), id)?;
    let source: BTreeMap<CategoryId, Money> = repo::cells(tx.conn(), id, Some((year, year)))?
        .into_iter()
        .filter(|c| c.month == month)
        .map(|c| (c.category, c.amount))
        .collect();
    let targets = (1..=12u32).filter(|m| match scope {
        CopyScope::Future => *m > month,
        CopyScope::Past => *m < month,
        CopyScope::All => *m != month,
    });
    let mut cells = Vec::new();
    for m in targets {
        for c in budget
            .categories
            .iter()
            .filter(|c| category.is_none_or(|one| one == **c))
        {
            cells.push(BudgetCell {
                year,
                month: m,
                category: *c,
                amount: source.get(c).copied().unwrap_or(Money::ZERO),
            });
        }
    }
    repo::set_cells(tx, id, &cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(s: &str) -> Money {
        s.parse().unwrap()
    }

    #[test]
    fn spreading_gives_the_remainder_to_the_last_month() {
        assert_eq!(
            spread(m("100"), 3).unwrap(),
            vec![m("33"), m("33"), m("34")]
        );
        assert_eq!(spread(m("100.00"), 1).unwrap(), vec![m("100")]);
        assert_eq!(
            spread(m("10.01"), 3).unwrap(),
            vec![m("3.33"), m("3.33"), m("3.35")]
        );
        assert_eq!(
            spread(m("-10"), 3).unwrap(),
            vec![m("-3"), m("-3"), m("-4")]
        );
        assert_eq!(spread(m("0"), 2).unwrap(), vec![m("0"), m("0")]);
    }

    #[test]
    fn the_monthly_average_rounds_half_even_to_dollars() {
        assert_eq!(average(m("1200"), 12).unwrap(), m("100"));
        // 30 ÷ 12 = 2.50 → 2; 42 ÷ 12 = 3.50 → 4.
        assert_eq!(average(m("30"), 12).unwrap(), m("2"));
        assert_eq!(average(m("42"), 12).unwrap(), m("4"));
        assert_eq!(average(m("-90"), 12).unwrap(), m("-8"));
        // Rounded once: 0.504… is over a half; as cents it would be 0.50.
        assert_eq!(average(m("6.05"), 12).unwrap(), m("1"));
        assert_eq!(average(m("3006.05"), 12).unwrap(), m("251"));
    }
}
