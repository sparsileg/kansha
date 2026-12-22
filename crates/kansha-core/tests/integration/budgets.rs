//! Budgets: creating one from the last 12 months, the Annual and Graph
//! figures, the amount edits, years, and category merge and delete
//! (BUD-010 … BUD-080).

use kansha_core::accounts::AccountType;
use kansha_core::budget::{
    self, Bar, BudgetCell, BudgetId, BudgetStart, CardList, CardOptions, CardPeriod, CopyScope,
    GraphAt, GraphPeriod, Standing,
};
use kansha_core::categories::{CategoryId, CategoryKind, SystemCategory};
use kansha_core::persistence::{budgets, categories};
use kansha_core::reports::{self, DatePreset, DateRange, Interval, ReportKind, ReportSettings};
use kansha_core::testkit::Book;
use kansha_core::{Clock, Money};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

struct Fx {
    book: Book,
    food: CategoryId,
    car: CategoryId,
    gas: CategoryId,
    insurance: CategoryId,
    fun: CategoryId,
    returns: CategoryId,
    salary: CategoryId,
    gift: CategoryId,
}

/// Today 2026-10-13. Food 1,230 and Salary 60,000 in late 2025; Old
/// only in June 2025, before the last 12 months; this year's spending, a
/// transfer, an Opening Balance, and Balance Adjustments, which are
/// left out.
fn fx() -> Fx {
    let mut book = Book::new(date("2026-10-13")).unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    let sav = book.account("Savings", AccountType::Savings).unwrap();
    book.opening_balance(chk, date("2025-01-01"), m("10000"))
        .unwrap();
    let food = book.category("Food", CategoryKind::Expense).unwrap();
    let gas = book.category("Car:Gas", CategoryKind::Expense).unwrap();
    let insurance = book
        .category("Car:Insurance", CategoryKind::Expense)
        .unwrap();
    let car = book.find_category("Car").unwrap().unwrap();
    let fun = book.category("Fun", CategoryKind::Expense).unwrap();
    let old = book.category("Old", CategoryKind::Expense).unwrap();
    let returns = book.category("Returns", CategoryKind::Expense).unwrap();
    let salary = book.category("Salary", CategoryKind::Income).unwrap();
    let gift = book.category("Gift", CategoryKind::Income).unwrap();
    let adjust = categories::system(book.conn(), SystemCategory::BalanceAdjustment)
        .unwrap()
        .id;
    for (d, amt, c) in [
        ("2025-12-20", "-60", adjust),
        ("2026-10-09", "-12", adjust),
        ("2025-06-01", "-500", old),
        ("2025-11-01", "60000", salary),
        ("2025-12-10", "-1230", food),
        ("2026-01-05", "-100", food),
        ("2026-03-01", "-300", insurance),
        ("2026-09-15", "200", gift),
        ("2026-10-01", "5000", salary),
        ("2026-10-02", "-80", food),
        ("2026-10-05", "-40", gas),
        ("2026-10-06", "-10", car),
        ("2026-10-07", "-25", fun),
        ("2026-10-08", "7", returns),
    ] {
        book.entry(chk, date(d))
            .amount(m(amt))
            .category(c)
            .save()
            .unwrap();
    }
    book.entry(chk, date("2026-10-03"))
        .amount(m("-1000"))
        .transfer(sav)
        .save()
        .unwrap();
    Fx {
        book,
        food,
        car,
        gas,
        insurance,
        fun,
        returns,
        salary,
        gift,
    }
}

fn create(fx: &mut Fx, name: &str) -> BudgetId {
    let today = fx.book.clock().today();
    fx.book
        .write(|tx| budget::create(tx, today, name, today.year(), BudgetStart::Average))
        .unwrap()
        .id
}

fn amount(fx: &Fx, id: BudgetId, c: CategoryId, year: i32, month: u32) -> Money {
    budgets::cells(fx.book.conn(), id, Some((year, year)))
        .unwrap()
        .into_iter()
        .find(|x| x.category == c && x.month == month)
        .map_or(Money::ZERO, |x| x.amount)
}

fn set(book: &mut Book, id: BudgetId, c: CategoryId, year: i32, month: u32, v: &str) {
    book.write(|tx| budget::set(tx, id, c, year, month, m(v)))
        .unwrap();
}

/// Food, Car, Car:Insurance, Returns, and Salary budgeted; Food 102 and
/// Car:Insurance 0 every month (fixed here, not from Create Budget's
/// average); Car's own October budget 100, Returns' −9.
fn annual_fx() -> (Fx, BudgetId) {
    let mut fx = fx();
    let id = create(&mut fx, "Household");
    let cats = [fx.food, fx.car, fx.insurance, fx.returns, fx.salary];
    fx.book
        .write(|tx| budget::set_categories(tx, id, &cats))
        .unwrap();
    for month in 1..=12 {
        set(&mut fx.book, id, fx.food, 2026, month, "102");
        set(&mut fx.book, id, fx.insurance, 2026, month, "0");
    }
    set(&mut fx.book, id, fx.car, 2026, 10, "100");
    set(&mut fx.book, id, fx.returns, 2026, 10, "-9");
    (fx, id)
}

#[test]
fn create_takes_last_12_months_categories_at_their_monthly_average() {
    let mut fx = fx();
    let id = create(&mut fx, "Household");
    let b = budgets::get(fx.book.conn(), id).unwrap();
    assert_eq!(b.years, vec![2026]);
    let mut want = vec![
        fx.food,
        fx.gas,
        fx.insurance,
        fx.car,
        fx.fun,
        fx.returns,
        fx.salary,
        fx.gift,
    ];
    want.sort();
    assert_eq!(
        b.categories, want,
        "Old is too old; equity and Balance Adjustment left out"
    );
    // Averaged over October 2025 … September 2026, the 12 whole months
    // before this one: Food (1,230 + 100) ÷ 12 = 110.83 → 111; Salary
    // 60,000 ÷ 12 = 5,000 (October's 5,000 is this month); Insurance
    // 300 ÷ 12 = 25; Gift 200 ÷ 12 = 16.67 → 17; Gas only this month, 0.
    for month in 1..=12 {
        assert_eq!(amount(&fx, id, fx.food, 2026, month), m("111"));
        assert_eq!(amount(&fx, id, fx.salary, 2026, month), m("5000"));
        assert_eq!(amount(&fx, id, fx.insurance, 2026, month), m("25"));
        assert_eq!(amount(&fx, id, fx.gift, 2026, month), m("17"));
        assert_eq!(amount(&fx, id, fx.gas, 2026, month), Money::ZERO);
    }
}

