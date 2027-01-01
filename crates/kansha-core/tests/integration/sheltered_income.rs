//! Money inside a tax-deferred or tax-exempt account (BUD-030, CAT-065):
//! its realized gains are in no category report, its income and fees in
//! no budget, and what leaves it for your own accounts is income.

use kansha_core::accounts::{AccountId, AccountType, CashMode};
use kansha_core::budget::{self, AnnualRow, BudgetId};
use kansha_core::categories::{CategoryId, CategoryKind, SystemCategory};
use kansha_core::invest::{InvAction, InvInput};
use kansha_core::ledger::Target;
use kansha_core::persistence::{accounts, categories};
use kansha_core::reports::{
    self, DatePreset, DateRange, Report, ReportKind, ReportSettings, Row, card_data,
};
use kansha_core::securities::{SecurityId, SecurityType};
use kansha_core::testkit::Book;
use kansha_core::{Clock, Money, Quantity};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

fn invest(a: AccountId, action: InvAction, d: &str, amount: &str) -> InvInput {
    let mut i = InvInput::new(a, action, date(d));
    i.amount = Some(m(amount));
    i
}

fn trade(
    b: &mut Book,
    a: AccountId,
    s: SecurityId,
    action: InvAction,
    d: &str,
    shares: &str,
    amount: &str,
) {
    let mut i = invest(a, action, d, amount);
    i.security = Some(s);
    i.quantity = Some(shares.parse::<Quantity>().unwrap());
    b.invest(&i).unwrap();
}

/// Cash out of an investment account.
fn take(b: &mut Book, a: AccountId, to: Target, amount: &str) {
    let mut i = invest(a, InvAction::CashOut, "2026-10-06", amount);
    i.counterpart = Some(to);
    b.invest(&i).unwrap();
}

struct Fx {
    book: Book,
    chk: AccountId,
    ira: AccountId,
    roth: AccountId,
    hsa: AccountId,
    medical: CategoryId,
}

/// Each investment account starts with 10,000.00 cash and buys 100 VTI
/// for 1,000.00; sells 50 for 800.00 (a 300.00 gain), earns a 40.00
/// dividend, and pays a 5.00 fee.
fn fx() -> Fx {
    let mut book = Book::new(date("2026-10-13")).unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    let brk = book.account("Brokerage", AccountType::Brokerage).unwrap();
    let ira = book.account("IRA", AccountType::TraditionalIra).unwrap();
    let roth = book.account("Roth", AccountType::RothIra).unwrap();
    let hsa = book.account("HSA", AccountType::Hsa).unwrap();
    let vti = book.security("Total", "VTI", SecurityType::Etf).unwrap();
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    let medical = book.category("Medical", CategoryKind::Expense).unwrap();
    book.opening_balance(chk, date("2025-01-01"), m("1000"))
        .unwrap();
    for a in [brk, ira] {
        let mut cash = invest(a, InvAction::CashIn, "2025-01-02", "10000");
        cash.counterpart = Some(Target::Category(opening));
        book.invest(&cash).unwrap();
        trade(
            &mut book,
            a,
            vti,
            InvAction::Buy,
            "2025-01-10",
            "100",
            "1000",
        );
        trade(
            &mut book,
            a,
            vti,
            InvAction::Sell,
            "2026-10-01",
            "50",
            "800",
        );
        let mut div = invest(a, InvAction::Dividend, "2026-10-02", "40");
        div.security = Some(vti);
        book.invest(&div).unwrap();
        let fee = invest(a, InvAction::Fee, "2026-10-03", "5");
        book.invest(&fee).unwrap();
    }
    Fx {
        book,
        chk,
        ira,
        roth,
        hsa,
        medical,
    }
}

fn system(fx: &Fx, s: SystemCategory) -> CategoryId {
    categories::system(fx.book.conn(), s).unwrap().id
}

fn distribution(fx: &Fx) -> CategoryId {
    system(fx, SystemCategory::RetirementDistributions)
}

/// A budget holding every category listed, opened for 2026.
fn budget_rows(fx: &mut Fx, cats: &[CategoryId]) -> (BudgetId, Vec<AnnualRow>) {
    let today = fx.book.clock().today();
    let id = fx
        .book
        .write(|tx| {
            budget::create(
                tx,
                today,
                "Home",
                today.year(),
                budget::BudgetSource::Recent,
                &[],
            )
        })
        .unwrap()
        .id;
    fx.book
        .write(|tx| budget::set_categories(tx, id, cats))
        .unwrap();
    let v = budget::annual(fx.book.conn(), today, id, 2026).unwrap();
    (id, v.groups.into_iter().flat_map(|g| g.rows).collect())
}

