//! File > Export > All Transactions (RPT-055, #130).

use std::collections::BTreeMap;

use kansha_core::accounts::{AccountId, AccountType, CashMode};
use kansha_core::categories::CategoryKind;
use kansha_core::export::{TransactionsCsv, transactions_csv};
use kansha_core::invest::{InvAction, InvInput, SplitRatio};
use kansha_core::ledger::{self, Cleared, Target};
use kansha_core::persistence::{accounts, ledger as repo};
use kansha_core::reports::{DatePreset, DateRange};
use kansha_core::sample::{SampleSpec, generate};
use kansha_core::securities::SecurityType;
use kansha_core::testkit::Book;
use kansha_core::{Db, FixedClock, Money, Origin};

use crate::fixture::date;

const TODAY: &str = "2026-06-30";

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

fn range(preset: DatePreset) -> DateRange {
    DateRange {
        preset,
        from: None,
        to: None,
    }
}

fn export(b: &Book) -> TransactionsCsv {
    transactions_csv(b.conn(), &range(DatePreset::AllDates), date(TODAY)).unwrap()
}

/// The rows after the heading, without the transaction number and with
/// empty cells at the end dropped.
fn rows(out: &TransactionsCsv) -> Vec<String> {
    let rows: Vec<String> = out
        .text
        .lines()
        .skip(1)
        .map(|l| {
            let (_, rest) = l.split_once(',').unwrap();
            rest.trim_end_matches(',').replace('"', "")
        })
        .collect();
    assert_eq!(rows.len(), out.rows);
    rows
}

/// Amount by account name, read back from the file.
fn totals(out: &TransactionsCsv) -> BTreeMap<String, Money> {
    let mut reader = csv_rows(&out.text);
    let header = reader.remove(0);
    let at = |name: &str| header.iter().position(|h| h == name).unwrap();
    let (account, amount) = (at("Account"), at("Amount"));
    let mut sums: BTreeMap<String, Money> = BTreeMap::new();
    for r in reader {
        let e = sums.entry(r[account].clone()).or_insert(Money::ZERO);
        *e = e.checked_add(m(&r[amount])).unwrap();
    }
    sums
}

fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut out = vec![vec![String::new()]];
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let row = out.last_mut().unwrap();
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                row.last_mut().unwrap().push('"');
            }
            '"' => quoted = !quoted,
            ',' if !quoted => row.push(String::new()),
            '\r' if !quoted => {}
            '\n' if !quoted => out.push(vec![String::new()]),
            c => row.last_mut().unwrap().push(c),
        }
    }
    out.pop();
    out
}

