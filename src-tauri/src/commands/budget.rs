//! Budget commands (BUD-010 … BUD-080).

use kansha_core::Clock;
use kansha_core::Money;
use kansha_core::budget::{
    self, AnnualView, Budget, BudgetCard, BudgetChoices, BudgetId, BudgetSource, CardOptions,
    CopyScope, GraphAt, GraphPeriod, GraphView,
};
use kansha_core::categories::CategoryId;
use kansha_core::persistence::budgets;
use tauri::State;

use crate::state::{AppState, CmdResult};

/// Every budget, by name (the Budget menu, BUD-020).
#[tauri::command]
pub fn budget_list(state: State<'_, AppState>) -> CmdResult<Vec<Budget>> {
    state.read(|db, _| budgets::list(db.conn()))
}

/// The years Create Budget… can take amounts from, latest first
/// (BUD-020).
#[tauri::command]
pub fn budget_source_years(state: State<'_, AppState>) -> CmdResult<Vec<i32>> {
    state.read(|db, today| budget::source_years(db.conn(), today))
}

/// The categories Create Budget… offers from `source` (BUD-020).
#[tauri::command]
pub fn budget_choices(
    state: State<'_, AppState>,
    source: BudgetSource,
) -> CmdResult<BudgetChoices> {
    state.read(|db, today| budget::choices(db.conn(), today, source))
}

/// Create Budget… (BUD-020) for `year` from `source`'s months: `spikes`
/// month by month, the rest averaged.
#[tauri::command]
pub fn budget_create(
    state: State<'_, AppState>,
    name: String,
    year: i32,
    source: BudgetSource,
    spikes: Vec<CategoryId>,
) -> CmdResult<Budget> {
    let today = state.clock().today();
    state.write(|tx| budget::create(tx, today, &name, year, source, &spikes))
}

/// Copy this budget… (BUD-040).
#[tauri::command]
pub fn budget_copy(state: State<'_, AppState>, id: BudgetId, name: String) -> CmdResult<Budget> {
    state.write(|tx| budget::copy(tx, id, &name))
}

/// A separate budget for `year` (BUD-050), with this one's categories
/// and its amounts of `from`.
#[tauri::command]
pub fn budget_copy_to_year(
    state: State<'_, AppState>,
    id: BudgetId,
    name: String,
    from: i32,
    year: i32,
) -> CmdResult<Budget> {
    state.write(|tx| budget::copy_to_year(tx, id, &name, from, year))
}

/// Edit budget name… (BUD-040).
#[tauri::command]
pub fn budget_rename(state: State<'_, AppState>, id: BudgetId, name: String) -> CmdResult<Budget> {
    state.write(|tx| budget::rename(tx, id, &name))
}

/// Delete this budget… (BUD-040); transactions are untouched.
#[tauri::command]
pub fn budget_delete(state: State<'_, AppState>, id: BudgetId) -> CmdResult<()> {
    state.write(|tx| budget::delete(tx, id))
}

/// Before Select categories to budget… saves (#115): the categories
/// it would take off that hold amounts, by path; empty asks nothing.
#[tauri::command]
pub fn budget_categories_check(
    state: State<'_, AppState>,
    id: BudgetId,
    categories: Vec<CategoryId>,
) -> CmdResult<Vec<String>> {
    state.read(|db, _| budget::losing_amounts(db.conn(), id, &categories))
}

/// Select categories to budget… (BUD-040).
#[tauri::command]
pub fn budget_categories_set(
    state: State<'_, AppState>,
    id: BudgetId,
    categories: Vec<CategoryId>,
) -> CmdResult<Budget> {
    state.write(|tx| budget::set_categories(tx, id, &categories))
}

/// Add a year (BUD-050): `copy_from`'s amounts, or none.
#[tauri::command]
pub fn budget_year_create(
    state: State<'_, AppState>,
    id: BudgetId,
    year: i32,
    copy_from: Option<i32>,
) -> CmdResult<Budget> {
    state.write(|tx| budget::create_year(tx, id, year, copy_from))
}

/// One month's budget for one category (BUD-070).
#[tauri::command]
pub fn budget_set(
    state: State<'_, AppState>,
    id: BudgetId,
    category: CategoryId,
    year: i32,
    month: u32,
    amount: Money,
) -> CmdResult<()> {
    state.write(|tx| budget::set(tx, id, category, year, month, amount))
}

/// A Budget cell's "Set <Month> budget based on average monthly values"
/// (BUD-070): the 12 whole months before it. Returns the amount set.
/// Edit > Undo puts the amount back (#115).
#[tauri::command]
pub fn budget_set_average(
    state: State<'_, AppState>,
    id: BudgetId,
    category: CategoryId,
    year: i32,
    month: u32,
) -> CmdResult<Money> {
    let today = state.clock().today();
    state.write_with_undo(|tx| {
        budget::with_undo(tx, id, year, "Set budget from average", |tx| {
            budget::set_average(tx, today, id, category, year, month)
        })
    })
}

/// A Graph View row's budget for its whole period (BUD-060).
#[tauri::command]
pub fn budget_set_period(
    state: State<'_, AppState>,
    id: BudgetId,
    category: CategoryId,
    period: GraphPeriod,
    at: Option<GraphAt>,
    amount: Money,
) -> CmdResult<()> {
    let today = state.clock().today();
    state.write(|tx| budget::set_period(tx, today, id, category, period, at, amount))
}

/// Copy a month's budget across its year (BUD-070): every category's
/// (`category` `None`, the month heading's ▾) or one row's. Edit > Undo
/// puts back every cell it overwrote (#115).
#[tauri::command]
pub fn budget_copy_month(
    state: State<'_, AppState>,
    id: BudgetId,
    year: i32,
    month: u32,
    scope: CopyScope,
    category: Option<CategoryId>,
) -> CmdResult<()> {
    state.write_with_undo(|tx| {
        budget::with_undo(tx, id, year, "Copy budget month", |tx| {
            budget::copy_month(tx, id, year, month, scope, category)
        })
    })
}

/// The Annual View of `year` (BUD-070).
#[tauri::command(async)]
pub fn budget_annual(state: State<'_, AppState>, id: BudgetId, year: i32) -> CmdResult<AnnualView> {
    let today = state.clock().today();
    state.read(|db, _| budget::annual(db.conn(), today, id, year))
}

/// The Graph View of a period (BUD-060); `at` `None` is the current one.
#[tauri::command(async)]
pub fn budget_graph(
    state: State<'_, AppState>,
    id: BudgetId,
    period: GraphPeriod,
    at: Option<GraphAt>,
) -> CmdResult<GraphView> {
    let today = state.clock().today();
    state.read(|db, _| budget::graph(db.conn(), today, id, period, at))
}

/// The Insights Budget card as `options` has it (CARD-090); `None` with
/// no budgets.
#[tauri::command]
pub fn budget_card(
    state: State<'_, AppState>,
    options: CardOptions,
) -> CmdResult<Option<BudgetCard>> {
    state.read(|db, today| budget::card(db.conn(), today, &options))
}
