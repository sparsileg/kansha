//! Budgets (BUD-010 … BUD-080): named budgets of income and expense
//! categories, one amount per category and month of each year a budget
//! holds. Stored by [`crate::persistence::budgets`]; actuals come from
//! the ledger (BUD-030) and every figure the budget view shows is worked
//! out here (BUD-040 … BUD-070).

mod period;
mod service;
mod view;

pub use period::{GraphAt, GraphPeriod};
pub(crate) use period::{Ym, add_months};
pub use service::{
    choices, copy, copy_month, copy_to_year, create, create_year, delete, losing_amounts, rename,
    set, set_average, set_categories, set_period, source_years, with_undo,
};
pub use view::{
    AnnualGroup, AnnualRow, AnnualView, Bar, BudgetCard, BudgetFigures, CardList, CardOptions,
    CardPace, CardPeriod, CardRow, GraphGroup, GraphRow, GraphView, MonthColumn, Standing, Summary,
    annual, card, graph,
};
pub(crate) use view::{Group, Line, build, chosen, first_day, last_day, minus, plus};

use serde::{Deserialize, Serialize};

use crate::categories::CategoryId;
use crate::date::Date;
use crate::money::Money;
use crate::text_enum::text_enum;

/// Row ID of a budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(transparent)]
pub struct BudgetId(pub i64);

/// A budget: its name, categories, and years (BUD-010).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Budget {
    pub id: BudgetId,
    /// Unique, any case.
    pub name: String,
    /// Income and expense categories at any level, by ID.
    pub categories: Vec<CategoryId>,
    /// The years it holds, oldest first.
    pub years: Vec<i32>,
}

/// The 12 months a new budget's amounts come from (BUD-020).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BudgetSource {
    /// The 12 whole months before this one.
    Recent,
    /// A calendar year. One that isn't over averages its finished
    /// months.
    Year { year: i32 },
}

/// One category Create Budget… offers (BUD-020), in whole dollars and
/// its usual sign.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BudgetChoice {
    pub category: CategoryId,
    /// Each month's budget when averaged.
    pub average: Money,
    /// The month furthest from zero, and which one (1 to 12).
    pub largest: Money,
    pub largest_month: u32,
    /// Budgeted month by month the last time a budget was created.
    pub spike: bool,
}

/// What Create Budget… shows for a [`BudgetSource`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BudgetChoices {
    /// The first and last day averaged.
    pub from: Date,
    pub to: Date,
    /// Largest month first.
    pub rows: Vec<BudgetChoice>,
}

/// One month's budget for one category. Zero is not stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BudgetCell {
    pub year: i32,
    pub month: u32,
    pub category: CategoryId,
    /// Signed: a refund category may have a negative budget.
    pub amount: Money,
}

/// A budget with every amount: what its audit entries record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetRecord {
    pub budget: Budget,
    pub cells: Vec<BudgetCell>,
}

text_enum! {
    /// Which months a month's budget is copied to (BUD-070), in its year.
    pub enum CopyScope {
        Future = "future",
        Past = "past",
        All = "all",
    }
}