/// covers: RPT-055
#[test]
fn a_split_has_a_row_per_line_and_a_transfer_a_row_per_side() {
    let mut b = Book::new(date(TODAY)).unwrap();
    let chk = b.account("Checking", AccountType::Checking).unwrap();
    let sav = b.account("Savings", AccountType::Savings).unwrap();
    let pay = b.category("Pay", CategoryKind::Income).unwrap();
    let tax = b.category("Tax:Federal", CategoryKind::Expense).unwrap();
    let food = b.category("Food", CategoryKind::Expense).unwrap();
    let trip = b.tag("trip").unwrap();
    let salary = b
        .entry(chk, date("2026-01-05"))
        .payee("Employer")
        .memo("January")
        .cleared(Cleared::Cleared)
        .amount(m("1800.00"))
        .split(Target::Category(pay), m("2500.00"))
        .split(Target::Category(tax), m("-500.00"))
        .split(Target::Account(sav), m("-200.00"))
        .save()
        .unwrap();
    b.entry(chk, date("2026-01-06"))
        .payee("=cmd()")
        .check_num("101")
        .memo("-lunch")
        .tag(trip)
        .category(food)
        .amount(m("-12.50"))
        .save()
        .unwrap();
    b.entry(chk, date("2026-01-07"))
        .transfer(sav)
        .amount(m("-50.00"))
        .save()
        .unwrap();
    // Dated ahead: in All dates too.
    b.entry(chk, date("2026-07-07"))
        .category(food)
        .amount(m("-1.00"))
        .save()
        .unwrap();

    let out = export(&b);
    assert_eq!(
        out.text.lines().next().unwrap(),
        "\"Transaction\",\"Date\",\"Account\",\"Check number\",\"Payee\",\
         \"Category or transfer account\",\"Tags\",\"Memo\",\"Amount\",\"Cleared\",\
         \"Action\",\"Security\",\"Ticker\",\"Shares\",\"Price\",\"Commission\""
    );
    assert_eq!(
        rows(&out),
        [
            "2026-01-05,Checking,,Employer,Pay,,January,2500.00,c",
            "2026-01-05,Checking,,Employer,Tax:Federal,,January,-500.00,c",
            "2026-01-05,Checking,,Employer,[Savings],,January,-200.00,c",
            "2026-01-05,Savings,,Employer,[Checking],,January,200.00",
            // Text a spreadsheet would run is kept as text (RPT-050).
            "2026-01-06,Checking,101,'=cmd(),Food,trip,'-lunch,-12.50",
            "2026-01-07,Checking,,,[Savings],,,-50.00",
            "2026-01-07,Savings,,,[Checking],,,50.00",
            "2026-07-07,Checking,,,Food,,,-1.00",
        ]
    );
    // One number for every row of a transaction.
    let numbers: Vec<&str> = out
        .text
        .lines()
        .skip(1)
        .map(|l| l.split(',').next().unwrap())
        .collect();
    assert_eq!(numbers[..4], [salary.id.0.to_string().as_str(); 4]);
    assert_eq!(numbers[5], numbers[6]);
    assert_ne!(numbers[4], numbers[5]);
    let sums = totals(&out);
    assert_eq!(sums["Checking"], m("1736.50"));
    assert_eq!(sums["Savings"], m("250.00"));
}

#[test]
fn void_transactions_and_closed_accounts_are_there() {
    let mut b = Book::new(date(TODAY)).unwrap();
    let old = b.account("Old Bank", AccountType::Checking).unwrap();
    let food = b.category("Food", CategoryKind::Expense).unwrap();
    // The oldest transaction in the book is void: All dates reaches it.
    let void = b
        .entry(old, date("2025-01-05"))
        .payee("Mistake")
        .category(food)
        .amount(m("-9.00"))
        .save()
        .unwrap();
    b.write(|tx| repo::void(tx, void.id)).unwrap();
    for (d, a) in [("2025-02-05", "-3.00"), ("2025-02-06", "3.00")] {
        b.entry(old, date(d))
            .category(food)
            .amount(m(a))
            .save()
            .unwrap();
    }
    b.write(|tx| accounts::close(tx, old, date("2025-03-01")))
        .unwrap();
    assert_eq!(
        rows(&export(&b)),
        [
            "2025-01-05,Old Bank,,Mistake,Food,,,0.00,Void",
            "2025-02-05,Old Bank,,,Food,,,-3.00",
            "2025-02-06,Old Bank,,,Food,,,3.00",
        ]
    );
    // A range keeps to its dates, both ends included.
    let feb = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2025-02-06")),
        to: Some(date("2025-02-28")),
    };
    let out = transactions_csv(b.conn(), &feb, date(TODAY)).unwrap();
    assert_eq!(rows(&out), ["2025-02-06,Old Bank,,,Food,,,3.00"]);
}

fn inv(account: AccountId, action: InvAction, d: &str) -> InvInput {
    InvInput::new(account, action, date(d))
}