fn actual(rows: &[AnnualRow], c: CategoryId) -> Money {
    rows.iter()
        .find(|r| r.category == Some(c))
        .map_or(Money::ZERO, |r| r.year.actual)
}

fn settings(kind: ReportKind) -> ReportSettings {
    let mut s = ReportSettings::defaults(kind);
    s.range = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2026-10-01")),
        to: Some(date("2026-10-31")),
    };
    s
}

fn run(fx: &Fx, s: &ReportSettings) -> Report {
    reports::run(fx.book.conn(), s, date("2026-10-13")).unwrap()
}

/// Every cell of every row, as one line each.
fn lines(r: &Report) -> Vec<String> {
    fn walk(rows: &[Row], out: &mut Vec<String>) {
        for row in rows {
            out.push(format!("{} | {}", row.label, row.cells.join(" | ")));
            walk(&row.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&r.rows, &mut out);
    out
}

#[test]
fn a_gain_inside_a_retirement_account_is_in_no_category_report() {
    let fx = fx();
    for kind in [ReportKind::ItemizedCategories, ReportKind::IncomeExpense] {
        let text = lines(&run(&fx, &settings(kind))).join("\n");
        let row = text
            .lines()
            .find(|l| l.contains("Realized Gain/Loss"))
            .unwrap();
        assert!(row.ends_with("300.00"), "{kind:?}: {row}");
    }
}

#[test]
fn a_budget_counts_no_income_or_fees_inside_a_retirement_account() {
    let mut fx = fx();
    // Paid from the HSA: real spending, kept.
    take(&mut fx.book, fx.hsa, Target::Category(fx.medical), "75");
    let div = system(&fx, SystemCategory::Dividends);
    let fees = system(&fx, SystemCategory::InvestmentFees);
    let gain = system(&fx, SystemCategory::RealizedGain);
    let medical = fx.medical;
    let (_, rows) = budget_rows(&mut fx, &[div, fees, gain, medical]);
    assert_eq!(actual(&rows, div), m("40"));
    assert_eq!(actual(&rows, fees), m("5"));
    assert_eq!(actual(&rows, gain), m("300"));
    assert_eq!(actual(&rows, medical), m("75"));
}

#[test]
fn income_reports_keep_a_retirement_accounts_dividends() {
    let fx = fx();
    let text = lines(&run(&fx, &settings(ReportKind::IncomeExpense))).join("\n");
    let row = text.lines().find(|l| l.contains("Dividends")).unwrap();
    assert!(row.contains("80.00"), "{row}");
}

#[test]
fn a_distribution_to_your_own_account_is_income_once() {
    let mut fx = fx();
    take(&mut fx.book, fx.ira, Target::Account(fx.chk), "1000");
    let dist = distribution(&fx);

    let (_, rows) = budget_rows(&mut fx, &[dist]);
    assert_eq!(actual(&rows, dist), m("1000"));

    let today = fx.book.clock().today();
    let card = card_data(fx.book.conn(), today, 14).unwrap();
    // Two 40.00 dividends, the Brokerage's 300.00 gain, the distribution.
    assert_eq!(card.income, m("1380"));

    // Shown as income, and not again among the transfers.
    let mut s = settings(ReportKind::ItemizedCategories);
    s.transfers = true;
    let text = lines(&run(&fx, &s)).join("\n");
    assert!(text.contains("Retirement Distributions"), "{text}");
    assert!(!text.contains("[IRA]"), "{text}");
    assert!(!text.contains("[Checking]"), "{text}");
}

#[test]
fn a_distribution_counts_the_tax_withheld_from_it() {
    let mut fx = fx();
    let withheld = system(&fx, SystemCategory::TaxWithheld);
    take(&mut fx.book, fx.ira, Target::Account(fx.chk), "900");
    let tax = invest(fx.ira, InvAction::TaxWithholding, "2026-10-06", "100");
    fx.book.invest(&tax).unwrap();
    let dist = distribution(&fx);
    let (_, rows) = budget_rows(&mut fx, &[dist, withheld]);
    assert_eq!(actual(&rows, dist), m("1000"));
    assert_eq!(actual(&rows, withheld), m("100"));
}

#[test]
fn a_rollover_and_a_contribution_are_not_income() {
    let mut fx = fx();
    let roth_cash = fx.book.account("Roth Cash", AccountType::Savings).unwrap();
    let mut f = accounts::get(fx.book.conn(), fx.roth).unwrap().fields;
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Linked;
        inv.linked_cash_account = Some(roth_cash);
    }
    let roth = fx.roth;
    fx.book.write(|tx| accounts::update(tx, roth, &f)).unwrap();
    take(&mut fx.book, fx.ira, Target::Account(roth_cash), "1000");
    let mut put = invest(fx.ira, InvAction::CashIn, "2026-10-07", "200");
    put.counterpart = Some(Target::Account(fx.chk));
    fx.book.invest(&put).unwrap();
    let dist = distribution(&fx);
    let (_, rows) = budget_rows(&mut fx, &[dist]);
    assert_eq!(actual(&rows, dist), Money::ZERO);
}

#[test]
fn only_what_leaves_a_retirement_accounts_linked_cash_is_income() {
    let mut book = Book::new(date("2026-10-13")).unwrap();
    let cash = book.account("IRA Cash", AccountType::Savings).unwrap();
    let ira = book.account("IRA", AccountType::TraditionalIra).unwrap();
    let vti = book.security("Total", "VTI", SecurityType::Etf).unwrap();
    let mut f = accounts::get(book.conn(), ira).unwrap().fields;
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Linked;
        inv.linked_cash_account = Some(cash);
    }
    book.write(|tx| accounts::update(tx, ira, &f)).unwrap();
    book.opening_balance(cash, date("2025-01-01"), m("5000"))
        .unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    trade(
        &mut book,
        ira,
        vti,
        InvAction::Buy,
        "2025-01-10",
        "10",
        "100",
    );
    trade(
        &mut book,
        ira,
        vti,
        InvAction::Sell,
        "2026-10-01",
        "10",
        "100",
    );
    // The trades move cash inside the IRA; this leaves it.
    book.entry(cash, date("2026-10-06"))
        .amount(m("-250"))
        .transfer(chk)
        .save()
        .unwrap();
    let dist = categories::system(book.conn(), SystemCategory::RetirementDistributions)
        .unwrap()
        .id;
    let today = book.clock().today();
    let id = book
        .write(|tx| {
            budget::create(
                tx,
                today,
                "Home",
                today.year(),
                budget::BudgetSource::Recent,
                &[],
            )
        })
        .unwrap()
        .id;
    book.write(|tx| budget::set_categories(tx, id, &[dist]))
        .unwrap();
    let v = budget::annual(book.conn(), today, id, 2026).unwrap();
    let rows: Vec<AnnualRow> = v.groups.into_iter().flat_map(|g| g.rows).collect();
    assert_eq!(actual(&rows, dist), m("250"));
}