#[test]
fn a_cells_average_is_the_12_whole_months_before_it_never_ahead_of_today() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let mut avg = |c: CategoryId, month: u32| {
        fx.book
            .write(|tx| budget::set_average(tx, today, id, c, 2026, month))
            .unwrap()
    };
    // January: 2025 only, 1,230 ÷ 12 = 102.50 → 102 (half-even).
    assert_eq!(avg(fx.food, 1), m("102"));
    // March: March 2025 … February 2026, 1,330 ÷ 12 → 111.
    assert_eq!(avg(fx.food, 3), m("111"));
    // April: Insurance's March 300 ÷ 12 = 25.
    assert_eq!(avg(fx.insurance, 4), m("25"));
    // December is ahead of today: the window stops at September, so
    // October's Salary and Car spending are not in it.
    assert_eq!(avg(fx.salary, 12), m("5000"));
    assert_eq!(avg(fx.car, 12), Money::ZERO);
    assert_eq!(amount(&fx, id, fx.food, 2026, 1), m("102"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 3), m("111"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 2), m("102"), "one cell only");
    assert_eq!(amount(&fx, id, fx.insurance, 2026, 4), m("25"));
    assert_eq!(amount(&fx, id, fx.salary, 2026, 12), m("5000"));
    // A category the budget does not hold is refused.
    let gas = fx.gas;
    assert!(
        fx.book
            .write(|tx| budget::set_average(tx, today, id, gas, 2026, 5))
            .is_err()
    );
}

#[test]
fn names_are_unique_in_any_case() {
    let mut fx = fx();
    create(&mut fx, "Household");
    let today = fx.book.clock().today();
    let err = fx
        .book
        .write(|tx| budget::create(tx, today, "household", today.year(), BudgetStart::Average))
        .unwrap_err();
    assert!(err.to_string().contains("already exists"), "{err}");
    let err = fx
        .book
        .write(|tx| budget::create(tx, today, "  ", today.year(), BudgetStart::Average))
        .unwrap_err();
    assert!(err.to_string().contains("needs a name"), "{err}");
}

