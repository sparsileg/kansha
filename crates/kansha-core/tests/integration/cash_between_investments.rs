//! Cash out and Cash in between two investment accounts that keep their
//! own cash (INV-300, #100): a rollover, not income.

use kansha_core::accounts::{AccountId, AccountType, CashMode};
use kansha_core::budget::{self, AnnualRow};
use kansha_core::categories::{CategoryId, SystemCategory};
use kansha_core::invest::{self, InvAction, InvInput};
use kansha_core::ledger::Target;
use kansha_core::persistence::{accounts, categories, invest as repo};
use kansha_core::testkit::Book;
use kansha_core::{Clock, Money};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

struct Fx {
    book: Book,
    ira: AccountId,
    ira2: AccountId,
    roth: AccountId,
    brk: AccountId,
    /// An IRA keeping its cash in "IRA Cash".
    linked: AccountId,
}

/// Three IRAs and a brokerage account with 10,000.00 cash each (one of
/// the IRAs keeps its cash in a savings account).
fn fx() -> Fx {
    let mut book = Book::new(date("2026-10-13")).unwrap();
    let ira = book.account("IRA", AccountType::TraditionalIra).unwrap();
    let ira2 = book.account("IRA 2", AccountType::TraditionalIra).unwrap();
    let roth = book.account("Roth", AccountType::RothIra).unwrap();
    let brk = book.account("Brokerage", AccountType::Brokerage).unwrap();
    let cash = book.account("IRA Cash", AccountType::Savings).unwrap();
    let linked = book
        .account("Linked IRA", AccountType::TraditionalIra)
        .unwrap();
    let mut f = accounts::get(book.conn(), linked).unwrap().fields;
    if let Some(i) = f.investment.as_mut() {
        i.cash_mode = CashMode::Linked;
        i.linked_cash_account = Some(cash);
    }
    book.write(|tx| accounts::update(tx, linked, &f)).unwrap();
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    for a in [ira, ira2, roth, brk] {
        let mut i = InvInput::new(a, InvAction::CashIn, date("2025-01-02"));
        i.amount = Some(m("10000"));
        i.counterpart = Some(Target::Category(opening));
        book.invest(&i).unwrap();
    }
    Fx {
        book,
        ira,
        ira2,
        roth,
        brk,
        linked,
    }
}

fn cash(action: InvAction, a: AccountId, other: AccountId, amount: &str) -> InvInput {
    let mut i = InvInput::new(a, action, date("2026-10-06"));
    i.amount = Some(m(amount));
    i.counterpart = Some(Target::Account(other));
    i
}

fn balance(fx: &Fx, a: AccountId) -> Money {
    repo::cash_balance(fx.book.conn(), a, None).unwrap()
}

fn distributions(fx: &mut Fx) -> Money {
    let dist = categories::system(fx.book.conn(), SystemCategory::RetirementDistributions)
        .unwrap()
        .id;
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
    let cats: [CategoryId; 1] = [dist];
    fx.book
        .write(|tx| budget::set_categories(tx, id, &cats))
        .unwrap();
    let v = budget::annual(fx.book.conn(), today, id, 2026).unwrap();
    let rows: Vec<AnnualRow> = v.groups.into_iter().flat_map(|g| g.rows).collect();
    rows.iter()
        .find(|r| r.category == Some(dist))
        .map_or(Money::ZERO, |r| r.year.actual)
}

#[test]
fn cash_out_to_another_ira_moves_the_cash_and_is_not_income() {
    let mut fx = fx();
    let t = fx
        .book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.ira2, "1000"))
        .unwrap();
    assert_eq!(balance(&fx, fx.ira), m("9000"));
    assert_eq!(balance(&fx, fx.ira2), m("11000"));
    assert_eq!(distributions(&mut fx), Money::ZERO);
    // Opened again for editing, it is the same entry.
    let back = t.to_input();
    assert_eq!(back.counterpart, Some(Target::Account(fx.ira2)));
    assert_eq!(back.to_account, None);
    assert_eq!(back.amount, Some(m("1000")));
}

#[test]
fn both_registers_show_the_move() {
    let mut fx = fx();
    let t = fx
        .book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.ira2, "1000"))
        .unwrap();
    let today = fx.book.clock().today();
    let conn = fx.book.conn();
    let out = invest::register(conn, fx.ira, today).unwrap();
    let row = out.rows.iter().find(|r| r.txn_id == t.txn.id).unwrap();
    assert_eq!(row.action_label, "Cash out");
    assert_eq!(row.amount, m("-1000"));
    assert_eq!(row.other_account, Some(fx.ira2));
    assert!(!row.incoming);

    let into = invest::register(conn, fx.ira2, today).unwrap();
    let row = into.rows.iter().find(|r| r.txn_id == t.txn.id).unwrap();
    assert_eq!(row.action_label, "Cash in");
    assert_eq!(row.amount, m("1000"));
    assert_eq!(row.other_account, Some(fx.ira));
    assert_eq!(row.cash_balance, Some(m("11000")));
    assert!(row.incoming);
    assert_eq!(into.cash, Some(m("11000")));
}