#[test]
fn a_budget_drill_lists_what_its_figure_counts() {
    let mut fx = fx();
    take(&mut fx.book, fx.ira, Target::Account(fx.chk), "1000");
    let div = system(&fx, SystemCategory::Dividends);
    let mut s = settings(ReportKind::ItemizedCategories);
    s.categories = Some(vec![div]);
    let all = lines(&run(&fx, &s)).join("\n");
    assert!(all.contains("| IRA |"), "{all}");
    s.budget_lines = true;
    let budget = lines(&run(&fx, &s)).join("\n");
    assert!(!budget.contains("| IRA |"), "{budget}");
    assert!(budget.contains("| Brokerage |"), "{budget}");
}

#[test]
fn income_reports_with_the_retirement_account_alone_show_no_distribution() {
    let mut fx = fx();
    take(&mut fx.book, fx.ira, Target::Account(fx.chk), "1000");
    let mut s = settings(ReportKind::ItemizedCategories);
    s.accounts = Some(vec![fx.ira]);
    let text = lines(&run(&fx, &s)).join("\n");
    assert!(!text.contains("Retirement Distributions"), "{text}");
}

/// A 529 account with 5,000.00 put in from Checking.
fn education_529(fx: &mut Fx) -> AccountId {
    let plan = fx
        .book
        .account("529 Plan", AccountType::Education529)
        .unwrap();
    let mut put = invest(plan, InvAction::CashIn, "2025-02-01", "5000");
    put.counterpart = Some(Target::Account(fx.chk));
    fx.book.invest(&put).unwrap();
    plan
}

