//! What the budget view shows (BUD-030 … BUD-070): the Annual grid,
//! the Graph rows, and the summary band, every figure worked out here
//! in cents and shown in whole dollars, half-even. Also the Insights
//! card (CARD-090), from the same lines.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::Datelike;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::period::{self, GraphAt, GraphPeriod, Ym, add_months, range_label};
use super::service::usual;
use super::{Budget, BudgetId};
use crate::categories::{Category, CategoryId, CategoryKind, SystemCategory};
use crate::date::Date;
use crate::error::{Error, Result};
use crate::money::{Money, mul_div};
use crate::persistence::{budgets as repo, categories};
use crate::reports::budget_actuals;
use crate::text_enum::text_enum;

/// Budget, actual, and Budget − Actual, in whole dollars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BudgetFigures {
    pub budget: Money,
    pub actual: Money,
    pub balance: Money,
}

/// Where every bar's budget ends, in thousandths of its width: two
/// thirds, so the rest has room for half the budget again (BUD-060).
const BAR_END: u32 = 666;

/// A bar of actual against budget, in thousandths of its width
/// (BUD-060). The budget ends at the same place on every bar, whatever
/// its amount; only what goes past the budget is drawn past it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Bar {
    /// Where the budget ends.
    pub end: u32,
    /// There is a budget to draw, from 0 to `end`.
    pub budgeted: bool,
    /// The actual within the budget, from 0.
    pub used: u32,
    /// The actual past the budget, from `end`; 0 only when what is past
    /// it rounds to no dollars.
    pub past: u32,
    /// It goes on past the bar's right edge.
    pub beyond: bool,
}

text_enum! {
    /// What is written right of a Graph View bar (BUD-060).
    pub enum Standing {
        /// Money left to spend.
        Left = "left",
        /// Over budget.
        Over = "over",
        /// A negative budget went further below zero.
        Under = "under",
        /// Income not yet received.
        ToCome = "to_come",
        /// Income, or the total, above its budget: no problem.
        More = "more",
        /// The total below its budget.
        Less = "less",
    }
}

/// The summary band (BUD-040): expenses only, over the range shown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Summary {
    /// "Jan 2026 - Oct 2026".
    pub range: String,
    pub spending: Money,
    pub budget: Money,
    /// LEFT (or OVER): how far spending is from the budget, positive.
    pub amount: Money,
    pub over: bool,
    pub bar: Bar,
}

/// One Annual View row (BUD-070).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AnnualRow {
    /// The budgeted category; `None` on Everything Else and totals.
    pub category: Option<CategoryId>,
    /// The path before the name, with its ": ", as "Car: Gas: ".
    pub prefix: String,
    /// Shown bold.
    pub name: String,
    /// January through December.
    pub months: Vec<BudgetFigures>,
    /// Through the last month counted in To Date.
    pub to_date: BudgetFigures,
    pub year: BudgetFigures,
    /// Each month's budget as entered, in cents, for its edit box.
    pub entered: Vec<Money>,
    /// The categories its actual counts: the category and its
    /// subcategories not budgeted themselves; Everything Else's
    /// categories. Its transactions are theirs.
    pub counted: Vec<CategoryId>,
    /// Everything Else only: the categories in it (actual only).
    pub children: Vec<AnnualRow>,
}

/// Expenses or Income, with its totals on its heading row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AnnualGroup {
    pub kind: CategoryKind,
    pub total: AnnualRow,
    pub rows: Vec<AnnualRow>,
    /// Everything Else, when it has any actual.
    pub other: Option<AnnualRow>,
}

/// One month of the Annual View.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MonthColumn {
    pub month: u32,
    /// "Jan".
    pub short: String,
    /// "January".
    pub long: String,
    pub from: Date,
    pub to: Date,
    /// Past, current, or with any actual already: Details shows its
    /// Budget, Actual, and Balance, else its Budget only.
    pub detailed: bool,
}

/// The Annual View of one year (BUD-070).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AnnualView {
    pub budget: Budget,
    pub year: i32,
    /// The budget holds this year; when not, the view asks to create it
    /// (BUD-050) and its budgets are 0.
    pub held: bool,
    /// The current month, shaded, when the year is this one.
    pub current: Option<u32>,
    /// Months that are past or current (0–12): To Date counts them.
    pub to_date: u32,
    pub columns: Vec<MonthColumn>,
    pub summary: Summary,
    /// Expenses, then Income.
    pub groups: Vec<AnnualGroup>,
    /// Income − Expenses.
    pub total: AnnualRow,
}