#[test]
fn annual_view_rolls_up_unbudgeted_subcategories_and_totals_the_groups() {
    let (fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let v = budget::annual(fx.book.conn(), today, id, 2026).unwrap();
    assert!(v.held);
    assert_eq!(v.current, Some(10));
    assert_eq!(v.to_date, 10);

    let exp = &v.groups[0];
    assert_eq!(exp.kind, CategoryKind::Expense);
    assert_eq!(exp.total.name, "Expenses");
    let names: Vec<String> = exp
        .rows
        .iter()
        .map(|r| format!("{}{}", r.prefix, r.name))
        .collect();
    assert_eq!(names, ["Car", "Car: Insurance", "Food", "Returns"]);
    assert_eq!(exp.rows[1].prefix, "Car: ");
    assert_eq!(exp.rows[1].name, "Insurance");

    // Car takes in Car:Gas (not budgeted); Car:Insurance has its own row.
    let car = &exp.rows[0].months[9];
    assert_eq!(
        (car.budget, car.actual, car.balance),
        (m("100"), m("50"), m("50"))
    );
    assert_eq!(exp.rows[1].months[2].actual, m("300"));
    let mut counted = exp.rows[0].counted.clone();
    counted.sort();
    let mut want = vec![fx.car, fx.gas];
    want.sort();
    assert_eq!(counted, want, "Car counts Gas, not Insurance");
    assert_eq!(v.columns[1].long, "February");
    assert_eq!(v.columns[1].to, date("2026-02-28"));
    let food = &exp.rows[2];
    assert_eq!(food.months[0].actual, m("100"));
    assert_eq!(food.months[9].balance, m("22"));
    assert_eq!(food.entered[9], m("102"));
    // A refund lowers spending: −7 against a −9 budget.
    assert_eq!(exp.rows[3].months[9].actual, m("-7"));
    assert_eq!(exp.rows[3].months[9].balance, m("-2"));

    // Fun is not budgeted: Everything Else, listed under it. Balance
    // Adjustment, not budgeted, counts nowhere.
    let other = exp.other.as_ref().unwrap();
    assert_eq!(other.months[9].actual, m("25"));
    assert_eq!(other.children.len(), 1);
    assert_eq!(other.children[0].category, Some(fx.fun));

    // Expenses: budget 102 × 12 + 100 − 9; actual 100 + 300 + 80 + 50
    // − 7 + 25.
    assert_eq!(exp.total.year.budget, m("1315"));
    assert_eq!(exp.total.year.actual, m("548"));
    assert_eq!(exp.total.to_date.budget, m("1111"));
    assert_eq!(v.summary.range, "Jan 2026 - Dec 2026");
    assert_eq!(v.summary.spending, m("548"));
    assert_eq!(v.summary.budget, m("1315"));
    assert_eq!(v.summary.amount, m("767"));
    assert!(!v.summary.over);

    let inc = &v.groups[1];
    assert_eq!(inc.kind, CategoryKind::Income);
    assert_eq!(inc.rows[0].months[9].actual, m("5000"));
    assert_eq!(inc.other.as_ref().unwrap().months[8].actual, m("200"));
    assert_eq!(inc.total.year.actual, m("5200"));
    // Total: Income − Expenses. The transfer and Opening Balance count
    // nowhere.
    assert_eq!(v.total.year.budget, m("58685"));
    assert_eq!(v.total.year.actual, m("4652"));
}

#[test]
fn annual_view_of_a_year_not_held_asks_and_budgets_zero() {
    let (fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let v = budget::annual(fx.book.conn(), today, id, 2027).unwrap();
    assert!(!v.held);
    assert_eq!(v.current, None);
    assert_eq!(v.to_date, 0);
    assert_eq!(v.groups[0].total.year.budget, Money::ZERO);
    let past = budget::annual(fx.book.conn(), today, id, 2025).unwrap();
    assert_eq!(past.to_date, 12);
    assert_eq!(past.groups[0].rows[2].year.actual, m("1230"));
}

#[test]
fn graph_rows_say_left_over_or_under_with_their_bars() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    set(&mut fx.book, id, fx.insurance, 2026, 3, "250");
    let v = budget::graph(fx.book.conn(), today, id, GraphPeriod::Monthly, None).unwrap();
    assert_eq!(v.title, "October 2026");
    assert_eq!(
        v.prev,
        Some(GraphAt {
            year: 2026,
            index: 9
        })
    );
    assert!(v.editable && v.missing_year.is_none());
    let exp = &v.groups[0];
    let car = &exp.rows[0];
    assert_eq!(car.standing, Standing::Left);
    assert_eq!(car.amount, m("50"));
    assert_eq!(
        car.bar,
        Some(Bar {
            fill: 500,
            split: None
        })
    );
    let food = &exp.rows[2];
    assert_eq!(
        food.bar,
        Some(Bar {
            fill: 784,
            split: None
        })
    );
    let returns = &exp.rows[3];
    assert_eq!(
        (returns.standing, returns.amount),
        (Standing::Under, m("2"))
    );
    assert_eq!(returns.bar, None);

    let march = budget::graph(
        fx.book.conn(),
        today,
        id,
        GraphPeriod::Monthly,
        Some(GraphAt {
            year: 2026,
            index: 3,
        }),
    )
    .unwrap();
    let ins = &march.groups[0].rows[1];
    assert_eq!((ins.standing, ins.amount), (Standing::Over, m("50")));
    assert_eq!(
        ins.bar,
        Some(Bar {
            fill: 1000,
            split: Some(833)
        })
    );
}

#[test]
fn a_period_in_a_year_not_held_asks_except_the_last_months() {
    let (fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let next = budget::graph(
        fx.book.conn(),
        today,
        id,
        GraphPeriod::Monthly,
        Some(GraphAt {
            year: 2027,
            index: 1,
        }),
    )
    .unwrap();
    assert_eq!(next.missing_year, Some(2027));
    assert!(!next.editable);
    let feb = date("2026-02-10");
    let l3 = budget::graph(fx.book.conn(), feb, id, GraphPeriod::Last3Months, None).unwrap();
    assert_eq!(l3.summary.range, "Nov 2025 - Jan 2026");
    assert_eq!(l3.missing_year, None);
    assert!(!l3.editable);
    // 2025 counts as 0; January 2026's Food budget is 102.
    assert_eq!(l3.groups[0].rows[2].figures.budget, m("102"));
    assert_eq!(l3.groups[0].rows[2].figures.actual, m("1330"));
}

#[test]
fn a_periods_budget_spreads_over_its_months() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    fx.book
        .write(|tx| {
            budget::set_period(
                tx,
                today,
                id,
                fx.food,
                GraphPeriod::Quarterly,
                None,
                m("100"),
            )
        })
        .unwrap();
    assert_eq!(amount(&fx, id, fx.food, 2026, 10), m("33"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 11), m("33"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 12), m("34"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 9), m("102"));
    let err = fx
        .book
        .write(|tx| {
            budget::set_period(
                tx,
                today,
                id,
                fx.food,
                GraphPeriod::Yearly,
                Some(GraphAt {
                    year: 2027,
                    index: 1,
                }),
                m("100"),
            )
        })
        .unwrap_err();
    assert!(err.to_string().contains("2027"), "{err}");
    // A category not in the budget can't be given one.
    let err = fx
        .book
        .write(|tx| budget::set(tx, id, fx.fun, 2026, 1, m("5")))
        .unwrap_err();
    assert!(err.to_string().contains("not in the budget"), "{err}");
}

#[test]
fn a_months_budget_copies_forward_back_or_across() {
    let (mut fx, id) = annual_fx();
    set(&mut fx.book, id, fx.food, 2026, 3, "50");
    fx.book
        .write(|tx| budget::copy_month(tx, id, 2026, 3, CopyScope::Future, Some(fx.food)))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.food, 2026, 2), m("102"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 12), m("50"));
    assert_eq!(amount(&fx, id, fx.car, 2026, 10), m("100"), "one row only");
    fx.book
        .write(|tx| budget::copy_month(tx, id, 2026, 3, CopyScope::Past, None))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.food, 2026, 1), m("50"));
    fx.book
        .write(|tx| budget::copy_month(tx, id, 2026, 3, CopyScope::All, None))
        .unwrap();
    // Car's March budget is 0, so its October one goes.
    assert_eq!(amount(&fx, id, fx.car, 2026, 10), Money::ZERO);
}

#[test]
fn a_new_year_copies_amounts_or_only_categories() {
    let (mut fx, id) = annual_fx();
    fx.book
        .write(|tx| budget::create_year(tx, id, 2027, Some(2026)))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.food, 2027, 1), m("102"));
    assert_eq!(amount(&fx, id, fx.car, 2027, 10), m("100"));
    fx.book
        .write(|tx| budget::create_year(tx, id, 2028, None))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.food, 2028, 1), Money::ZERO);
    let b = budgets::get(fx.book.conn(), id).unwrap();
    assert_eq!(b.years, vec![2026, 2027, 2028]);
    let err = fx
        .book
        .write(|tx| budget::create_year(tx, id, 2027, None))
        .unwrap_err();
    assert!(err.to_string().contains("already holds"), "{err}");
}

#[test]
fn copy_rename_and_delete() {
    let (mut fx, id) = annual_fx();
    let copy = fx.book.write(|tx| budget::copy(tx, id, "Lean")).unwrap();
    assert_eq!(amount(&fx, copy.id, fx.car, 2026, 10), m("100"));
    let err = fx
        .book
        .write(|tx| budget::rename(tx, copy.id, "HOUSEHOLD"))
        .unwrap_err();
    assert!(err.to_string().contains("already exists"), "{err}");
    fx.book
        .write(|tx| budget::rename(tx, copy.id, "Leaner"))
        .unwrap();
    fx.book.write(|tx| budget::delete(tx, id)).unwrap();
    let names: Vec<String> = budgets::list(fx.book.conn())
        .unwrap()
        .into_iter()
        .map(|b| b.name)
        .collect();
    assert_eq!(names, ["Leaner"]);
    assert!(
        kansha_core::persistence::reports::first_txn_date(fx.book.conn())
            .unwrap()
            .is_some(),
        "transactions untouched"
    );
}

#[test]
fn removing_a_category_from_the_budget_drops_its_amounts() {
    let (mut fx, id) = annual_fx();
    let cats = [fx.food, fx.salary];
    fx.book
        .write(|tx| budget::set_categories(tx, id, &cats))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.car, 2026, 10), Money::ZERO);
    let cats = [fx.food, fx.salary, fx.car];
    fx.book
        .write(|tx| budget::set_categories(tx, id, &cats))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.car, 2026, 10), Money::ZERO);
}