#[test]
fn a_529_withdrawal_to_your_own_account_is_an_education_distribution() {
    let mut fx = fx();
    let plan = education_529(&mut fx);
    take(&mut fx.book, plan, Target::Account(fx.chk), "1200");
    let edu = system(&fx, SystemCategory::EducationDistributions);
    let ret = distribution(&fx);

    let (_, rows) = budget_rows(&mut fx, &[edu, ret]);
    assert_eq!(actual(&rows, edu), m("1200"));
    assert_eq!(actual(&rows, ret), Money::ZERO);

    let mut s = settings(ReportKind::ItemizedCategories);
    s.transfers = true;
    let text = lines(&run(&fx, &s)).join("\n");
    assert!(text.contains("Education Distributions"), "{text}");
    assert!(!text.contains("Retirement Distributions"), "{text}");
    assert!(!text.contains("[529 Plan]"), "{text}");
}

#[test]
fn what_leaves_a_529s_linked_cash_is_an_education_distribution() {
    let mut fx = fx();
    let cash = fx.book.account("529 Cash", AccountType::Savings).unwrap();
    let plan = fx
        .book
        .account("529 Plan", AccountType::Education529)
        .unwrap();
    let mut f = accounts::get(fx.book.conn(), plan).unwrap().fields;
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Linked;
        inv.linked_cash_account = Some(cash);
    }
    fx.book.write(|tx| accounts::update(tx, plan, &f)).unwrap();
    fx.book
        .opening_balance(cash, date("2025-01-01"), m("3000"))
        .unwrap();
    fx.book
        .entry(cash, date("2026-10-06"))
        .amount(m("-400"))
        .transfer(fx.chk)
        .save()
        .unwrap();
    let edu = system(&fx, SystemCategory::EducationDistributions);
    let ret = distribution(&fx);
    let (_, rows) = budget_rows(&mut fx, &[edu, ret]);
    assert_eq!(actual(&rows, edu), m("400"));
    assert_eq!(actual(&rows, ret), Money::ZERO);
}

// ---------------------------------------------------------------------------
// Tax reports, and splits with a sheltered bank account (#150)
// ---------------------------------------------------------------------------

fn tax_line(b: &Book, form: &str, line: &str) -> kansha_core::categories::TaxLineId {
    kansha_core::persistence::reports::tax_lines(b.conn())
        .unwrap()
        .into_iter()
        .find(|t| t.form == form && t.line == line)
        .unwrap()
        .id
}

fn edit(
    b: &mut Book,
    a: AccountId,
    change: impl FnOnce(&mut kansha_core::accounts::AccountFields),
) {
    let mut f = accounts::get(b.conn(), a).unwrap().fields;
    change(&mut f);
    b.write(|tx| accounts::update(tx, a, &f)).unwrap();
}

/// Money out of `a` goes on 1099-R's `line`.
fn map_out(b: &mut Book, a: AccountId, line: &str) {
    let id = tax_line(b, "1099-R", line);
    edit(b, a, |f| f.tax_line_out = Some(id));
}

fn link(b: &mut Book, a: AccountId, cash: AccountId) {
    edit(b, a, |f| {
        if let Some(inv) = f.investment.as_mut() {
            inv.cash_mode = CashMode::Linked;
            inv.linked_cash_account = Some(cash);
        }
    });
}

/// The Tax Schedule's 1099-R lines: (line, total).
fn form_1099r(fx: &Fx, s: &ReportSettings) -> Vec<String> {
    let r = run(fx, s);
    let amount = r.columns.iter().position(|c| c.id == "amount").unwrap();
    r.rows
        .iter()
        .filter(|f| f.label == "1099-R")
        .flat_map(|f| &f.children)
        .map(|l| format!("{} {}", l.label, l.cells[amount]))
        .collect()
}

/// A tax-deferred bank account (an IRA CD).
fn ira_cd(fx: &mut Fx) -> AccountId {
    let cd = fx.book.account("IRA CD", AccountType::Savings).unwrap();
    edit(&mut fx.book, cd, |f| {
        f.tax_treatment = kansha_core::accounts::TaxTreatment::TaxDeferred;
    });
    fx.book
        .opening_balance(cd, date("2025-01-01"), m("5000"))
        .unwrap();
    cd
}