/// One Graph View row (BUD-060).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GraphRow {
    pub category: Option<CategoryId>,
    pub prefix: String,
    pub name: String,
    pub figures: BudgetFigures,
    /// The period's budget as entered, in cents, for its edit box.
    pub entered: Money,
    pub standing: Standing,
    /// The balance, positive: "N left", "N over", "N to come".
    pub amount: Money,
    /// `None` on the total when its budget is zero or less.
    pub bar: Option<Bar>,
    /// As [`AnnualRow::counted`].
    pub counted: Vec<CategoryId>,
    /// Everything Else only: the categories in it (actual only).
    pub children: Vec<GraphRow>,
}

/// Expenses or Income in the Graph View.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GraphGroup {
    pub kind: CategoryKind,
    pub total: GraphRow,
    pub rows: Vec<GraphRow>,
    pub other: Option<GraphRow>,
}

/// The Graph View of one period (BUD-060).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct GraphView {
    pub budget: Budget,
    pub period: GraphPeriod,
    /// The month, quarter, or year shown, and its neighbors (Monthly,
    /// Quarterly, Yearly).
    pub at: Option<GraphAt>,
    pub prev: Option<GraphAt>,
    pub next: Option<GraphAt>,
    /// "October 2026", "Q4 2026", "2026"; empty for the others.
    pub title: String,
    /// A year the period needs and the budget lacks: the view asks to
    /// create it (BUD-050). Never set for Last 3 and Last 6 months.
    pub missing_year: Option<i32>,
    /// Every month of the period is in a year the budget holds, so a
    /// row's budget can be edited.
    pub editable: bool,
    /// The period's first and last days.
    pub from: Date,
    pub to: Date,
    pub summary: Summary,
    pub groups: Vec<GraphGroup>,
    pub total: GraphRow,
}

pub(crate) fn plus(a: i64, b: i64) -> Result<i64> {
    a.checked_add(b).ok_or(Error::Overflow("budget"))
}

pub(crate) fn minus(a: i64, b: i64) -> Result<i64> {
    a.checked_sub(b).ok_or(Error::Overflow("budget"))
}

fn dollars(cents: i64) -> Result<Money> {
    Money::from_cents(cents).round_to_dollars()
}

fn figures(budget: i64, actual: i64) -> Result<BudgetFigures> {
    Ok(BudgetFigures {
        budget: dollars(budget)?,
        actual: dollars(actual)?,
        balance: dollars(minus(budget, actual)?)?,
    })
}

/// Whether `actual` is past `budget` by an amount that shows in whole
/// dollars. One that rounds to 0 is on budget (BUD-040).
fn is_past(budget: i64, actual: i64) -> Result<bool> {
    Ok(dollars(minus(actual, budget)?)? > Money::ZERO)
}

/// The bar for `actual` against `budget` (BUD-060). With nothing
/// budgeted there is no scale, so any actual fills the part past the end.
fn bar(budget: i64, actual: i64) -> Result<Bar> {
    let room = 1000 - BAR_END;
    let budgeted = budget > 0;
    let part = |of: i64| -> Result<u32> {
        let v = mul_div(of, i64::from(BAR_END), budget)?.clamp(0, i64::from(BAR_END));
        Ok(u32::try_from(v).unwrap_or(0))
    };
    let over = minus(actual, budget)?;
    let is_past = is_past(budget, actual)?;
    let (past, beyond) = if !is_past {
        (0, false)
    } else if !budgeted {
        (room, false)
    } else if over >= budget {
        (room, true)
    } else {
        let v = part(over)?;
        (v.clamp(1, room), v > room)
    };
    Ok(Bar {
        end: BAR_END,
        budgeted,
        used: match (budgeted, is_past) {
            (false, _) => 0,
            (true, true) => BAR_END,
            (true, false) => part(actual)?,
        },
        past,
        beyond,
    })
}

/// Budgets and actuals by month for one line of the view, in cents.
#[derive(Debug, Clone)]
pub(crate) struct Line {
    pub(crate) category: Option<CategoryId>,
    pub(crate) prefix: String,
    pub(crate) name: String,
    pub(crate) budget: Vec<i64>,
    pub(crate) actual: Vec<i64>,
    pub(crate) counted: Vec<CategoryId>,
    pub(crate) children: Vec<Line>,
}

