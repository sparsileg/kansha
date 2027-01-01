//! Budget vs. Actual (BUD-090): a budget's lines, as the Annual View has
//! them, over whole months: budget, actual, difference (Budget − Actual),
//! and percent of budget, by month, quarter, year, or in total.

use rusqlite::Connection;

use super::tree::{column, detail, group};
use super::{
    Column, ColumnKind, DatePreset, Drill, Interval, Report, ReportSettings, ResolvedRange, Row,
    RowKind, period_label, periods,
};
use crate::budget::{
    Budget, Group, Line, Ym, add_months, build as budget_lines, chosen, first_day, last_day, minus,
    plus,
};
use crate::categories::CategoryKind;
use crate::date::Date;
use crate::error::{Error, Result};
use crate::money::{Money, mul_div};

const BUDGET: &str = "budget";
const ACTUAL: &str = "actual";
const DIFFERENCE: &str = "difference";
const PERCENT: &str = "percent";
const PROJECTED: &str = "projected";
const PROJECTED_DIFFERENCE: &str = "projected_difference";

/// The figures a user can hide; each is shown once per period.
pub(super) fn columns() -> Vec<Column> {
    vec![
        column(BUDGET, "Budget", ColumnKind::Money),
        column(ACTUAL, "Actual", ColumnKind::Money),
        column(DIFFERENCE, "Difference", ColumnKind::Money),
        column(PERCENT, "% of budget", ColumnKind::Percent),
        column(PROJECTED, "Projected year end", ColumnKind::Money),
        column(
            PROJECTED_DIFFERENCE,
            "Projected difference",
            ColumnKind::Money,
        ),
    ]
}

/// What one report column shows of a line.
#[derive(Clone, Copy)]
enum Figure {
    Budget,
    Actual,
    Difference,
    Percent,
    /// Actual before month `now`, and budget from it on.
    Projected(usize),
    ProjectedDifference(usize),
}

struct Col {
    figure: Figure,
    /// Months `first..end` of the report.
    first: usize,
    end: usize,
    /// The budget holds every year these months are in.
    held: bool,
}

/// Budget and actual over months `first..end`.
fn sums(l: &Line, first: usize, end: usize) -> Result<(i64, i64)> {
    let mut b = 0;
    let mut a = 0;
    for i in first..end.min(l.budget.len()) {
        b = plus(b, l.budget[i])?;
        a = plus(a, l.actual[i])?;
    }
    Ok((b, a))
}

/// "84.21": `actual` as a percent of `budget`, half-even; empty when
/// nothing (or a refund) is budgeted.
fn percent(budget: i64, actual: i64) -> Result<String> {
    if budget <= 0 {
        return Ok(String::new());
    }
    // Two decimals, as Money writes cents.
    Ok(Money::from_cents(mul_div(actual, 10_000, budget)?).to_string())
}

fn projected(l: &Line, now: usize) -> Result<i64> {
    let (_, spent) = sums(l, 0, now)?;
    let (ahead, _) = sums(l, now, l.budget.len())?;
    plus(spent, ahead)
}

fn cells(l: &Line, cols: &[Col], percents: bool) -> Result<Vec<String>> {
    let money = |c: i64| Money::from_cents(c).to_string();
    cols.iter()
        .map(|c| {
            let (b, a) = sums(l, c.first, c.end)?;
            Ok(match c.figure {
                Figure::Actual => money(a),
                // A year the budget does not hold has no budget, which
                // is not the same as a budget of 0.
                _ if !c.held => String::new(),
                Figure::Budget => money(b),
                Figure::Difference => money(minus(b, a)?),
                Figure::Percent if percents => percent(b, a)?,
                Figure::Percent => String::new(),
                Figure::Projected(now) => money(projected(l, now)?),
                Figure::ProjectedDifference(now) => money(minus(b, projected(l, now)?)?),
            })
        })
        .collect()
}

/// How far a line is over budget in the months the budget holds: above
/// 0 is over.
fn over(l: &Line, held: &[bool]) -> Result<i64> {
    let mut by = 0;
    for (i, _) in held.iter().enumerate().filter(|(_, h)| **h) {
        by = plus(by, minus(l.actual[i], l.budget[i])?)?;
    }
    Ok(by)
}