#[test]
fn a_split_deposit_counts_only_what_left_the_sheltered_account() {
    let mut fx = fx();
    let cd = ira_cd(&mut fx);
    map_out(&mut fx.book, cd, "Total IRA taxable distrib.");
    let work = fx.book.category("Work", CategoryKind::Income).unwrap();
    let before = card_data(fx.book.conn(), date("2026-10-13"), 14)
        .unwrap()
        .income;
    fx.book
        .entry(fx.chk, date("2026-10-06"))
        .amount(m("900"))
        .split(Target::Account(cd), m("800"))
        .split(Target::Category(work), m("100"))
        .save()
        .unwrap();
    let dist = distribution(&fx);
    let (_, rows) = budget_rows(&mut fx, &[dist, work]);
    assert_eq!(actual(&rows, dist), m("800"));
    assert_eq!(actual(&rows, work), m("100"));
    let card = card_data(fx.book.conn(), date("2026-10-13"), 14).unwrap();
    assert_eq!(card.income.checked_sub(before), Some(m("900")));
    for kind in [
        ReportKind::IncomeExpense,
        ReportKind::ItemizedCategories,
        ReportKind::IncomeExpensePayee,
    ] {
        let text = lines(&run(&fx, &settings(kind))).join("\n");
        // The Brokerage's 300.00 gain, two 40.00 dividends, and 900.00.
        assert!(text.contains("1280.00"), "{kind:?} {text}");
    }
    assert_eq!(
        form_1099r(&fx, &settings(ReportKind::TaxSchedule)),
        ["Total IRA taxable distrib. 800.00"]
    );
}

#[test]
fn a_split_with_a_sheltered_account_keeps_its_other_lines() {
    let mut fx = fx();
    let cd = ira_cd(&mut fx);
    let sav = fx.book.account("Savings", AccountType::Savings).unwrap();
    let bank_fee = fx.book.category("Bank Fee", CategoryKind::Expense).unwrap();
    // 800.00 from the CD, 300.00 from savings, less a 20.00 fee.
    fx.book
        .entry(fx.chk, date("2026-10-06"))
        .amount(m("1080"))
        .split(Target::Account(cd), m("800"))
        .split(Target::Account(sav), m("300"))
        .split(Target::Category(bank_fee), m("-20"))
        .save()
        .unwrap();
    // Written in the CD: its own fee is not paid out to its owner.
    fx.book
        .entry(cd, date("2026-10-07"))
        .amount(m("-1000"))
        .split(Target::Account(fx.chk), m("-950"))
        .split(Target::Category(bank_fee), m("-50"))
        .save()
        .unwrap();
    let dist = distribution(&fx);
    let (_, rows) = budget_rows(&mut fx, &[dist, bank_fee]);
    assert_eq!(actual(&rows, dist), m("1750"));
    assert_eq!(actual(&rows, bank_fee), m("70"));
    let mut s = settings(ReportKind::ItemizedCategories);
    s.transfers = true;
    let text = lines(&run(&fx, &s)).join("\n");
    // From savings, seen from both sides; the CD's money is only income.
    let transfers = text.split_once("TRANSFERS").unwrap().1;
    assert!(transfers.contains("| Savings |"), "{text}");
    assert_eq!(transfers.matches("300.00").count(), 4, "{text}");
    assert!(!transfers.contains("IRA CD"), "{text}");
}

#[test]
fn tax_withheld_is_part_of_the_distribution_on_1099_r() {
    let mut fx = fx();
    let ira = fx.ira;
    map_out(&mut fx.book, ira, "Total IRA taxable distrib.");
    take(&mut fx.book, ira, Target::Account(fx.chk), "8000");
    let tax = invest(ira, InvAction::TaxWithholding, "2026-10-06", "2000");
    fx.book.invest(&tax).unwrap();
    // State tax goes to a category on 1099-R's state line.
    let state = fx
        .book
        .category("State Withheld", CategoryKind::Expense)
        .unwrap();
    let line = tax_line(&fx.book, "1099-R", "IRA state tax withheld");
    let mut f = categories::get(fx.book.conn(), state).unwrap().fields;
    f.tax_line = Some(line);
    fx.book
        .write(|tx| categories::update(tx, state, &f))
        .unwrap();
    let mut tax = invest(ira, InvAction::TaxWithholding, "2026-10-06", "500");
    tax.counterpart = Some(Target::Category(state));
    let saved = fx.book.invest(&tax).unwrap();
    assert_eq!(saved.to_input().counterpart, tax.counterpart);
    let want = [
        "Total IRA taxable distrib. 10500.00",
        "IRA federal tax withheld -2000.00",
        "IRA state tax withheld -500.00",
    ];
    assert_eq!(form_1099r(&fx, &settings(ReportKind::TaxSchedule)), want);
    let text = lines(&run(&fx, &settings(ReportKind::TaxSummary))).join("\n");
    assert!(
        text.contains("8000.00") && text.contains("-2000.00"),
        "{text}"
    );
    // The spending reports agree.
    let dist = distribution(&fx);
    let (_, rows) = budget_rows(&mut fx, &[dist]);
    assert_eq!(actual(&rows, dist), m("10500"));
}