impl Line {
    pub(crate) fn new(
        category: Option<CategoryId>,
        prefix: String,
        name: String,
        n: usize,
    ) -> Line {
        Line {
            category,
            prefix,
            name,
            budget: vec![0; n],
            actual: vec![0; n],
            counted: category.into_iter().collect(),
            children: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, other: &Line) -> Result<()> {
        for (a, b) in self.budget.iter_mut().zip(&other.budget) {
            *a = plus(*a, *b)?;
        }
        for (a, b) in self.actual.iter_mut().zip(&other.actual) {
            *a = plus(*a, *b)?;
        }
        Ok(())
    }

    fn sub(&mut self, other: &Line) -> Result<()> {
        for (a, b) in self.budget.iter_mut().zip(&other.budget) {
            *a = minus(*a, *b)?;
        }
        for (a, b) in self.actual.iter_mut().zip(&other.actual) {
            *a = minus(*a, *b)?;
        }
        Ok(())
    }

    /// Budget and actual over the first `n` months.
    fn through(&self, n: usize) -> Result<(i64, i64)> {
        let mut b = 0;
        let mut a = 0;
        for i in 0..n.min(self.budget.len()) {
            b = plus(b, self.budget[i])?;
            a = plus(a, self.actual[i])?;
        }
        Ok((b, a))
    }
}

pub(crate) struct Group {
    pub(crate) kind: CategoryKind,
    pub(crate) rows: Vec<Line>,
    pub(crate) other: Option<Line>,
    pub(crate) total: Line,
}

/// The category's path, parent first.
fn parts(by_id: &HashMap<CategoryId, &Category>, id: CategoryId) -> Vec<String> {
    let mut out = Vec::new();
    let mut cursor = Some(id);
    while let Some(c) = cursor
        && let Some(cat) = by_id.get(&c)
        && out.len() < 64
    {
        out.push(cat.fields.name.clone());
        cursor = cat.fields.parent;
    }
    out.reverse();
    out
}

fn split_path(mut p: Vec<String>) -> (String, String) {
    let name = p.pop().unwrap_or_default();
    let prefix = p.iter().map(|s| format!("{s}: ")).collect();
    (prefix, name)
}

pub(crate) fn first_day((y, m): Ym) -> Result<Date> {
    Date::from_ymd(y, m, 1)
}

pub(crate) fn last_day(ym: Ym) -> Result<Date> {
    first_day(add_months(ym, 1))?
        .naive()
        .pred_opt()
        .map(Date::from_naive)
        .ok_or(Error::Overflow("budget dates"))
}

/// The budget's lines over `months`: Expenses, then Income, and the
/// total (Income − Expenses). Months in years it lacks budget 0.
pub(crate) fn build(
    conn: &Connection,
    budget: &Budget,
    months: &[Ym],
) -> Result<(Vec<Group>, Line)> {
    let n = months.len();
    let index: HashMap<Ym, usize> = months.iter().enumerate().map(|(i, m)| (*m, i)).collect();
    let all = categories::list(conn)?;
    let by_id: HashMap<CategoryId, &Category> = all.iter().map(|c| (c.id, c)).collect();
    let budgeted: BTreeSet<CategoryId> = budget.categories.iter().copied().collect();

    // Budgets.
    let mut lines: BTreeMap<CategoryId, Line> = BTreeMap::new();
    for c in &budgeted {
        let (prefix, name) = split_path(parts(&by_id, *c));
        lines.insert(*c, Line::new(Some(*c), prefix, name, n));
    }
    if let (Some(first), Some(last)) = (months.first(), months.last()) {
        for cell in repo::cells(conn, budget.id, Some((first.0, last.0)))? {
            if let (Some(&i), Some(line)) = (
                index.get(&(cell.year, cell.month)),
                lines.get_mut(&cell.category),
            ) {
                line.budget[i] = plus(line.budget[i], cell.amount.cents())?;
            }
        }
    }

    // Actuals: a budgeted category takes in its subcategories that are
    // not budgeted themselves; the rest is Everything Else, but for
    // Balance Adjustment.
    let owner: HashMap<CategoryId, CategoryId> = all
        .iter()
        .filter_map(|c| {
            let mut cursor = Some(c.id);
            let mut depth = 0;
            while let Some(x) = cursor
                && depth < 64
            {
                if budgeted.contains(&x) {
                    return Some((c.id, x));
                }
                cursor = by_id.get(&x).and_then(|k| k.fields.parent);
                depth += 1;
            }
            None
        })
        .collect();
    for c in &all {
        if let Some(h) = owner.get(&c.id)
            && *h != c.id
            && let Some(line) = lines.get_mut(h)
        {
            line.counted.push(c.id);
        }
    }
    let mut others: BTreeMap<CategoryId, Line> = BTreeMap::new();
    if let (Some(first), Some(last)) = (months.first(), months.last()) {
        for ((c, y, m), amount) in budget_actuals(conn, first_day(*first)?, last_day(*last)?)? {
            let Some(&i) = index.get(&(y, m)) else {
                continue;
            };
            let Some(cat) = by_id.get(&c) else { continue };
            let amount = usual(cat.fields.kind, amount)?.cents();
            let line = match owner.get(&c).and_then(|h| lines.get_mut(h)) {
                Some(line) => line,
                // Not budgeted, Balance Adjustment counts nowhere.
                None if cat.system == Some(SystemCategory::BalanceAdjustment) => continue,
                None => others.entry(c).or_insert_with(|| {
                    let (prefix, name) = split_path(parts(&by_id, c));
                    Line::new(Some(c), prefix, name, n)
                }),
            };
            line.actual[i] = plus(line.actual[i], amount)?;
        }
    }

    let kind_of = |c: &CategoryId| by_id.get(c).map(|k| k.fields.kind);
    let order = |l: &Line| format!("{}{}", l.prefix, l.name).to_lowercase();
    let mut groups = Vec::new();
    let mut total = Line::new(None, String::new(), "Total".into(), n);
    for kind in [CategoryKind::Expense, CategoryKind::Income] {
        let label = match kind {
            CategoryKind::Income => "Income",
            _ => "Expenses",
        };
        let mut rows: Vec<Line> = lines
            .iter()
            .filter(|(c, _)| kind_of(c) == Some(kind))
            .map(|(_, l)| l.clone())
            .collect();
        rows.sort_by_cached_key(order);
        let mut children: Vec<Line> = others
            .iter()
            .filter(|(c, _)| kind_of(c) == Some(kind))
            .map(|(_, l)| l.clone())
            .collect();
        children.sort_by_cached_key(order);
        let other = if children.is_empty() {
            None
        } else {
            let mut o = Line::new(None, String::new(), "Everything Else".into(), n);
            for c in &children {
                o.add(c)?;
                o.counted.push(c.counted[0]);
            }
            o.children = children;
            Some(o)
        };
        let mut sum = Line::new(None, String::new(), label.into(), n);
        for r in rows.iter().chain(other.as_ref()) {
            sum.add(r)?;
        }
        match kind {
            CategoryKind::Income => total.add(&sum)?,
            _ => total.sub(&sum)?,
        }
        groups.push(Group {
            kind,
            rows,
            other,
            total: sum,
        });
    }
    Ok((groups, total))
}

fn summary(groups: &[Group], months: &[Ym]) -> Result<Summary> {
    let (budget, actual) = match groups.iter().find(|g| g.kind == CategoryKind::Expense) {
        Some(g) => g.total.through(months.len())?,
        None => (0, 0),
    };
    let left = minus(budget, actual)?;
    Ok(Summary {
        range: range_label(months),
        spending: dollars(actual)?,
        budget: dollars(budget)?,
        amount: dollars(left.checked_abs().ok_or(Error::Overflow("budget"))?)?,
        over: is_past(budget, actual)?,
        bar: bar(budget, actual)?,
    })
}

fn annual_row(l: &Line, to_date: usize) -> Result<AnnualRow> {
    let (tb, ta) = l.through(to_date)?;
    let (yb, ya) = l.through(12)?;
    Ok(AnnualRow {
        category: l.category,
        prefix: l.prefix.clone(),
        name: l.name.clone(),
        months: l
            .budget
            .iter()
            .zip(&l.actual)
            .map(|(b, a)| figures(*b, *a))
            .collect::<Result<_>>()?,
        to_date: figures(tb, ta)?,
        year: figures(yb, ya)?,
        entered: l.budget.iter().map(|b| Money::from_cents(*b)).collect(),
        counted: l.counted.clone(),
        children: l
            .children
            .iter()
            .map(|c| annual_row(c, to_date))
            .collect::<Result<_>>()?,
    })
}

/// The Annual View of `year` (BUD-070).
pub fn annual(conn: &Connection, today: Date, id: BudgetId, year: i32) -> Result<AnnualView> {
    let budget = repo::get(conn, id)?;
    let months: Vec<Ym> = (1..=12).map(|m| (year, m)).collect();
    let (groups, total) = build(conn, &budget, &months)?;
    let to_date = match year.cmp(&today.year()) {
        std::cmp::Ordering::Less => 12,
        std::cmp::Ordering::Equal => today.month(),
        std::cmp::Ordering::Greater => 0,
    };
    let n = usize::try_from(to_date).unwrap_or(0);
    // Transactions entered ahead count as soon as they are entered.
    let used = |i: usize| {
        groups.iter().any(|g| {
            let others = g.other.iter().flat_map(|o| &o.children);
            g.rows.iter().chain(others).any(|l| l.actual[i] != 0)
        })
    };
    let columns = months
        .iter()
        .enumerate()
        .map(|(i, &(y, m))| {
            Ok(MonthColumn {
                month: m,
                short: period::month_label((y, m))
                    .split(' ')
                    .next()
                    .unwrap_or("")
                    .to_string(),
                long: period::long_month(m).to_string(),
                from: first_day((y, m))?,
                to: last_day((y, m))?,
                detailed: i < n || used(i),
            })
        })
        .collect::<Result<_>>()?;
    Ok(AnnualView {
        columns,
        held: budget.years.contains(&year),
        year,
        current: (year == today.year()).then_some(today.month()),
        to_date,
        summary: summary(&groups, &months)?,
        groups: groups
            .iter()
            .map(|g| {
                Ok(AnnualGroup {
                    kind: g.kind,
                    total: annual_row(&g.total, n)?,
                    rows: g
                        .rows
                        .iter()
                        .map(|r| annual_row(r, n))
                        .collect::<Result<_>>()?,
                    other: g.other.as_ref().map(|o| annual_row(o, n)).transpose()?,
                })
            })
            .collect::<Result<_>>()?,
        total: annual_row(&total, n)?,
        budget,
    })
}

/// A Graph View row; `kind` is `None` on the total (Income − Expenses).
/// More income than budgeted is no problem, so it is not "over".
fn graph_row(l: &Line, kind: Option<CategoryKind>) -> Result<GraphRow> {
    let (b, a) = l.through(l.budget.len())?;
    let balance = minus(b, a)?;
    let standing = match (kind, !is_past(b, a)?) {
        (Some(CategoryKind::Income), true) => Standing::ToCome,
        (None, true) => Standing::Less,
        (Some(CategoryKind::Income) | None, false) => Standing::More,
        (Some(_), true) => Standing::Left,
        (Some(_), false) if b < 0 => Standing::Under,
        (Some(_), false) => Standing::Over,
    };
    Ok(GraphRow {
        category: l.category,
        prefix: l.prefix.clone(),
        name: l.name.clone(),
        figures: figures(b, a)?,
        entered: Money::from_cents(b),
        standing,
        amount: dollars(balance.checked_abs().ok_or(Error::Overflow("budget"))?)?,
        bar: (kind.is_some() || b > 0).then(|| bar(b, a)).transpose()?,
        counted: l.counted.clone(),
        children: l
            .children
            .iter()
            .map(|c| graph_row(c, kind))
            .collect::<Result<_>>()?,
    })
}

/// The Graph View of one period (BUD-060).
pub fn graph(
    conn: &Connection,
    today: Date,
    id: BudgetId,
    period: GraphPeriod,
    at: Option<GraphAt>,
) -> Result<GraphView> {
    let budget = repo::get(conn, id)?;
    let span = period::resolve(period, at, period::day_in(&budget.years, period, today)?)?;
    let missing = span
        .months
        .iter()
        .map(|(y, _)| *y)
        .find(|y| !budget.years.contains(y));
    let (groups, total) = build(conn, &budget, &span.months)?;
    Ok(GraphView {
        period,
        at: span.at,
        prev: span.prev,
        next: span.next,
        title: span.title.clone(),
        missing_year: missing.filter(|_| span.asks),
        editable: missing.is_none(),
        from: match span.months.first() {
            Some(m) => first_day(*m)?,
            None => today,
        },
        to: match span.months.last() {
            Some(m) => last_day(*m)?,
            None => today,
        },
        summary: summary(&groups, &span.months)?,
        groups: groups
            .iter()
            .map(|g| {
                let row = |l: &Line| graph_row(l, Some(g.kind));
                Ok(GraphGroup {
                    kind: g.kind,
                    total: row(&g.total)?,
                    rows: g.rows.iter().map(row).collect::<Result<_>>()?,
                    other: g.other.as_ref().map(row).transpose()?,
                })
            })
            .collect::<Result<_>>()?,
        total: graph_row(&total, None)?,
        budget,
    })
}

/// The budget named by `id`, or the first by name when it is gone or
/// none is named.
pub(crate) fn chosen(conn: &Connection, id: Option<BudgetId>) -> Result<Option<Budget>> {
    let mut all = repo::list(conn)?;
    let at = all.iter().position(|b| Some(b.id) == id).unwrap_or(0);
    Ok((at < all.len()).then(|| all.swap_remove(at)))
}

text_enum! {
    /// The months the card counts (CARD-090).
    pub enum CardPeriod {
        Month = "month",
        /// January through this month, as [`GraphPeriod::YearToDate`].
        YearToDate = "year_to_date",
    }
}

text_enum! {
    /// Which categories the card lists (CARD-090).
    pub enum CardList {
        /// Those over budget, the furthest over first.
        Over = "over",
        /// Those with spending, the highest percent of budget first.
        Near = "near",
        /// The ones the user checked, in the budget's order.
        Chosen = "chosen",
    }
}

/// What the Budget card shows, set by its list and its Customize…
/// (CARD-090); a book setting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CardOptions {
    /// `None`, or one since deleted, is the first by name.
    pub budget: Option<BudgetId>,
    pub period: CardPeriod,
    pub list: CardList,
    /// How many categories to list; every one with [`CardList::Chosen`].
    pub rows: i64,
    /// For [`CardList::Chosen`]; one not in the budget is not listed.
    pub categories: Vec<CategoryId>,
}