#[test]
fn merging_categories_adds_their_budgets_and_deleting_removes_them() {
    let (mut fx, id) = annual_fx();
    // Car:Insurance (Mar 0, else 0) into Food (102 a month): Food gains
    // Insurance's 250.
    set(&mut fx.book, id, fx.insurance, 2026, 3, "250");
    let (ins, food) = (fx.insurance, fx.food);
    fx.book
        .write(|tx| categories::merge(tx, ins, food))
        .unwrap();
    assert_eq!(amount(&fx, id, fx.food, 2026, 3), m("352"));
    assert_eq!(amount(&fx, id, fx.food, 2026, 4), m("102"));
    let b = budgets::get(fx.book.conn(), id).unwrap();
    assert!(!b.categories.contains(&ins));

    let spare = fx.book.category("Spare", CategoryKind::Expense).unwrap();
    let mut cats = b.categories.clone();
    cats.push(spare);
    fx.book
        .write(|tx| budget::set_categories(tx, id, &cats))
        .unwrap();
    set(&mut fx.book, id, spare, 2026, 5, "10");
    fx.book.write(|tx| categories::delete(tx, spare)).unwrap();
    let b = budgets::get(fx.book.conn(), id).unwrap();
    assert!(!b.categories.contains(&spare));
}

#[test]
fn every_change_is_audited_with_the_cells_that_changed() {
    let (mut fx, id) = annual_fx();
    let n = |fx: &Fx| -> i64 {
        fx.book
            .conn()
            .query_row(
                "SELECT count(*) FROM audit_log WHERE entity = 'budget' AND entity_id = ?1",
                [id.0],
                |r| r.get(0),
            )
            .unwrap()
    };
    let before = n(&fx);
    set(&mut fx.book, id, fx.food, 2026, 1, "102");
    assert_eq!(n(&fx), before, "no change, no entry");
    set(&mut fx.book, id, fx.food, 2026, 1, "90");
    assert_eq!(n(&fx), before + 1);
    let (b, a): (String, String) = fx
        .book
        .conn()
        .query_row(
            "SELECT before_json, after_json FROM audit_log WHERE entity = 'budget'
             ORDER BY id DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    let b: Vec<BudgetCell> = serde_json::from_str(&b).unwrap();
    let a: Vec<BudgetCell> = serde_json::from_str(&a).unwrap();
    assert_eq!(b[0].amount, m("102"));
    assert_eq!(a[0].amount, m("90"));
}

// ---------------------------------------------------------------------------
// Confirm and undo for changes that drop or overwrite amounts (#115)
// ---------------------------------------------------------------------------

fn all_cells(fx: &Fx, id: BudgetId) -> Vec<BudgetCell> {
    budgets::cells(fx.book.conn(), id, None).unwrap()
}

#[test]
fn undo_after_copy_month_gives_back_every_cell_it_overwrote() {
    for (scope, category) in [
        (CopyScope::Future, None),
        (CopyScope::Past, None),
        (CopyScope::All, None),
        (CopyScope::All, Some(0)),
    ] {
        let (mut fx, id) = annual_fx();
        set(&mut fx.book, id, fx.food, 2026, 1, "0");
        set(&mut fx.book, id, fx.food, 2026, 6, "75");
        let was = all_cells(&fx, id);
        let one = category.map(|_| fx.car);
        let (_, u) = fx
            .book
            .write(|tx| {
                budget::with_undo(tx, id, 2026, "Copy month", |tx| {
                    budget::copy_month(tx, id, 2026, 6, scope, one)
                })
            })
            .unwrap();
        assert_ne!(all_cells(&fx, id), was, "{scope:?} changed something");
        let u = u.expect("undoable");
        assert_eq!(u.label(), "Copy month");
        fx.book
            .write(|tx| kansha_core::undo::apply(tx, &u, false))
            .unwrap();
        assert_eq!(all_cells(&fx, id), was, "{scope:?} undone whole");
    }
}

#[test]
fn undo_after_set_from_average_puts_the_amount_back() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let was = all_cells(&fx, id);
    let (_, u) = fx
        .book
        .write(|tx| {
            budget::with_undo(tx, id, 2026, "Set from average", |tx| {
                budget::set_average(tx, today, id, fx.food, 2026, 5)
            })
        })
        .unwrap();
    let u = u.expect("undoable");
    fx.book
        .write(|tx| kansha_core::undo::apply(tx, &u, false))
        .unwrap();
    assert_eq!(all_cells(&fx, id), was);
}

#[test]
fn a_change_that_changes_nothing_offers_no_undo() {
    let (mut fx, id) = annual_fx();
    let (_, u) = fx
        .book
        .write(|tx| {
            budget::with_undo(tx, id, 2026, "Copy month", |tx| {
                budget::copy_month(tx, id, 2026, 3, CopyScope::Future, Some(fx.insurance))
            })
        })
        .unwrap();
    assert!(u.is_none());
}

#[test]
fn unticking_names_only_the_categories_that_lose_amounts() {
    let (mut fx, id) = annual_fx();
    fx.book
        .write(|tx| budget::create_year(tx, id, 2027, None))
        .unwrap();
    // Returns has an amount only in 2026; Car:Insurance only zeros.
    let keep = [fx.food, fx.salary];
    let lost = budget::losing_amounts(fx.book.conn(), id, &keep).unwrap();
    assert_eq!(lost, ["Car", "Returns"]);
    // Nothing unticked, or only empty ones: nothing to ask.
    let keep = [fx.food, fx.car, fx.returns, fx.salary];
    assert!(
        budget::losing_amounts(fx.book.conn(), id, &keep)
            .unwrap()
            .is_empty()
    );
    // set_categories drops what it named and keeps the rest whole.
    let food_before: Vec<BudgetCell> = all_cells(&fx, id)
        .into_iter()
        .filter(|c| c.category == fx.food)
        .collect();
    let keep = [fx.food, fx.salary];
    fx.book
        .write(|tx| budget::set_categories(tx, id, &keep))
        .unwrap();
    let after = all_cells(&fx, id);
    assert!(after.iter().all(|c| keep.contains(&c.category)));
    let food_after: Vec<BudgetCell> = after
        .into_iter()
        .filter(|c| c.category == fx.food)
        .collect();
    assert_eq!(food_after, food_before);
}