#[test]
fn cash_in_from_another_ira_shows_as_cash_out_there() {
    let mut fx = fx();
    let t = fx
        .book
        .invest(&cash(InvAction::CashIn, fx.ira2, fx.ira, "400"))
        .unwrap();
    assert_eq!(balance(&fx, fx.ira), m("9600"));
    assert_eq!(balance(&fx, fx.ira2), m("10400"));
    let today = fx.book.clock().today();
    let r = invest::register(fx.book.conn(), fx.ira, today).unwrap();
    let row = r.rows.iter().find(|r| r.txn_id == t.txn.id).unwrap();
    assert_eq!(row.action_label, "Cash out");
    assert_eq!(row.amount, m("-400"));
    assert_eq!(row.other_account, Some(fx.ira2));
    assert_eq!(distributions(&mut fx), Money::ZERO);
}

#[test]
fn a_changed_or_deleted_move_follows_in_both_accounts() {
    let mut fx = fx();
    let t = fx
        .book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.ira2, "1000"))
        .unwrap();
    let id = t.txn.id;
    let mut i = t.to_input();
    i.amount = Some(m("250"));
    fx.book
        .write(|tx| invest::update(tx, id, &i, false))
        .unwrap();
    assert_eq!(balance(&fx, fx.ira), m("9750"));
    assert_eq!(balance(&fx, fx.ira2), m("10250"));
    fx.book.write(|tx| invest::delete(tx, id, false)).unwrap();
    assert_eq!(balance(&fx, fx.ira2), m("10000"));
    let today = fx.book.clock().today();
    let r = invest::register(fx.book.conn(), fx.ira2, today).unwrap();
    assert!(r.rows.iter().all(|r| r.txn_id != id));
}

#[test]
fn cash_from_an_ira_to_a_brokerage_account_is_a_distribution() {
    let mut fx = fx();
    fx.book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.brk, "1000"))
        .unwrap();
    assert_eq!(balance(&fx, fx.brk), m("11000"));
    assert_eq!(distributions(&mut fx), m("1000"));
}

#[test]
fn performance_counts_the_move_as_money_out_and_in() {
    let mut fx = fx();
    fx.book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.ira2, "1000"))
        .unwrap();
    let conn = fx.book.conn();
    let (from, to) = (date("2026-01-01"), date("2026-12-31"));
    let a = invest::account_period(conn, fx.ira, from, to).unwrap();
    let b = invest::account_period(conn, fx.ira2, from, to).unwrap();
    let day = date("2026-10-06");
    assert_eq!(a.total.flows.get(&day), Some(&m("-1000")));
    assert_eq!(b.total.flows.get(&day), Some(&m("1000")));
}

#[test]
fn pre_tax_cash_into_a_roth_ira_is_a_roth_conversion() {
    let mut fx = fx();
    let e = fx
        .book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.roth, "1000"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("Roth conversion"), "{e}");
    let e = fx
        .book
        .invest(&cash(InvAction::CashIn, fx.roth, fx.ira, "1000"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("Roth conversion"), "{e}");
}

#[test]
fn an_account_keeping_its_cash_elsewhere_is_refused_by_name() {
    let mut fx = fx();
    let e = fx
        .book
        .invest(&cash(InvAction::CashOut, fx.ira, fx.linked, "1000"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("IRA Cash"), "{e}");
}

#[test]
fn shares_cannot_be_given_to_an_investment_account() {
    let mut fx = fx();
    let s = fx
        .book
        .security(
            "Fund",
            "FND",
            kansha_core::securities::SecurityType::MutualFund,
        )
        .unwrap();
    let mut buy = InvInput::new(fx.brk, InvAction::Buy, date("2026-10-01"));
    buy.security = Some(s);
    buy.quantity = Some("10".parse().unwrap());
    buy.price = Some("10".parse().unwrap());
    buy.amount = Some(m("100"));
    fx.book.invest(&buy).unwrap();
    let mut gift = InvInput::new(fx.brk, InvAction::SharesRemoved, date("2026-10-06"));
    gift.security = Some(s);
    gift.quantity = Some("1".parse().unwrap());
    gift.price = Some("10".parse().unwrap());
    gift.counterpart = Some(Target::Account(fx.ira));
    let e = fx.book.invest(&gift).unwrap_err().to_string();
    assert!(e.contains("Transfer shares"), "{e}");
}