impl Default for CardOptions {
    fn default() -> Self {
        CardOptions {
            budget: None,
            period: CardPeriod::Month,
            list: CardList::Over,
            rows: 3,
            categories: Vec::new(),
        }
    }
}

/// A budgeted expense category listed on the card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CardRow {
    pub category: CategoryId,
    pub prefix: String,
    pub name: String,
    /// Spending as a percent of the budget; `None` with nothing budgeted.
    pub percent: Option<i64>,
    /// What is left, or how far over; positive, in whole dollars.
    pub amount: Money,
    pub over: bool,
}

/// How far through the card's period today is (CARD-090).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum CardPace {
    /// Day `day` of the period's `days`.
    Current { day: u32, days: u32 },
    /// The year shown has not begun.
    Coming { starts: Date },
    /// The year shown is over.
    Past,
}

/// The Insights Budget card: this month, or the year to date, against
/// its budget; in a budget that lacks this year, the nearest year it
/// holds (CARD-090).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BudgetCard {
    pub budget: BudgetId,
    pub name: String,
    /// The year shown.
    pub year: i32,
    /// `false` for a budget with no years at all: nothing to show.
    pub held: bool,
    pub summary: Summary,
    /// Spending as a percent of the budget; `None` with nothing budgeted.
    pub percent: Option<i64>,
    pub pace: CardPace,
    pub rows: Vec<CardRow>,
}

