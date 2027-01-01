//! Qualified charitable distributions (INV-075) and money from a
//! retirement account to a donor advised fund (INV-076).

use kansha_core::accounts::{AccountId, AccountType, CashMode};
use kansha_core::budget::{self, AnnualRow};
use kansha_core::categories::{CategoryId, CategoryKind, SystemCategory};
use kansha_core::invest::{InvAction, InvInput};
use kansha_core::ledger::{self, EntryWarning, Target};
use kansha_core::persistence::{accounts, categories, invest as repo, reports as tax};
use kansha_core::reports::{self, DatePreset, DateRange, Report, ReportKind, ReportSettings, Row};
use kansha_core::securities::SecurityType;
use kansha_core::testkit::Book;
use kansha_core::{Clock, Money, Quantity};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

struct Fx {
    book: Book,
    chk: AccountId,
    ira: AccountId,
    roth: AccountId,
    brk: AccountId,
    daf: AccountId,
    /// The DAF's linked cash account.
    daf_cash: AccountId,
    charity: CategoryId,
}

fn link(book: &mut Book, inv: AccountId, cash: AccountId) {
    let mut f = accounts::get(book.conn(), inv).unwrap().fields;
    if let Some(i) = f.investment.as_mut() {
        i.cash_mode = CashMode::Linked;
        i.linked_cash_account = Some(cash);
    }
    book.write(|tx| accounts::update(tx, inv, &f)).unwrap();
}

fn cash_in(book: &mut Book, a: AccountId, amount: &str) {
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    let mut i = InvInput::new(a, InvAction::CashIn, date("2025-01-02"));
    i.amount = Some(m(amount));
    i.counterpart = Some(Target::Category(opening));
    book.invest(&i).unwrap();
}

/// An IRA, a Roth IRA, and a brokerage account with 10,000.00 cash each;
/// a DAF keeping its cash in "DAF Cash"; a Charity category on Schedule
/// A's cash contributions line.
fn fx() -> Fx {
    let mut book = Book::new(date("2026-10-13")).unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    let ira = book.account("IRA", AccountType::TraditionalIra).unwrap();
    let roth = book.account("Roth", AccountType::RothIra).unwrap();
    let brk = book.account("Brokerage", AccountType::Brokerage).unwrap();
    let daf_cash = book.account("DAF Cash", AccountType::Savings).unwrap();
    let daf = book.account("DAF", AccountType::DonorAdvisedFund).unwrap();
    link(&mut book, daf, daf_cash);
    for a in [ira, roth, brk] {
        cash_in(&mut book, a, "10000");
    }
    book.opening_balance(chk, date("2025-01-01"), m("5000"))
        .unwrap();
    let charity = book.category("Charity", CategoryKind::Expense).unwrap();
    let line = tax::tax_lines(book.conn())
        .unwrap()
        .into_iter()
        .find(|t| t.form == "Schedule A" && t.line == "Cash charity contributions")
        .unwrap()
        .id;
    let mut f = categories::get(book.conn(), charity).unwrap().fields;
    f.tax_line = Some(line);
    f.tax_related = true;
    book.write(|tx| categories::update(tx, charity, &f))
        .unwrap();
    Fx {
        book,
        chk,
        ira,
        roth,
        brk,
        daf,
        daf_cash,
        charity,
    }
}

fn qcd(a: AccountId, to: Option<Target>, amount: &str) -> InvInput {
    let mut i = InvInput::new(a, InvAction::Qcd, date("2026-10-06"));
    i.amount = Some(m(amount));
    i.counterpart = to;
    i.memo = "Food Bank".into();
    i
}

fn err(b: &mut Book, i: &InvInput) -> String {
    b.invest(i).unwrap_err().to_string()
}

// ---------------------------------------------------------------------------
// Entering a QCD
// ---------------------------------------------------------------------------

/// covers: INV-075
#[test]
fn a_qcd_pays_the_charity_from_the_iras_cash() {
    let mut fx = fx();
    let t = fx
        .book
        .invest(&qcd(fx.ira, Some(Target::Category(fx.charity)), "2000"))
        .unwrap();
    assert_eq!(
        repo::cash_balance(fx.book.conn(), fx.ira, None).unwrap(),
        m("8000")
    );
    assert_eq!(InvAction::Qcd.label(), "QCD");
    let back = t.to_input();
    assert_eq!(back.counterpart, Some(Target::Category(fx.charity)));
    assert_eq!(back.amount, Some(m("2000")));
}