fn report(fx: &Fx, s: &ReportSettings) -> reports::Report {
    reports::run(fx.book.conn(), s, fx.book.clock().today()).unwrap()
}

fn cell<'a>(r: &'a reports::Report, row: &'a reports::Row, id: &str) -> &'a str {
    let i = r
        .columns
        .iter()
        .position(|c| c.id == id)
        .unwrap_or_else(|| panic!("no column {id}"));
    &row.cells[i]
}

fn labels(rows: &[reports::Row]) -> Vec<&str> {
    rows.iter().map(|r| r.label.as_str()).collect()
}

#[test]
fn create_copies_a_years_actuals_month_by_month() {
    let mut fx = fx();
    let today = fx.book.clock().today();
    // The years with income or spending, latest first.
    assert_eq!(
        budgets::actual_years(fx.book.conn(), today.year()).unwrap(),
        [2026, 2025]
    );
    let made = fx
        .book
        .write(|tx| budget::create(tx, today, "Next", 2027, BudgetStart::Actuals { year: 2026 }))
        .unwrap();
    assert_eq!(made.years, [2027]);
    let mut want = vec![
        fx.food,
        fx.gas,
        fx.insurance,
        fx.car,
        fx.fun,
        fx.returns,
        fx.salary,
        fx.gift,
    ];
    want.sort();
    assert_eq!(made.categories, want, "no equity, no Balance Adjustment");
    for month in 1..=12 {
        let at = |c| amount(&fx, made.id, c, 2027, month);
        let only = |on: u32, v: &str| if month == on { m(v) } else { Money::ZERO };
        assert_eq!(at(fx.insurance), only(3, "300"), "a yearly bill, once");
        assert_eq!(at(fx.salary), only(10, "5000"));
        assert_eq!(at(fx.gift), only(9, "200"));
        assert_eq!(at(fx.returns), only(10, "-7"), "a refund");
        let food = match month {
            1 => m("100"),
            10 => m("80"),
            _ => Money::ZERO,
        };
        assert_eq!(at(fx.food), food);
    }

    // Not the year before: its own categories, Old among them.
    let made = fx
        .book
        .write(|tx| {
            budget::create(
                tx,
                today,
                "Older",
                2028,
                BudgetStart::Actuals { year: 2025 },
            )
        })
        .unwrap();
    let old = fx.book.find_category("Old").unwrap().unwrap();
    let mut want = vec![fx.food, old, fx.salary];
    want.sort();
    assert_eq!((made.years, made.categories), (vec![2028], want));
    assert_eq!(amount(&fx, made.id, old, 2028, 6), m("500"));
    assert_eq!(amount(&fx, made.id, fx.food, 2028, 12), m("1230"));
}

#[test]
fn copied_actuals_round_each_month_half_even() {
    let mut fx = fx();
    let today = fx.book.clock().today();
    let cash = fx.book.account("Cash", AccountType::Checking).unwrap();
    for (d, amt) in [("2025-01-05", "-10.50"), ("2025-02-05", "-11.50")] {
        fx.book
            .entry(cash, date(d))
            .amount(m(amt))
            .category(fx.fun)
            .save()
            .unwrap();
    }
    let id = fx
        .book
        .write(|tx| budget::create(tx, today, "Copy", 2026, BudgetStart::Actuals { year: 2025 }))
        .unwrap()
        .id;
    assert_eq!(amount(&fx, id, fx.fun, 2026, 1), m("10"));
    assert_eq!(amount(&fx, id, fx.fun, 2026, 2), m("12"));
}

#[test]
fn create_for_a_coming_year_from_the_average_and_the_years_refused() {
    let mut fx = fx();
    let today = fx.book.clock().today();
    let made = fx
        .book
        .write(|tx| budget::create(tx, today, "Ahead", 2028, BudgetStart::Average))
        .unwrap();
    assert_eq!(made.years, [2028]);
    // The same average as for this year.
    assert_eq!(amount(&fx, made.id, fx.food, 2028, 5), m("111"));
    for (year, from) in [
        (2025, BudgetStart::Average),
        (2029, BudgetStart::Average),
        (2027, BudgetStart::Actuals { year: 2027 }),
        (2027, BudgetStart::Blend { year: 2027 }),
    ] {
        assert!(
            fx.book
                .write(|tx| budget::create(tx, today, "No", year, from))
                .is_err(),
            "{year} {from:?}"
        );
    }
}

/// `amounts` as spending in `year`, one a month from January.
fn spend(fx: &mut Fx, name: &str, year: i32, amounts: &[i64]) -> CategoryId {
    let c = fx.book.category(name, CategoryKind::Expense).unwrap();
    let chk = fx.book.account(name, AccountType::Checking).unwrap();
    for (i, dollars) in amounts.iter().enumerate().filter(|(_, d)| **d != 0) {
        fx.book
            .entry(chk, date(&format!("{year}-{:02}-10", i + 1)))
            .amount(m(&(-dollars).to_string()))
            .category(c)
            .save()
            .unwrap();
    }
    c
}

fn months(fx: &Fx, id: BudgetId, c: CategoryId, year: i32) -> Vec<Money> {
    (1..=12).map(|x| amount(fx, id, c, year, x)).collect()
}

fn dollars(v: &[i64]) -> Vec<Money> {
    v.iter().map(|d| m(&d.to_string())).collect()
}