/// The rows as asked: only those over budget, worst first. For income
/// the worst is the furthest short of its budget.
fn arrange(
    rows: Vec<Line>,
    kind: CategoryKind,
    settings: &ReportSettings,
    held: &[bool],
) -> Result<Vec<Line>> {
    let mut keyed = rows
        .into_iter()
        .map(|l| Ok((over(&l, held)?, l)))
        .collect::<Result<Vec<_>>>()?;
    if settings.only_over {
        keyed.retain(|(by, _)| *by > 0);
    }
    if settings.by_difference {
        // Stable: ties stay in name order.
        match kind {
            CategoryKind::Income => keyed.sort_by_key(|(by, _)| *by),
            _ => keyed.sort_by_key(|(by, _)| std::cmp::Reverse(*by)),
        }
    }
    Ok(keyed.into_iter().map(|(_, l)| l).collect())
}

fn row(l: &Line, cols: &[Col]) -> Result<Row> {
    let drill = Some(Drill::Budget {
        categories: l.counted.clone(),
    });
    let label = format!("{}{}", l.prefix, l.name);
    let cells = cells(l, cols, true)?;
    if l.children.is_empty() {
        return Ok(detail(label, cells, drill));
    }
    let children = l
        .children
        .iter()
        .map(|c| row(c, cols))
        .collect::<Result<_>>()?;
    let mut r = group(RowKind::Group, label, children);
    r.cells = cells;
    r.drill = drill;
    Ok(r)
}

fn section(g: Group, settings: &ReportSettings, cols: &[Col], held: &[bool]) -> Result<Row> {
    let mut rows = arrange(g.rows, g.kind, settings, held)?;
    if let Some(mut other) = g.other {
        other.children = arrange(other.children, g.kind, settings, held)?;
        if settings.only_over {
            // Its figures cover the categories listed under it.
            let mut kept = Line::new(None, other.prefix, other.name, held.len());
            for c in &other.children {
                kept.add(c)?;
                kept.counted.extend(&c.counted);
            }
            kept.children = other.children;
            other = kept;
        }
        if !other.children.is_empty() {
            rows.push(other);
        }
    }
    let total = if settings.only_over {
        let mut t = Line::new(
            None,
            String::new(),
            "Expenses over budget".into(),
            held.len(),
        );
        for r in &rows {
            t.add(r)?;
        }
        t
    } else {
        g.total
    };
    let children = rows.iter().map(|r| row(r, cols)).collect::<Result<_>>()?;
    let mut out = group(RowKind::Section, total.name.clone(), children);
    out.cells = cells(&total, cols, true)?;
    Ok(out)
}

/// The months the report covers: whole months only. All dates is every
/// year the budget holds, through this one; the last 12 months end with
/// this month.
fn months_of(
    budget: Option<&Budget>,
    settings: &ReportSettings,
    range: &ResolvedRange,
    now: Ym,
) -> Vec<Ym> {
    let (from, to) = if settings.range.preset == DatePreset::AllDates {
        let first = budget.and_then(|b| b.years.first()).copied();
        ((first.map_or(now.0, |y| y.min(now.0)), 1), (now.0, 12))
    } else if settings.range.preset == DatePreset::Last12Months {
        (add_months(now, -11), now)
    } else {
        let to = (range.to.year(), range.to.month());
        (range.from.map_or(to, |f| (f.year(), f.month())), to)
    };
    let mut out = Vec::new();
    let mut m = from;
    while m <= to {
        out.push(m);
        m = add_months(m, 1);
    }
    out
}

fn interval_of(i: Interval) -> Interval {
    match i {
        Interval::None | Interval::Month | Interval::Quarter | Interval::Year => i,
        Interval::Week | Interval::TwoWeeks | Interval::HalfMonth => Interval::Month,
        Interval::HalfYear => Interval::Quarter,
    }
}

fn note(budget: &Budget, months: &[Ym], this_year: i32) -> String {
    let mut out = format!("Budget: {}.", budget.name);
    let mut years: Vec<i32> = months.iter().map(|m| m.0).collect();
    years.dedup();
    let missing: Vec<String> = years
        .iter()
        .filter(|y| !budget.years.contains(y))
        .map(i32::to_string)
        .collect();
    if !missing.is_empty() {
        out.push_str(&format!(" It has no amounts for {}.", missing.join(", ")));
    }
    if years
        .iter()
        .any(|y| *y < this_year && budget.years.contains(y))
    {
        out.push_str(
            " Past years show the amounts and categories the budget has now, \
             with any change made since.",
        );
    }
    out
}