/// INV-300: cash of its own, and a linked cash account.
#[test]
fn investment_rows_add_up_to_the_cash_and_carry_the_shares() {
    for linked in [false, true] {
        let mut b = Book::new(date(TODAY)).unwrap();
        let chk = b.account("Checking", AccountType::Checking).unwrap();
        let brk = b.account("Brokerage", AccountType::Brokerage).unwrap();
        let other = b.account("Other", AccountType::Brokerage).unwrap();
        if linked {
            b.write(|tx| {
                let mut f = accounts::get(tx.conn(), brk)?.fields;
                let i = f.investment.as_mut().unwrap();
                i.cash_mode = CashMode::Linked;
                i.linked_cash_account = Some(chk);
                accounts::update(tx, brk, &f)
            })
            .unwrap();
        } else {
            let mut i = inv(brk, InvAction::CashIn, "2026-01-02");
            i.amount = Some(m("1000.00"));
            i.counterpart = Some(Target::Account(chk));
            b.invest(&i).unwrap();
        }
        let vti = b
            .security("Total Stock Market", "VTI", SecurityType::Etf)
            .unwrap();
        let mut i = inv(brk, InvAction::Buy, "2026-01-05");
        i.security = Some(vti);
        i.quantity = Some("4".parse().unwrap());
        i.price = Some("100".parse().unwrap());
        i.commission = m("5.00");
        b.invest(&i).unwrap();
        let mut i = inv(brk, InvAction::Dividend, "2026-02-01");
        i.security = Some(vti);
        i.amount = Some(m("7.00"));
        b.invest(&i).unwrap();
        let mut i = inv(brk, InvAction::ReinvestDividend, "2026-02-02");
        i.security = Some(vti);
        i.quantity = Some("1".parse().unwrap());
        i.amount = Some(m("90.00"));
        b.invest(&i).unwrap();
        let mut i = inv(brk, InvAction::Split, "2026-02-03");
        i.security = Some(vti);
        i.split = Some(SplitRatio { new: 2, old: 1 });
        b.invest(&i).unwrap();
        let mut i = inv(brk, InvAction::Sell, "2026-03-01");
        i.security = Some(vti);
        i.quantity = Some("2".parse().unwrap());
        i.price = Some("60".parse().unwrap());
        b.invest(&i).unwrap();
        let mut i = inv(brk, InvAction::TransferShares, "2026-03-02");
        i.security = Some(vti);
        i.quantity = Some("1".parse().unwrap());
        i.to_account = Some(other);
        b.invest(&i).unwrap();

        let out = export(&b);
        let got = rows(&out);
        if !linked {
            assert_eq!(
                got,
                [
                    "2026-01-02,Brokerage,,,[Checking],,,1000.00,,Cash in",
                    "2026-01-02,Checking,,,[Brokerage],,,-1000.00",
                    "2026-01-05,Brokerage,,,,,,-405.00,,Buy,Total Stock Market,VTI,4,100,5.00",
                    "2026-02-01,Brokerage,,,Dividends,,,7.00,,Dividend,Total Stock Market,VTI",
                    "2026-02-02,Brokerage,,,Dividends,,,90.00,,Reinvest div",
                    "2026-02-02,Brokerage,,,,,,-90.00,,Reinvest div,Total Stock Market,VTI,1",
                    "2026-02-03,Brokerage,,,,,,0.00,,Split 2:1,Total Stock Market,VTI",
                    "2026-03-01,Brokerage,,,,,,120.00,,Sell,Total Stock Market,VTI,-2,60",
                    "2026-03-02,Brokerage,,,[Other],,,0.00,,Transfer out,Total Stock Market,VTI,-1",
                    "2026-03-02,Other,,,[Brokerage],,,0.00,,Transfer in,Total Stock Market,VTI,1",
                ]
            );
        }
        let sums = totals(&out);
        let cash = |a| {
            kansha_core::persistence::invest::cash_balance(b.conn(), a, Some(date(TODAY))).unwrap()
        };
        assert_eq!(sums["Brokerage"], cash(brk), "linked {linked}: {got:#?}");
        assert_eq!(sums["Checking"], cash(chk), "linked {linked}: {got:#?}");
        // Shares are given once each time they move, on one row.
        assert_eq!(got.iter().filter(|r| r.contains("VTI,4")).count(), 1);
    }
}

