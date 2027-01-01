//! The payee of cash moved between an investment account and a checking
//! or savings account (INV-300, #175).

use kansha_core::accounts::{AccountId, AccountType};
use kansha_core::categories::PayeeId;
use kansha_core::invest::{self, InvAction, InvInput, InvTxn};
use kansha_core::ledger::{self, SearchQuery, Target};
use kansha_core::reports::{self, DatePreset, DateRange, ReportKind, ReportSettings, Row};
use kansha_core::testkit::Book;
use kansha_core::{Clock, Money};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

struct Fx {
    book: Book,
    brk: AccountId,
    sav: AccountId,
    payee: PayeeId,
}

/// A brokerage account and a savings account with 5,000.00 each.
fn fx() -> Fx {
    let mut book = Book::new(date("2026-10-13")).unwrap();
    let sav = book.account("Savings", AccountType::Savings).unwrap();
    let brk = book.account("Brokerage", AccountType::Brokerage).unwrap();
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    book.opening_balance(sav, date("2026-01-01"), m("5000"))
        .unwrap();
    book.invest(&cash(
        brk,
        InvAction::CashIn,
        Target::Category(opening),
        "5000",
    ))
    .unwrap();
    let payee = book.payee("Example Brokers").unwrap();
    Fx {
        book,
        brk,
        sav,
        payee,
    }
}

fn cash(a: AccountId, action: InvAction, other: Target, amount: &str) -> InvInput {
    let mut i = InvInput::new(a, action, date("2026-03-02"));
    i.amount = Some(m(amount));
    i.counterpart = Some(other);
    i
}

fn with(mut i: InvInput, payee: PayeeId) -> InvInput {
    i.payee = Some(payee);
    i
}

fn update(book: &mut Book, t: &InvTxn, i: &InvInput) -> InvTxn {
    book.write(|tx| invest::update(tx, t.txn.id, i, false))
        .unwrap()
}

#[test]
fn cash_moved_to_or_from_a_bank_account_may_name_a_payee() {
    let mut fx = fx();
    let chk = fx.book.account("Checking", AccountType::Checking).unwrap();
    for (action, other) in [
        (InvAction::CashOut, fx.sav),
        (InvAction::CashIn, fx.sav),
        (InvAction::CashOut, chk),
        (InvAction::CashIn, chk),
    ] {
        let i = with(
            cash(fx.brk, action, Target::Account(other), "100"),
            fx.payee,
        );
        let t = fx.book.invest(&i).unwrap();
        assert_eq!(t.txn.payee, Some(fx.payee));
        assert_eq!(t.to_input(), i);
        // Both registers have it.
        let today = fx.book.clock().today();
        let reg = invest::register(fx.book.conn(), fx.brk, today).unwrap();
        let row = reg.rows.iter().find(|r| r.txn_id == t.txn.id).unwrap();
        assert_eq!(row.payee, Some(fx.payee));
        let bank = ledger::get(fx.book.conn(), t.txn.id).unwrap();
        assert_eq!(bank.payee, Some(fx.payee));
        assert!(bank.posting_for(other).is_some());
    }
}

#[test]
fn a_transfers_payee_can_be_changed_and_cleared() {
    let mut fx = fx();
    let plain = cash(fx.brk, InvAction::CashOut, Target::Account(fx.sav), "100");
    let t = fx.book.invest(&plain).unwrap();
    assert_eq!(t.txn.payee, None);
    let t = update(&mut fx.book, &t, &with(plain.clone(), fx.payee));
    assert_eq!(t.txn.payee, Some(fx.payee));
    let other = fx.book.payee("Example Bank").unwrap();
    let t = update(&mut fx.book, &t, &with(plain.clone(), other));
    assert_eq!(t.txn.payee, Some(other));
    let t = update(&mut fx.book, &t, &plain);
    assert_eq!(t.txn.payee, None);
}

#[test]
fn no_other_cash_or_action_takes_a_payee() {
    let mut fx = fx();
    let ira = fx.book.account("Other", AccountType::Brokerage).unwrap();
    let card = fx.book.account("Card", AccountType::CreditCard).unwrap();
    let opening = fx.book.find_category("Opening Balance").unwrap().unwrap();
    for other in [
        Target::Account(ira),
        Target::Account(card),
        Target::Category(opening),
    ] {
        for action in [InvAction::CashIn, InvAction::CashOut] {
            let i = with(cash(fx.brk, action, other, "100"), fx.payee);
            let e = fx.book.invest(&i).unwrap_err().to_string();
            assert!(
                e.contains("takes a payee only with a checking or savings account"),
                "{e}"
            );
        }
    }
    for action in [InvAction::Interest, InvAction::MiscIncome, InvAction::Fee] {
        let mut i = InvInput::new(fx.brk, action, date("2026-03-02"));
        i.amount = Some(m("10"));
        i.payee = Some(fx.payee);
        let e = fx.book.invest(&i).unwrap_err().to_string();
        assert!(e.contains("takes no payee"), "{e}");
    }
}

#[test]
fn edit_find_finds_a_transfer_by_its_payee() {
    let mut fx = fx();
    let i = cash(fx.brk, InvAction::CashOut, Target::Account(fx.sav), "100");
    let t = fx.book.invest(&with(i, fx.payee)).unwrap();
    let found = ledger::search(
        fx.book.conn(),
        &SearchQuery {
            text: "example brok".into(),
            account: Some(fx.sav),
            limit: 10,
        },
    )
    .unwrap();
    assert_eq!(found.total, 1);
    assert_eq!(found.rows[0].txn_id, t.txn.id);
}

/// Every row's figures, without its label or the transactions under it.
fn figures(book: &Book, kind: ReportKind) -> Vec<Vec<String>> {
    fn walk(rows: &[Row], out: &mut Vec<Vec<String>>) {
        for r in rows {
            out.push(r.cells.iter().filter(|c| is_amount(c)).cloned().collect());
            walk(&r.children, out);
        }
    }
    fn is_amount(c: &str) -> bool {
        c.parse::<Money>().is_ok()
    }
    let mut s = ReportSettings::defaults(kind);
    s.range = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2026-01-01")),
        to: Some(date("2026-12-31")),
    };
    let r = reports::run(book.conn(), &s, date("2026-12-31")).unwrap();
    let mut out = Vec::new();
    walk(&r.rows, &mut out);
    out
}

#[test]
fn a_transfers_payee_changes_no_report_figure() {
    let mut fx = fx();
    let i = cash(fx.brk, InvAction::CashOut, Target::Account(fx.sav), "100");
    let t = fx.book.invest(&i).unwrap();
    let kinds = [
        ReportKind::ItemizedPayees,
        ReportKind::ItemizedCategories,
        ReportKind::IncomeExpense,
        ReportKind::NetWorth,
        ReportKind::TaxSchedule,
    ];
    let before = kinds.map(|k| figures(&fx.book, k));
    assert!(before.iter().any(|f| !f.is_empty()));
    update(&mut fx.book, &t, &with(i, fx.payee));
    assert_eq!(kinds.map(|k| figures(&fx.book, k)), before);
}