#[test]
fn a_blend_averages_steady_categories_and_leaves_spiky_ones() {
    let mut fx = fx();
    let today = fx.book.clock().today();
    let varied = [90, 110, 100, 95, 105, 120, 80, 100, 100, 130, 70, 101];
    let steady = [
        spend(&mut fx, "Groceries", 2025, &varied),
        // Two bills in one month, none in the one before.
        spend(
            &mut fx,
            "Phone",
            2025,
            &[50, 50, 0, 100, 50, 50, 50, 50, 50, 50, 50, 50],
        ),
        // Its largest month is two and a half times the typical one.
        spend(
            &mut fx,
            "Supplies",
            2025,
            &[100, 100, 100, 100, 100, 100, 100, 250, 100, 100, 100, 100],
        ),
        // A steady refund.
        spend(&mut fx, "Rebate", 2025, &[-20; 12]),
    ];
    let spiky: Vec<(CategoryId, Vec<i64>)> = [
        ("Yearly", vec![0, 0, 600, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
        ("Twice", vec![300, 0, 0, 0, 0, 0, 300, 0, 0, 0, 0, 0]),
        // Steady but for December.
        (
            "Gifts",
            vec![40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 40, 500],
        ),
        // Just over two and a half times.
        (
            "Fuel",
            vec![100, 100, 100, 100, 100, 100, 100, 251, 100, 100, 100, 100],
        ),
        // A third of its months are under half the typical one.
        ("Movies", vec![70, 0, 60, 0, 70, 0, 80, 0, 60, 20, 75, 60]),
        // Started in July.
        ("New", vec![0, 0, 0, 0, 0, 0, 60, 60, 60, 60, 60, 60]),
        // Steady but for one big refund.
        (
            "Trip",
            vec![40, 40, 40, 40, 40, -500, 40, 40, 40, 40, 40, 40],
        ),
    ]
    .into_iter()
    .map(|(n, v)| (spend(&mut fx, n, 2025, &v), v))
    .collect();

    let split = budget::blend(fx.book.conn(), today, 2025).unwrap();
    for c in steady {
        assert!(split.averaged.contains(&c));
    }
    for (c, _) in &spiky {
        assert!(split.kept.contains(c));
    }
    let id = fx
        .book
        .write(|tx| budget::create(tx, today, "Blend", 2027, BudgetStart::Blend { year: 2025 }))
        .unwrap()
        .id;
    // 1,201 ÷ 12 = 100.08; 600 ÷ 12 = 50.
    assert_eq!(months(&fx, id, steady[0], 2027), dollars(&[100; 12]));
    assert_eq!(months(&fx, id, steady[1], 2027), dollars(&[50; 12]));
    // 1,350 ÷ 12 = 112.50, half to even.
    assert_eq!(months(&fx, id, steady[2], 2027), dollars(&[112; 12]));
    assert_eq!(months(&fx, id, steady[3], 2027), dollars(&[-20; 12]));
    for (c, v) in &spiky {
        assert_eq!(months(&fx, id, *c, 2027), dollars(v));
    }
    // Every category is one or the other, as copying the year has them.
    let mut all = [split.averaged, split.kept].concat();
    all.sort();
    assert_eq!(budgets::get(fx.book.conn(), id).unwrap().categories, all);
}

#[test]
fn a_blend_of_an_unfinished_year_averages_its_finished_months() {
    // October 13: nine months are finished; October is half entered.
    let mut fx = fx();
    let today = fx.book.clock().today();
    let rent = spend(
        &mut fx,
        "Rent",
        2026,
        &[90, 90, 90, 90, 90, 90, 90, 90, 180, 10],
    );
    let tax = spend(&mut fx, "Tax", 2026, &[0, 0, 0, 400, 0, 0, 0, 0, 0, 25]);
    let blend = BudgetStart::Blend { year: 2026 };
    let id = fx
        .book
        .write(|tx| budget::create(tx, today, "Blend", 2027, blend))
        .unwrap()
        .id;
    assert_eq!(months(&fx, id, rent, 2027), dollars(&[100; 12]));
    assert_eq!(
        months(&fx, id, tax, 2027),
        dollars(&[0, 0, 0, 400, 0, 0, 0, 0, 0, 25, 0, 0])
    );
    // Too few finished months to tell steady from not: all are kept.
    let june = budget::blend(fx.book.conn(), date("2026-06-30"), 2026).unwrap();
    assert!(june.averaged.is_empty() && june.kept.contains(&rent));
    let july = budget::blend(fx.book.conn(), date("2026-07-01"), 2026).unwrap();
    assert!(july.averaged.contains(&rent));
}

fn on(budget: Option<BudgetId>) -> CardOptions {
    CardOptions {
        budget,
        ..CardOptions::default()
    }
}

#[test]
fn the_card_shows_this_month_and_the_categories_most_over() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let c = budget::card(fx.book.conn(), today, &on(None))
        .unwrap()
        .unwrap();
    assert_eq!((c.budget, c.name.as_str()), (id, "Household"));
    assert!(c.held);
    // 102 + 100 − 9 budgeted; 80 + 50 − 7 and Fun's 25 spent.
    assert_eq!(c.summary.budget, m("193"));
    assert_eq!(c.summary.spending, m("148"));
    assert_eq!(c.summary.amount, m("45"));
    // 148 ÷ 193 = 76.7 %.
    assert_eq!(c.percent, Some(77));
    assert_eq!((c.day, c.days), (13, 31));
    // Returns is 2 over; Fun, not budgeted, is not a category over.
    let over: Vec<_> = c.rows.iter().map(|o| (o.category, o.amount)).collect();
    assert_eq!(over, [(fx.returns, m("2"))]);

    // Four over: the three largest, largest first.
    set(&mut fx.book, id, fx.food, 2026, 10, "10"); // 70 over
    set(&mut fx.book, id, fx.car, 2026, 10, "20"); // 30 over
    set(&mut fx.book, id, fx.insurance, 2026, 10, "-5"); // 5 over
    let c = budget::card(fx.book.conn(), today, &on(Some(id)))
        .unwrap()
        .unwrap();
    let over: Vec<_> = c.rows.iter().map(|o| (o.category, o.amount)).collect();
    assert_eq!(
        over,
        [
            (fx.food, m("70")),
            (fx.car, m("30")),
            (fx.insurance, m("5"))
        ]
    );
}

#[test]
fn the_card_falls_back_to_the_first_budget_and_is_empty_without_one() {
    let mut fx = fx();
    let today = fx.book.clock().today();
    assert_eq!(
        budget::card(fx.book.conn(), today, &on(None)).unwrap(),
        None
    );
    let b = create(&mut fx, "Beta");
    let a = create(&mut fx, "Alpha");
    let mut settings = kansha_core::settings::load(fx.book.conn()).unwrap();
    assert_eq!(settings.budget_card.budget, None);
    settings.budget_card.budget = Some(b);
    fx.book
        .write(|tx| kansha_core::settings::save(tx, &settings))
        .unwrap();
    let saved = kansha_core::settings::load(fx.book.conn()).unwrap();
    assert_eq!(saved.budget_card.budget, Some(b));
    let shown = |fx: &Fx, id| {
        budget::card(fx.book.conn(), today, &on(id))
            .unwrap()
            .unwrap()
            .budget
    };
    assert_eq!(shown(&fx, Some(b)), b);
    assert_eq!(shown(&fx, None), a, "first by name");
    fx.book.write(|tx| budget::delete(tx, b)).unwrap();
    assert_eq!(shown(&fx, Some(b)), a, "a deleted one");
    // A year it does not hold: nothing to be over.
    let c = budget::card(fx.book.conn(), date("2027-02-01"), &on(Some(a)))
        .unwrap()
        .unwrap();
    assert!(!c.held && c.rows.is_empty());
    assert_eq!((c.percent, c.days), (None, 28));
}

#[test]
fn the_card_lists_the_closest_to_the_limit_over_or_not() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    set(&mut fx.book, id, fx.car, 2026, 10, "0"); // spending, no budget
    let near = CardOptions {
        list: CardList::Near,
        rows: 10,
        ..on(Some(id))
    };
    let c = budget::card(fx.book.conn(), today, &near).unwrap().unwrap();
    // Every budgeted category with spending, highest percent first,
    // the one with nothing budgeted before all.
    assert_eq!(
        c.rows
            .iter()
            .map(|r| (r.category, r.percent, r.amount, r.over))
            .collect::<Vec<_>>(),
        [
            (fx.car, None, m("50"), true),
            (fx.food, Some(78), m("22"), false),
        ]
    );
    let one = CardOptions { rows: 1, ..near };
    let c = budget::card(fx.book.conn(), today, &one).unwrap().unwrap();
    assert_eq!(c.rows.len(), 1);
}