/// Shares going out are negative, so a column of shares adds up; a
/// conversion entered by its value shows the price that gives.
#[test]
fn shares_going_out_are_negative_and_a_conversion_shows_its_value() {
    let mut b = Book::new(date(TODAY)).unwrap();
    let ira = b.account("IRA", AccountType::TraditionalIra).unwrap();
    let roth = b.account("Roth", AccountType::RothIra).unwrap();
    let vti = b
        .security("Total Stock Market", "VTI", SecurityType::Etf)
        .unwrap();
    let mut i = inv(ira, InvAction::SharesAdded, "2026-01-05");
    i.security = Some(vti);
    i.quantity = Some("10".parse().unwrap());
    i.amount = Some(m("500.00"));
    b.invest(&i).unwrap();
    let mut i = inv(ira, InvAction::SharesRemoved, "2026-01-06");
    i.security = Some(vti);
    i.quantity = Some("2".parse().unwrap());
    b.invest(&i).unwrap();
    let mut i = inv(ira, InvAction::RothConversion, "2026-02-02");
    i.security = Some(vti);
    i.quantity = Some("4".parse().unwrap());
    i.amount = Some(m("250.00"));
    i.to_account = Some(roth);
    b.invest(&i).unwrap();

    let got = rows(&export(&b));
    let ends = |tail: &str| got.iter().filter(|r| r.ends_with(tail)).count();
    let vti = "Total Stock Market,VTI";
    assert_eq!(ends(&format!("Shares added,{vti},10")), 1, "{got:#?}");
    assert_eq!(ends(&format!("Shares removed,{vti},-2")), 1, "{got:#?}");
    assert_eq!(
        ends(&format!("Roth conversion,{vti},-4,62.5")),
        1,
        "{got:#?}"
    );
    assert_eq!(ends(&format!("Conversion in,{vti},4,62.5")), 1, "{got:#?}");
}

/// "All dates" has transactions dated ahead too; other ranges end when
/// they say.
#[test]
fn all_dates_includes_transactions_dated_ahead() {
    let mut b = Book::new(date(TODAY)).unwrap();
    let chk = b.account("Checking", AccountType::Checking).unwrap();
    let food = b.category("Food", CategoryKind::Expense).unwrap();
    b.entry(chk, date("2026-06-30"))
        .category(food)
        .amount(m("-1.00"))
        .save()
        .unwrap();
    b.entry(chk, date("2027-02-01"))
        .category(food)
        .amount(m("-2.00"))
        .save()
        .unwrap();
    assert_eq!(export(&b).rows, 2);
    let ytd = range(DatePreset::YearToDate);
    let out = transactions_csv(b.conn(), &ytd, date(TODAY)).unwrap();
    assert_eq!(out.rows, 1);
}

/// Every account of a made-up ten-year book: its rows add up to its
/// balance (its cash, for an investment account).
#[test]
fn each_accounts_rows_add_up_to_its_balance() {
    let today = date(TODAY);
    let clock = FixedClock::new(today);
    let mut db = Db::open_in_memory(&clock).unwrap();
    let spec = SampleSpec::new(7, date("2016-07-01"), today);
    db.write(&clock, Origin::System, |tx| generate(tx, &spec))
        .unwrap();
    let out = transactions_csv(db.conn(), &range(DatePreset::AllDates), today).unwrap();
    let sums = totals(&out);
    let list = accounts::list(db.conn()).unwrap();
    assert!(list.iter().any(|a| a.fields.investment.is_some()));
    for a in list {
        let want = if a.fields.investment.is_some() {
            kansha_core::persistence::invest::cash_balance(db.conn(), a.id, Some(today)).unwrap()
        } else {
            ledger::balance(db.conn(), a.id, Some(today)).unwrap()
        };
        let got = sums.get(&a.fields.name).copied().unwrap_or(Money::ZERO);
        assert_eq!(got, want, "{}", a.fields.name);
    }
}