/// `actual` as a percent of `budget`; `None` with nothing budgeted.
fn card_percent(budget: i64, actual: i64) -> Result<Option<i64>> {
    (budget > 0)
        .then(|| mul_div(actual, 100, budget))
        .transpose()
}

/// Highest percent of budget first; spending with no budget before all.
fn nearest(a: (i64, i64), b: (i64, i64)) -> Ordering {
    let cross = |actual: i64, budget: i64| i128::from(actual) * i128::from(budget);
    match (a.0 > 0, b.0 > 0) {
        (true, true) => cross(b.1, a.0).cmp(&cross(a.1, b.0)),
        (x, y) => x.cmp(&y),
    }
}

/// The Budget card as `options` has it; `None` with no budgets.
pub fn card(conn: &Connection, today: Date, options: &CardOptions) -> Result<Option<BudgetCard>> {
    let Some(budget) = chosen(conn, options.budget)? else {
        return Ok(None);
    };
    // Today, or the nearest day in a year the budget holds; outside this
    // year the year to date is that whole year.
    let on = period::day_in(&budget.years, GraphPeriod::Monthly, today)?;
    let month = (on.year(), on.month());
    let span = match options.period {
        CardPeriod::Month => None,
        CardPeriod::YearToDate if month.0 == today.year() => Some(GraphPeriod::YearToDate),
        CardPeriod::YearToDate => Some(GraphPeriod::Yearly),
    };
    let months = match span {
        None => vec![month],
        Some(p) => period::resolve(p, None, on)?.months,
    };
    let pace = match month.0.cmp(&today.year()) {
        Ordering::Greater => CardPace::Coming {
            starts: first_day((month.0, 1))?,
        },
        Ordering::Less => CardPace::Past,
        Ordering::Equal => {
            let end = last_day(month)?;
            match options.period {
                CardPeriod::Month => CardPace::Current {
                    day: today.day(),
                    days: end.day(),
                },
                CardPeriod::YearToDate => CardPace::Current {
                    day: today.naive().ordinal(),
                    days: end.naive().ordinal(),
                },
            }
        }
    };
    let (groups, _) = build(conn, &budget, &months)?;
    let held = !budget.years.is_empty();
    let mut percent = None;
    let mut rows: Vec<(CategoryId, &Line, i64, i64)> = Vec::new();
    if let Some(g) = groups.iter().find(|g| g.kind == CategoryKind::Expense) {
        let (b, a) = g.total.through(months.len())?;
        percent = card_percent(b, a)?;
        if held {
            for r in &g.rows {
                let Some(c) = r.category else { continue };
                let (b, a) = r.through(months.len())?;
                let listed = match options.list {
                    CardList::Over => is_past(b, a)?,
                    CardList::Near => a > 0,
                    CardList::Chosen => options.categories.contains(&c),
                };
                if listed {
                    rows.push((c, r, b, a));
                }
            }
        }
    }
    // Stable: equal ones stay in the budget's order.
    match options.list {
        CardList::Over => {
            rows.sort_by_key(|(_, _, b, a)| std::cmp::Reverse(i128::from(*a) - i128::from(*b)));
        }
        CardList::Near => rows.sort_by(|x, y| nearest((x.2, x.3), (y.2, y.3))),
        CardList::Chosen => {}
    }
    if options.list != CardList::Chosen {
        rows.truncate(usize::try_from(options.rows).unwrap_or(0));
    }
    Ok(Some(BudgetCard {
        budget: budget.id,
        name: budget.name.clone(),
        year: month.0,
        held,
        summary: summary(&groups, &months)?,
        percent,
        pace,
        rows: rows
            .into_iter()
            .map(|(category, r, b, a)| {
                let left = minus(b, a)?;
                Ok(CardRow {
                    category,
                    prefix: r.prefix.clone(),
                    name: r.name.clone(),
                    percent: card_percent(b, a)?,
                    amount: dollars(left.checked_abs().ok_or(Error::Overflow("budget"))?)?,
                    over: is_past(b, a)?,
                })
            })
            .collect::<Result<_>>()?,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Budgeted, used, past, beyond; the end never moves.
    fn parts_of(budget: i64, actual: i64) -> (bool, u32, u32, bool) {
        let b = bar(budget, actual).unwrap();
        assert_eq!(b.end, 666);
        (b.budgeted, b.used, b.past, b.beyond)
    }

    #[test]
    fn every_bars_budget_ends_at_the_same_place() {
        // Under: only the part spent, whatever the dollar amounts.
        assert_eq!(parts_of(10000, 5000), (true, 333, 0, false));
        assert_eq!(parts_of(1_000_000, 500_000), (true, 333, 0, false));
        assert_eq!(parts_of(10000, 0), (true, 0, 0, false));
        assert_eq!(parts_of(10000, -500), (true, 0, 0, false));
        // On budget: exactly to the end.
        assert_eq!(parts_of(10000, 10000), (true, 666, 0, false));
    }

    #[test]
    fn what_goes_over_is_drawn_past_the_end() {
        assert_eq!(parts_of(10000, 12500), (true, 666, 166, false));
        // Half over still fits; more goes off the edge.
        assert_eq!(parts_of(10000, 15000), (true, 666, 333, false));
        assert_eq!(parts_of(10000, 15100), (true, 666, 334, true));
        assert_eq!(parts_of(1, 9_000_000_000), (true, 666, 334, true));
        // A dollar over still shows, whatever the budget.
        assert_eq!(parts_of(100_000_000, 100_000_100), (true, 666, 1, false));
    }

    #[test]
    fn what_rounds_to_no_dollars_over_is_on_budget() {
        let line = |budget, actual| {
            let mut l = Line::new(Some(CategoryId(1)), String::new(), "X".into(), 1);
            l.budget[0] = budget;
            l.actual[0] = actual;
            l
        };
        let standing = |kind, b, a| graph_row(&line(b, a), Some(kind)).unwrap().standing;
        let (expense, income) = (CategoryKind::Expense, CategoryKind::Income);
        // 50 cents rounds half-even to 0, 51 to 1.
        assert_eq!(parts_of(8700, 8750), (true, 666, 0, false));
        assert_eq!(standing(expense, 8700, 8750), Standing::Left);
        assert_eq!(standing(income, 8700, 8750), Standing::ToCome);
        assert_eq!(standing(expense, 8700, 8751), Standing::Over);
        assert_eq!(standing(income, 8700, 8751), Standing::More);
        assert!(parts_of(8700, 8751).2 > 0);
        // Also with nothing budgeted, or less.
        assert_eq!(parts_of(0, 40), (false, 0, 0, false));
        assert_eq!(standing(expense, 0, 40), Standing::Left);
        assert_eq!(standing(expense, -900, -860), Standing::Left);
        // The band says the same.
        let band = |b, a| {
            let g = Group {
                kind: expense,
                rows: vec![],
                other: None,
                total: line(b, a),
            };
            summary(&[g], &[(2026, 1)]).unwrap()
        };
        assert!(!band(8700, 8750).over);
        assert!(band(8700, 8751).over);
    }

    #[test]
    fn with_nothing_budgeted_any_actual_is_past_the_end() {
        assert_eq!(parts_of(0, 500), (false, 0, 334, false));
        assert_eq!(parts_of(0, 0), (false, 0, 0, false));
        // A negative budget: returns short of it are over, past it are not.
        assert_eq!(parts_of(-900, -700), (false, 0, 334, false));
        assert_eq!(parts_of(-900, -1000), (false, 0, 0, false));
    }

    #[test]
    fn more_income_than_budgeted_is_not_over() {
        let row = |kind, budget, actual| {
            let mut l = Line::new(None, String::new(), "X".into(), 1);
            l.budget[0] = budget;
            l.actual[0] = actual;
            graph_row(&l, kind).unwrap()
        };
        let standing = |kind, b, a| row(kind, b, a).standing;
        let income = Some(CategoryKind::Income);
        let expense = Some(CategoryKind::Expense);
        assert_eq!(standing(income, 10000, 14000), Standing::More);
        assert_eq!(standing(income, 10000, 6000), Standing::ToCome);
        assert_eq!(standing(income, 10000, 10000), Standing::ToCome);
        assert_eq!(standing(income, 0, 6000), Standing::More);
        assert_eq!(standing(expense, 10000, 14000), Standing::Over);
        assert_eq!(standing(expense, 10000, 6000), Standing::Left);
        assert_eq!(standing(expense, -900, -700), Standing::Under);
        // The total is income less expenses: more is better.
        assert_eq!(standing(None, 10000, 14000), Standing::More);
        assert_eq!(standing(None, -10000, -14000), Standing::Less);
        assert_eq!(row(income, 10000, 14000).amount, Money::from_cents(4000));
        // A total planned below zero has no bar.
        assert!(row(None, 10000, 14000).bar.is_some());
        assert_eq!(row(None, -10000, -14000).bar, None);
    }

    #[test]
    fn figures_round_each_to_whole_dollars_from_cents() {
        let f = figures(10049, 4951).unwrap();
        assert_eq!(f.budget, Money::from_cents(10000));
        assert_eq!(f.actual, Money::from_cents(5000));
        // 50.98 → 51, not 100 − 50.
        assert_eq!(f.balance, Money::from_cents(5100));
    }

    #[test]
    fn last_day_handles_february_and_december() {
        assert_eq!(last_day((2028, 2)).unwrap().to_string(), "2028-02-29");
        assert_eq!(last_day((2026, 12)).unwrap().to_string(), "2026-12-31");
    }
}