#[test]
fn the_card_for_the_year_to_date_equals_the_graph_view() {
    let (fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let ytd = CardOptions {
        period: CardPeriod::YearToDate,
        ..on(Some(id))
    };
    let c = budget::card(fx.book.conn(), today, &ytd).unwrap().unwrap();
    let g = budget::graph(fx.book.conn(), today, id, GraphPeriod::YearToDate, None).unwrap();
    assert_eq!(c.summary, g.summary);
    // October 13 is day 286; October ends on day 304.
    assert_eq!((c.day, c.days), (286, 304));
}

#[test]
fn the_card_lists_the_chosen_categories_which_follow_a_merge_and_a_delete() {
    let (mut fx, id) = annual_fx();
    let today = fx.book.clock().today();
    let mut s = kansha_core::settings::load(fx.book.conn()).unwrap();
    assert_eq!(s.budget_card, CardOptions::default());
    s.budget_card = CardOptions {
        budget: Some(id),
        period: CardPeriod::YearToDate,
        list: CardList::Chosen,
        rows: 5,
        categories: vec![fx.insurance, fx.food, fx.fun],
    };
    fx.book
        .write(|tx| kansha_core::settings::save(tx, &s))
        .unwrap();
    let kept = |fx: &Fx| {
        kansha_core::settings::load(fx.book.conn())
            .unwrap()
            .budget_card
    };
    assert_eq!(kept(&fx), s.budget_card);
    let shown = |fx: &Fx| {
        let o = CardOptions {
            period: CardPeriod::Month,
            rows: 1,
            ..kept(fx)
        };
        let c = budget::card(fx.book.conn(), today, &o).unwrap().unwrap();
        c.rows.iter().map(|r| r.category).collect::<Vec<_>>()
    };
    // All of them, whatever `rows` says; Fun is not in the budget.
    let mut both = shown(&fx);
    both.sort();
    let mut want = vec![fx.food, fx.insurance];
    want.sort();
    assert_eq!(both, want);

    fx.book
        .write(|tx| kansha_core::persistence::categories::merge(tx, fx.insurance, fx.car))
        .unwrap();
    assert_eq!(kept(&fx).categories, [fx.car, fx.food, fx.fun]);
    let spare = fx.book.category("Spare", CategoryKind::Expense).unwrap();
    let mut s = kansha_core::settings::load(fx.book.conn()).unwrap();
    s.budget_card.categories = vec![spare, fx.food];
    fx.book
        .write(|tx| {
            kansha_core::settings::save(tx, &s)?;
            kansha_core::persistence::categories::delete(tx, spare)
        })
        .unwrap();
    assert_eq!(kept(&fx).categories, [fx.food]);

    s.budget_card.rows = 11;
    assert!(
        fx.book
            .write(|tx| kansha_core::settings::save(tx, &s))
            .is_err()
    );
}

#[test]
fn the_report_equals_the_annual_view_for_the_same_months() {
    let (mut fx, id) = annual_fx();
    // Cents, so that rounding is tested too.
    let chk = fx.book.account("Second", AccountType::Checking).unwrap();
    for (d, amt, c) in [
        ("2026-02-03", "-33.33", fx.food),
        ("2026-02-04", "-0.50", fx.fun),
        ("2026-04-04", "-1.17", fx.gas),
        ("2026-11-04", "-9.99", fx.food),
    ] {
        fx.book
            .entry(chk, date(d))
            .amount(m(amt))
            .category(c)
            .save()
            .unwrap();
    }
    let today = fx.book.clock().today();
    let v = budget::annual(fx.book.conn(), today, id, 2026).unwrap();
    let mut s = ReportSettings::defaults(ReportKind::BudgetActual);
    s.interval = Interval::Month;
    let exact = report(&fx, &s);
    s.cents = false;
    let r = report(&fx, &s);
    assert_eq!(labels(&r.rows), ["Expenses", "Income", "Total"]);

    let same = |row: &reports::Row, a: &budget::AnnualRow| {
        assert_eq!(row.label, format!("{}{}", a.prefix, a.name));
        for (i, f) in a.months.iter().chain([&a.year]).enumerate() {
            for (id, want) in [
                ("budget", f.budget),
                ("actual", f.actual),
                ("difference", f.balance),
            ] {
                let got = cell(&r, row, &format!("p{i}_{id}"));
                assert_eq!(got, want.to_string(), "{} p{i}_{id}", row.label);
            }
        }
    };
    for (section, g) in r.rows.iter().zip(&v.groups) {
        same(section, &g.total);
        let want: Vec<_> = g.rows.iter().chain(g.other.as_ref()).collect();
        assert_eq!(section.children.len(), want.len());
        for (row, a) in section.children.iter().zip(want) {
            same(row, a);
            assert_eq!(row.children.len(), a.children.len());
            for (row, a) in row.children.iter().zip(&a.children) {
                same(row, a);
            }
        }
    }
    same(&r.rows[2], &v.total);

    // To the cent: 548 + 33.33 + 0.50 + 1.17 + 9.99.
    assert_eq!(cell(&exact, &exact.rows[0], "p12_actual"), "592.99");
    // October, and only it, is unfinished; so is the year.
    let so_far: Vec<_> = r
        .columns
        .iter()
        .filter(|c| c.label.contains("so far"))
        .map(|c| c.id.as_str())
        .collect();
    assert!(
        so_far
            .iter()
            .all(|id| id.starts_with("p9_") || id.starts_with("p12_"))
    );
    assert_eq!(r.columns[9 * 4].label, "Oct 2026 so far: Budget");
}

#[test]
fn the_report_projects_the_year_end() {
    let (fx, _) = annual_fx();
    let r = report(&fx, &ReportSettings::defaults(ReportKind::BudgetActual));
    let ids: Vec<_> = r.columns.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "p0_budget",
            "p0_actual",
            "p0_difference",
            "p0_percent",
            "projected",
            "projected_difference"
        ]
    );
    assert_eq!(r.columns[1].label, "Actual so far");
    assert_eq!(r.from, Some(date("2026-01-01")));
    assert_eq!(r.to, date("2026-12-31"));
    let food = &r.rows[0].children[2];
    assert_eq!(food.label, "Food");
    // 100 through September, then 102 for October to December.
    assert_eq!(cell(&r, food, "projected"), "406.00");
    assert_eq!(cell(&r, food, "projected_difference"), "818.00");
    // 180 ÷ 1,224.
    assert_eq!(cell(&r, food, "p0_percent"), "14.71");
    let other = &r.rows[0].children[4];
    assert_eq!(labels(&other.children), ["Fun"]);
    assert_eq!(cell(&r, other, "p0_percent"), "", "nothing budgeted");
    // Expenses: 400 spent, then 193 + 102 + 102.
    assert_eq!(cell(&r, &r.rows[0], "projected"), "797.00");
    // Income: Gift 200 by September, then 5,000 a month.
    assert_eq!(cell(&r, &r.rows[1], "projected"), "15200.00");
    assert_eq!(cell(&r, &r.rows[2], "projected"), "14403.00");
    assert_eq!(cell(&r, &r.rows[2], "p0_percent"), "");
    match &r.rows[0].children[0].drill {
        Some(reports::Drill::Budget { categories }) => {
            assert!(categories.contains(&fx.car) && categories.contains(&fx.gas));
        }
        d => panic!("{d:?}"),
    }
}