#[test]
fn tax_withheld_from_a_401k_with_linked_cash_is_on_the_pension_lines() {
    let mut fx = fx();
    let plan = fx
        .book
        .account("401k", AccountType::Retirement401k)
        .unwrap();
    let cash = fx.book.account("401k Cash", AccountType::Savings).unwrap();
    link(&mut fx.book, plan, cash);
    fx.book
        .opening_balance(cash, date("2025-01-01"), m("5000"))
        .unwrap();
    map_out(&mut fx.book, plan, "Total pension taxable distrib.");
    fx.book
        .entry(cash, date("2026-10-06"))
        .amount(m("-800"))
        .transfer(fx.chk)
        .save()
        .unwrap();
    let tax = invest(plan, InvAction::TaxWithholding, "2026-10-06", "200");
    fx.book.invest(&tax).unwrap();
    let want = [
        "Total pension taxable distrib. 1000.00",
        "Pension federal tax withheld -200.00",
    ];
    assert_eq!(form_1099r(&fx, &settings(ReportKind::TaxSchedule)), want);
}

#[test]
fn a_rollover_between_sheltered_accounts_is_on_no_tax_line() {
    let mut fx = fx();
    let (ira, hsa) = (fx.ira, fx.hsa);
    map_out(&mut fx.book, ira, "Total IRA taxable distrib.");
    let second = fx
        .book
        .account("IRA 2", AccountType::TraditionalIra)
        .unwrap();
    let put = tax_line(&fx.book, "Form 1040", "IRA contribution, self");
    edit(&mut fx.book, second, |f| f.tax_line_in = Some(put));
    take(&mut fx.book, ira, Target::Account(second), "5000");
    take(&mut fx.book, ira, Target::Account(hsa), "100");
    for kind in [ReportKind::TaxSchedule, ReportKind::TaxSummary] {
        let text = lines(&run(&fx, &settings(kind))).join("\n");
        assert!(!text.contains("5000.00"), "{text}");
        assert!(!text.contains("[IRA"), "{text}");
    }
    // To a donor advised fund it is a distribution (INV-076).
    let daf = fx
        .book
        .account("DAF", AccountType::DonorAdvisedFund)
        .unwrap();
    take(&mut fx.book, ira, Target::Account(daf), "700");
    assert_eq!(
        form_1099r(&fx, &settings(ReportKind::TaxSchedule)),
        ["Total IRA taxable distrib. 700.00"]
    );
}

#[test]
fn an_iras_income_is_never_taxable_whatever_accounts_are_chosen() {
    let mut fx = fx();
    let cash = fx.book.account("Roth Cash", AccountType::Savings).unwrap();
    let roth = fx.roth;
    link(&mut fx.book, roth, cash);
    let interest = system(&fx, SystemCategory::Interest);
    fx.book
        .entry(cash, date("2026-10-01"))
        .amount(m("77.77"))
        .category(interest)
        .save()
        .unwrap();
    fx.book
        .invest(&invest(roth, InvAction::Interest, "2026-10-02", "55.55"))
        .unwrap();
    for accounts in [None, Some(vec![cash]), Some(vec![roth])] {
        for kind in [ReportKind::TaxSchedule, ReportKind::TaxSummary] {
            let mut s = settings(kind);
            s.accounts = accounts.clone();
            let text = lines(&run(&fx, &s)).join("\n");
            assert!(!text.contains("77.77"), "{accounts:?} {text}");
            assert!(!text.contains("55.55"), "{accounts:?} {text}");
        }
    }
}