#[test]
fn a_qcd_names_the_charity_as_its_payee() {
    let mut fx = fx();
    let bank = fx.book.payee("Food Bank").unwrap();
    let mut i = qcd(fx.ira, Some(Target::Category(fx.charity)), "2000");
    i.payee = Some(bank);
    let t = fx.book.invest(&i).unwrap();
    assert_eq!(t.txn.payee, Some(bank));
    assert_eq!(t.to_input().payee, Some(bank));
    let today = fx.book.clock().today();
    let reg = kansha_core::invest::register(fx.book.conn(), fx.ira, today).unwrap();
    let row = reg
        .rows
        .iter()
        .find(|r| r.action == InvAction::Qcd)
        .unwrap();
    assert_eq!(row.payee, Some(bank));
    let payees = text(&run(&fx, &settings(ReportKind::ItemizedPayees)));
    assert!(payees.contains("Food Bank"), "{payees}");
}

#[test]
fn cash_out_to_a_charity_takes_no_payee() {
    let mut fx = fx();
    let bank = fx.book.payee("Food Bank").unwrap();
    let mut i = InvInput::new(fx.ira, InvAction::CashOut, date("2026-10-06"));
    i.amount = Some(m("100"));
    i.counterpart = Some(Target::Category(fx.charity));
    i.payee = Some(bank);
    let e = err(&mut fx.book, &i);
    assert!(e.contains("Cash out takes a payee only with"), "{e}");
}

#[test]
fn a_qcd_is_entered_in_a_traditional_ira() {
    let mut fx = fx();
    let to = Some(Target::Category(fx.charity));
    for a in [fx.roth, fx.brk] {
        let e = err(&mut fx.book, &qcd(a, to, "100"));
        assert!(e.contains("traditional IRA"), "{e}");
    }
}

#[test]
fn a_qcd_goes_to_a_category_not_an_account() {
    let mut fx = fx();
    let e = err(&mut fx.book, &qcd(fx.ira, None, "100"));
    assert!(e.contains("category"), "{e}");
    let e = err(
        &mut fx.book,
        &qcd(fx.ira, Some(Target::Account(fx.daf_cash)), "100"),
    );
    assert!(e.contains("category"), "{e}");
}

#[test]
fn a_qcd_takes_no_security_or_shares() {
    let mut fx = fx();
    let vti = fx.book.security("Total", "VTI", SecurityType::Etf).unwrap();
    let mut i = qcd(fx.ira, Some(Target::Category(fx.charity)), "100");
    i.security = Some(vti);
    let e = err(&mut fx.book, &i);
    assert!(e.contains("QCD takes no security"), "{e}");
    let mut i = qcd(fx.ira, Some(Target::Category(fx.charity)), "100");
    i.quantity = Some("1".parse::<Quantity>().unwrap());
    let e = err(&mut fx.book, &i);
    assert!(e.contains("QCD takes no shares"), "{e}");
}

#[test]
fn a_qcd_works_with_linked_cash() {
    let mut fx = fx();
    let ira_cash = fx.book.account("IRA Cash", AccountType::Savings).unwrap();
    let ira2 = fx
        .book
        .account("IRA 2", AccountType::TraditionalIra)
        .unwrap();
    link(&mut fx.book, ira2, ira_cash);
    fx.book
        .opening_balance(ira_cash, date("2025-01-01"), m("3000"))
        .unwrap();
    fx.book
        .invest(&qcd(ira2, Some(Target::Category(fx.charity)), "500"))
        .unwrap();
    assert_eq!(fx.book.balance(ira_cash).unwrap(), m("2500"));
}

// ---------------------------------------------------------------------------
// Reports
// ---------------------------------------------------------------------------

fn settings(kind: ReportKind) -> ReportSettings {
    let mut s = ReportSettings::defaults(kind);
    s.range = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2026-01-01")),
        to: Some(date("2026-12-31")),
    };
    s
}

fn run(fx: &Fx, s: &ReportSettings) -> Report {
    reports::run(fx.book.conn(), s, date("2026-12-31")).unwrap()
}

fn text(r: &Report) -> String {
    fn walk(rows: &[Row], out: &mut Vec<String>) {
        for row in rows {
            out.push(format!("{} | {}", row.label, row.cells.join(" | ")));
            walk(&row.children, out);
        }
    }
    let mut out = Vec::new();
    walk(&r.rows, &mut out);
    out.join("\n")
}

/// The Tax Schedule's lines on `form`: (line, total).
fn form_lines(fx: &Fx, form: &str) -> Vec<(String, String)> {
    let r = run(fx, &settings(ReportKind::TaxSchedule));
    let amount = r.columns.iter().position(|c| c.id == "amount").unwrap();
    r.rows
        .iter()
        .filter(|f| f.label == form)
        .flat_map(|f| &f.children)
        .map(|l| (l.label.clone(), l.cells[amount].clone()))
        .collect()
}