#[test]
fn the_report_covers_whole_months_and_projects_only_this_whole_year() {
    let (fx, _) = annual_fx();
    let mut s = ReportSettings::defaults(ReportKind::BudgetActual);
    s.range = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2026-09-20")),
        to: Some(date("2026-10-02")),
    };
    let r = report(&fx, &s);
    assert_eq!(
        (r.from, r.to),
        (Some(date("2026-09-01")), date("2026-10-31"))
    );
    assert!(!r.columns.iter().any(|c| c.id.starts_with("projected")));
    // Food's September and October budgets, and October's 80.
    let food = &r.rows[0].children[2];
    assert_eq!(cell(&r, food, "p0_budget"), "204.00");
    assert_eq!(cell(&r, food, "p0_actual"), "80.00");
    // The last 12 months are 12, not the 13 that hold their days.
    s.range.preset = DatePreset::Last12Months;
    let r = report(&fx, &s);
    assert_eq!(
        (r.from, r.to),
        (Some(date("2025-11-01")), date("2026-10-31"))
    );
}

#[test]
fn past_years_are_blank_where_the_budget_holds_none() {
    let (mut fx, id) = annual_fx();
    let mut s = ReportSettings::defaults(ReportKind::BudgetActual);
    s.interval = Interval::Year;
    s.range = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2025-01-01")),
        to: Some(date("2026-12-31")),
    };
    let r = report(&fx, &s);
    let food = &r.rows[0].children[2];
    assert_eq!(cell(&r, food, "p0_actual"), "1230.00");
    for blank in ["p0_budget", "p0_difference", "p0_percent", "p2_budget"] {
        assert_eq!(cell(&r, food, blank), "", "{blank}");
    }
    assert_eq!(cell(&r, food, "p1_budget"), "1224.00");
    assert_eq!(cell(&r, food, "p2_actual"), "1410.00");
    assert!(r.note.contains("no amounts for 2025"), "{}", r.note);

    // All dates: the years the budget holds, through this one.
    s.range.preset = DatePreset::AllDates;
    assert_eq!(report(&fx, &s).from, Some(date("2026-01-01")));
    fx.book
        .write(|tx| budget::create_year(tx, id, 2025, None))
        .unwrap();
    let r = report(&fx, &s);
    assert_eq!(r.from, Some(date("2025-01-01")));
    assert_eq!(r.to, date("2026-12-31"));
    assert!(r.note.contains("the budget has now"), "{}", r.note);
}

#[test]
fn only_over_budget_and_sorting_by_difference() {
    let (fx, _) = annual_fx();
    let mut s = ReportSettings::defaults(ReportKind::BudgetActual);
    s.by_difference = true;
    let r = report(&fx, &s);
    // Insurance 300 over, Returns 2 over, Car 50 left, Food 1,044 left;
    // Everything Else stays last.
    assert_eq!(
        labels(&r.rows[0].children),
        [
            "Car: Insurance",
            "Returns",
            "Car",
            "Food",
            "Everything Else"
        ]
    );
    s.only_over = true;
    let r = report(&fx, &s);
    assert_eq!(labels(&r.rows), ["Expenses over budget"]);
    assert_eq!(
        labels(&r.rows[0].children),
        ["Car: Insurance", "Returns", "Everything Else"]
    );
    // Its figures are the sum of the rows shown: 300 − 7 + 25.
    assert_eq!(cell(&r, &r.rows[0], "p0_actual"), "318.00");
    assert_eq!(cell(&r, &r.rows[0], "p0_difference"), "-327.00");
}

#[test]
fn the_report_hides_figures_and_runs_with_no_budget() {
    let (fx, id) = annual_fx();
    let mut s = ReportSettings::defaults(ReportKind::BudgetActual);
    s.hidden_columns = vec!["percent".into(), "projected".into()];
    let r = report(&fx, &s);
    let ids: Vec<_> = r.columns.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "p0_budget",
            "p0_actual",
            "p0_difference",
            "projected_difference"
        ]
    );
    let mut fx = fx;
    fx.book.write(|tx| budget::delete(tx, id)).unwrap();
    s.budget = Some(id);
    let r = report(&fx, &s);
    assert!(r.rows.is_empty() && r.note.starts_with("No budget yet"));
}