pub(super) fn build(
    conn: &Connection,
    settings: &ReportSettings,
    range: ResolvedRange,
    today: Date,
) -> Result<Report> {
    let now: Ym = (today.year(), today.month());
    let budget = chosen(conn, settings.budget)?;
    let months = months_of(budget.as_ref(), settings, &range, now);
    let (Some(first), Some(last)) = (months.first(), months.last()) else {
        return Err(Error::Invalid("the report covers no months".into()));
    };
    let (from, to) = (first_day(*first)?, last_day(*last)?);
    let mut report = Report {
        kind: settings.kind,
        title: settings.title.clone(),
        note: String::new(),
        from: Some(from),
        to,
        as_of: false,
        cents: true,
        columns: Vec::new(),
        rows: Vec::new(),
        chart: None,
        totals_on_heading: false,
        compact: false,
    };
    let Some(budget) = budget else {
        report.note = "No budget yet. Create one: Budget ▸ Create Budget…".into();
        return Ok(report);
    };
    report.note = note(&budget, &months, now.0);

    let held: Vec<bool> = months.iter().map(|m| budget.years.contains(&m.0)).collect();
    let at = |m: Ym| months.iter().position(|x| *x == m).unwrap_or(0);
    let shown = |id: &str| !settings.hidden_columns.iter().any(|h| h == id);
    let interval = interval_of(settings.interval);

    // One set of figures per period, then the whole range.
    let split = periods(from, to, interval)?;
    let mut spans: Vec<(String, Date, Date)> = split
        .iter()
        .map(|(f, t)| (period_label(*f, interval), *f, *t))
        .collect();
    if spans.len() > 1 {
        spans.push(("Total".into(), from, to));
    }
    let mut cols: Vec<Col> = Vec::new();
    let mut add = |id: String, label: String, kind: ColumnKind, dates: Option<(Date, Date)>, c| {
        report.columns.push(Column {
            id,
            label,
            kind,
            from: dates.map(|d| d.0),
            to: dates.map(|d| d.1),
        });
        cols.push(c);
    };
    for (n, (period, f, t)) in spans.iter().enumerate() {
        let (first, end) = (at((f.year(), f.month())), at((t.year(), t.month())) + 1);
        let so_far = months[first..end].contains(&now);
        for (id, name, kind, figure) in [
            (BUDGET, "Budget", ColumnKind::Money, Figure::Budget),
            (ACTUAL, "Actual", ColumnKind::Money, Figure::Actual),
            (
                DIFFERENCE,
                "Difference",
                ColumnKind::Money,
                Figure::Difference,
            ),
            (PERCENT, "% of budget", ColumnKind::Percent, Figure::Percent),
        ] {
            if !shown(id) {
                continue;
            }
            let label = match (period.is_empty(), so_far) {
                (true, true) if id == ACTUAL => format!("{name} so far"),
                (true, _) => name.to_string(),
                (false, true) => format!("{period} so far: {name}"),
                (false, false) => format!("{period}: {name}"),
            };
            add(
                format!("p{n}_{id}"),
                label,
                kind,
                Some((*f, *t)),
                Col {
                    figure,
                    first,
                    end,
                    held: held[first..end].iter().all(|h| *h),
                },
            );
        }
    }
    // The projection needs the whole of this year, and no other.
    if *first == (now.0, 1) && *last == (now.0, 12) && held[0] {
        let n = at(now);
        for (id, label, figure) in [
            (PROJECTED, "Projected year end", Figure::Projected(n)),
            (
                PROJECTED_DIFFERENCE,
                "Projected difference",
                Figure::ProjectedDifference(n),
            ),
        ] {
            if shown(id) {
                let c = Col {
                    figure,
                    first: 0,
                    end: months.len(),
                    held: true,
                };
                add(id.into(), label.into(), ColumnKind::Money, None, c);
            }
        }
    }

    let (groups, total) = budget_lines(conn, &budget, &months)?;
    for g in groups {
        // Income is never "over budget".
        if settings.only_over && g.kind == CategoryKind::Income {
            continue;
        }
        let s = section(g, settings, &cols, &held)?;
        if !(settings.only_over && s.children.is_empty()) {
            report.rows.push(s);
        }
    }
    if settings.only_over {
        if report.rows.is_empty() {
            report.note.push_str(" Nothing is over budget.");
        }
    } else {
        // A percent of Income − Expenses says nothing.
        report.rows.push(Row {
            kind: RowKind::Total,
            label: total.name.clone(),
            cells: cells(&total, &cols, false)?,
            drill: None,
            children: Vec::new(),
        });
    }
    Ok(report)
}