fn budget_actuals(fx: &mut Fx, cats: &[CategoryId]) -> Vec<Money> {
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
    let rows: Vec<AnnualRow> = v.groups.into_iter().flat_map(|g| g.rows).collect();
    cats.iter()
        .map(|c| {
            rows.iter()
                .find(|r| r.category == Some(*c))
                .map_or(Money::ZERO, |r| r.year.actual)
        })
        .collect()
}

fn system(fx: &Fx, s: SystemCategory) -> CategoryId {
    categories::system(fx.book.conn(), s).unwrap().id
}

#[test]
fn a_qcd_is_charity_spending_not_income() {
    let mut fx = fx();
    fx.book
        .invest(&qcd(fx.ira, Some(Target::Category(fx.charity)), "2000"))
        .unwrap();
    let dist = system(&fx, SystemCategory::RetirementDistributions);
    let charity = fx.charity;
    assert_eq!(
        budget_actuals(&mut fx, &[charity, dist]),
        [m("2000"), Money::ZERO]
    );
    let all = text(&run(&fx, &settings(ReportKind::IncomeExpense)));
    assert!(!all.contains("Retirement Distributions"), "{all}");
    assert!(all.contains("Charity"), "{all}");
}

#[test]
fn the_tax_schedule_lists_a_qcd_on_1099_r_and_not_schedule_a() {
    let mut fx = fx();
    fx.book
        .invest(&qcd(fx.ira, Some(Target::Category(fx.charity)), "2000"))
        .unwrap();
    // A gift from checking is on Schedule A.
    fx.book
        .entry(fx.chk, date("2026-10-07"))
        .amount(m("-150"))
        .category(fx.charity)
        .save()
        .unwrap();
    assert_eq!(
        form_lines(&fx, "1099-R"),
        [(
            "Qualified charitable distrib.".to_string(),
            "2000.00".to_string()
        )]
    );
    assert_eq!(
        form_lines(&fx, "Schedule A"),
        [(
            "Cash charity contributions".to_string(),
            "-150.00".to_string()
        )]
    );
}

#[test]
fn the_tax_schedule_leaves_out_a_qcd_from_an_account_left_out() {
    let mut fx = fx();
    fx.book
        .invest(&qcd(fx.ira, Some(Target::Category(fx.charity)), "2000"))
        .unwrap();
    let mut s = settings(ReportKind::TaxSchedule);
    s.accounts = Some(vec![fx.chk]);
    let all = text(&run(&fx, &s));
    assert!(!all.contains("Qualified charitable"), "{all}");
}

// ---------------------------------------------------------------------------
// Retirement account to a DAF
// ---------------------------------------------------------------------------

/// covers: INV-076
#[test]
fn cash_from_an_ira_to_a_daf_is_a_taxable_distribution() {
    let mut fx = fx();
    let mut i = InvInput::new(fx.ira, InvAction::CashOut, date("2026-10-06"));
    i.amount = Some(m("1000"));
    i.counterpart = Some(Target::Account(fx.daf_cash));
    fx.book.invest(&i).unwrap();
    let dist = system(&fx, SystemCategory::RetirementDistributions);
    assert_eq!(budget_actuals(&mut fx, &[dist]), [m("1000")]);
}

#[test]
fn a_register_transfer_from_ira_cash_to_daf_cash_is_a_distribution() {
    let mut fx = fx();
    let ira_cash = fx.book.account("IRA Cash", AccountType::Savings).unwrap();
    let ira2 = fx
        .book
        .account("IRA 2", AccountType::TraditionalIra)
        .unwrap();
    link(&mut fx.book, ira2, ira_cash);
    fx.book
        .opening_balance(ira_cash, date("2025-01-01"), m("3000"))
        .unwrap();
    fx.book
        .entry(ira_cash, date("2026-10-06"))
        .amount(m("-400"))
        .transfer(fx.daf_cash)
        .save()
        .unwrap();
    let dist = system(&fx, SystemCategory::RetirementDistributions);
    assert_eq!(budget_actuals(&mut fx, &[dist]), [m("400")]);
}

#[test]
fn a_gift_from_taxable_money_to_a_daf_is_not_income() {
    let mut fx = fx();
    let mut i = InvInput::new(fx.brk, InvAction::CashOut, date("2026-10-06"));
    i.amount = Some(m("1000"));
    i.counterpart = Some(Target::Account(fx.daf_cash));
    fx.book.invest(&i).unwrap();
    fx.book
        .entry(fx.chk, date("2026-10-07"))
        .amount(m("-300"))
        .transfer(fx.daf_cash)
        .save()
        .unwrap();
    let dist = system(&fx, SystemCategory::RetirementDistributions);
    assert_eq!(budget_actuals(&mut fx, &[dist]), [Money::ZERO]);
}

// ---------------------------------------------------------------------------
// Warnings
// ---------------------------------------------------------------------------

fn entry_warns(fx: &Fx, from: AccountId, to: AccountId, amount: &str) -> bool {
    let e = ledger::Entry::new(from, date("2026-10-06"), m(amount))
        .line(Target::Account(to), m(amount));
    ledger::entry_warnings(fx.book.conn(), date("2026-10-06"), &e, None)
        .unwrap()
        .contains(&EntryWarning::RetirementToDaf)
}

fn inv_warns(fx: &Fx, i: &InvInput) -> bool {
    ledger::investment_warnings(fx.book.conn(), i)
        .unwrap()
        .contains(&EntryWarning::RetirementToDaf)
}

#[test]
fn the_register_warns_of_money_from_retirement_cash_to_a_daf() {
    let mut fx = fx();
    let ira_cash = fx.book.account("IRA Cash", AccountType::Savings).unwrap();
    let hsa_cash = fx.book.account("HSA Cash", AccountType::Savings).unwrap();
    let ira2 = fx
        .book
        .account("IRA 2", AccountType::TraditionalIra)
        .unwrap();
    let hsa = fx.book.account("HSA", AccountType::Hsa).unwrap();
    link(&mut fx.book, ira2, ira_cash);
    link(&mut fx.book, hsa, hsa_cash);
    // Written in either register.
    assert!(entry_warns(&fx, ira_cash, fx.daf_cash, "-400"));
    assert!(entry_warns(&fx, fx.daf_cash, ira_cash, "400"));
    assert!(entry_warns(&fx, hsa_cash, fx.daf_cash, "-400"));
    // Back the other way, or from taxable money: no warning.
    assert!(!entry_warns(&fx, ira_cash, fx.daf_cash, "400"));
    assert!(!entry_warns(&fx, fx.chk, fx.daf_cash, "-400"));
}

#[test]
fn the_investment_form_warns_of_money_from_retirement_to_a_daf() {
    let mut fx = fx();
    let vti = fx.book.security("Total", "VTI", SecurityType::Etf).unwrap();
    let ira_cash = fx.book.account("IRA Cash", AccountType::Savings).unwrap();
    let ira2 = fx
        .book
        .account("IRA 2", AccountType::TraditionalIra)
        .unwrap();
    link(&mut fx.book, ira2, ira_cash);
    let daf2 = fx
        .book
        .account("DAF 2", AccountType::DonorAdvisedFund)
        .unwrap();

    let mut out = InvInput::new(fx.ira, InvAction::CashOut, date("2026-10-06"));
    out.amount = Some(m("1000"));
    out.counterpart = Some(Target::Account(fx.daf_cash));
    assert!(inv_warns(&fx, &out));
    out.account = fx.brk;
    assert!(!inv_warns(&fx, &out));

    let mut put = InvInput::new(daf2, InvAction::CashIn, date("2026-10-06"));
    put.amount = Some(m("1000"));
    put.counterpart = Some(Target::Account(ira_cash));
    assert!(inv_warns(&fx, &put));
    put.counterpart = Some(Target::Account(fx.chk));
    assert!(!inv_warns(&fx, &put));

    let mut moved = InvInput::new(fx.ira, InvAction::TransferShares, date("2026-10-06"));
    moved.security = Some(vti);
    moved.quantity = Some("1".parse::<Quantity>().unwrap());
    moved.to_account = Some(fx.daf);
    assert!(inv_warns(&fx, &moved));
    moved.account = fx.brk;
    assert!(!inv_warns(&fx, &moved));

    // A QCD goes to a charity, not a DAF: no warning.
    let q = qcd(fx.ira, Some(Target::Category(fx.charity)), "100");
    assert!(!inv_warns(&fx, &q));
}

#[test]
fn an_edit_changes_or_clears_the_charity() {
    let mut f = fx();
    let (a, b) = (
        f.book.payee("Food Bank").unwrap(),
        f.book.payee("Red Cross").unwrap(),
    );
    let mut i = InvInput::new(f.ira, InvAction::Qcd, date("2026-10-06"));
    i.amount = Some(m("500"));
    i.counterpart = Some(Target::Category(f.charity));
    i.payee = Some(a);
    let id = f.book.invest(&i).unwrap().txn.id;
    i.payee = Some(b);
    f.book
        .write(|tx| kansha_core::invest::update(tx, id, &i, false))
        .unwrap();
    assert_eq!(f.book.txn(id).unwrap().payee, Some(b));
    let mut out = InvInput::new(f.ira, InvAction::CashOut, date("2026-10-06"));
    out.amount = Some(m("500"));
    out.counterpart = Some(Target::Category(f.charity));
    f.book
        .write(|tx| kansha_core::invest::update(tx, id, &out, false))
        .unwrap();
    assert_eq!(f.book.txn(id).unwrap().payee, None);
}
