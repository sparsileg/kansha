//! Vanguard transaction download (MIG-205): pairing, the duplicate
//! rules, start dates, the money market, money sources, conversions,
//! gifts, lots chosen by hand, holdings, and rollback. Made-up account
//! numbers and amounts only.

use kansha_core::accounts::{AccountFields, AccountId, AccountType, LotMethod, MmfMode};
use kansha_core::categories::CategoryKind;
use kansha_core::date::Clock;
use kansha_core::import::vanguard::{
    ShareOutChoice, VanguardFiles, VanguardOptions, VgAdjust, VgPreview, VgResult, VgStatus,
};
use kansha_core::import::{Staged, rollback};
use kansha_core::invest::{self, InvAction, InvInput, InvRegisterRow};
use kansha_core::ledger::{Cleared, Target};
use kansha_core::persistence::{invest as repo, ledger as ledger_repo, securities, settings};
use kansha_core::securities::{SecurityId, SecurityType};
use kansha_core::testkit::Book;
use kansha_core::{Money, Price, Quantity};

use crate::fixture::date;

const HEAD: &str = "Account Number,Trade Date,Settlement Date,Transaction Type,\
Transaction Description,Investment Name,Symbol,Shares,Share Price,Principal Amount,\
Commissions and Fees,Net Amount,Accrued Interest,Account Type\n";

const HOLD: &str = "Account Number,Investment Name,Symbol,Shares,Share Price,Total Value,,,,\n";

fn m(s: &str) -> Money {
    s.parse().unwrap()
}
fn q(s: &str) -> Quantity {
    s.parse().unwrap()
}
fn p(s: &str) -> Price {
    s.parse().unwrap()
}

/// One transaction line: trade and settlement dates, type, fund,
/// shares, price, principal, fees, net.
#[allow(clippy::too_many_arguments)]
fn row(
    acct: &str,
    trade: &str,
    settle: &str,
    kind: &str,
    sym: &str,
    shares: &str,
    price: &str,
    principal: &str,
    fees: &str,
    net: &str,
) -> String {
    let name = if sym.is_empty() {
        "CASH".to_string()
    } else {
        format!("{sym} FUND")
    };
    format!(
        "{acct},{trade},{settle},{kind},{kind},{name},{sym},{shares},{price},{principal},{fees},{net},0,BROKERAGE\n"
    )
}

fn files(holdings: &str, rows: &[String]) -> VanguardFiles {
    let mut text = String::new();
    if !holdings.is_empty() {
        text.push_str(HOLD);
        text.push_str(holdings);
        text.push_str(",,,,\n,,,,\n");
    }
    text.push_str(HEAD);
    for r in rows {
        text.push_str(r);
    }
    VanguardFiles::new(vec![Staged::new("vg.csv", text.into_bytes())]).unwrap()
}

fn no_start(numbers: &[&str]) -> VanguardOptions {
    let mut o = VanguardOptions::default();
    for n in numbers {
        o.start_dates.insert((*n).to_string(), None);
    }
    o
}

fn preview(b: &Book, f: &VanguardFiles, o: &VanguardOptions) -> VgPreview {
    f.preview(b.conn(), b.clock().today(), o).unwrap()
}

fn run(b: &mut Book, f: &VanguardFiles, o: &VanguardOptions) -> VgResult {
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    r
}

fn register(b: &Book, a: AccountId) -> Vec<InvRegisterRow> {
    invest::register(b.conn(), a, b.clock().today())
        .unwrap()
        .rows
}

fn status(pv: &VgPreview, vanguard: &str) -> Vec<VgStatus> {
    pv.rows
        .iter()
        .filter(|r| r.vanguard == vanguard)
        .map(|r| r.status)
        .collect()
}

/// A brokerage account numbered 9000-1234 with 10,000.00 cash from
/// 2026-01-02, and VTI and VXUS.
fn setup() -> (Book, AccountId, SecurityId, SecurityId) {
    setup_with(|_| {})
}

fn setup_with(f: impl FnOnce(&mut AccountFields)) -> (Book, AccountId, SecurityId, SecurityId) {
    let mut b = Book::new(date("2026-12-19")).unwrap();
    let mut fields = AccountFields::new("Brokerage", AccountType::Brokerage);
    fields.account_number = "9000-1234".into();
    f(&mut fields);
    let a = b.account_with(&fields).unwrap();
    let vti = b.security("Total Stock", "VTI", SecurityType::Etf).unwrap();
    let vxus = b.security("Total Intl", "VXUS", SecurityType::Etf).unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(a, InvAction::CashIn, date("2026-01-02"));
    cash.amount = Some(m("10000.00"));
    cash.counterpart = Some(Target::Category(opening));
    b.invest(&cash).unwrap();
    (b, a, vti, vxus)
}

fn trade(
    action: InvAction,
    a: AccountId,
    s: SecurityId,
    d: &str,
    shares: &str,
    amount: &str,
) -> InvInput {
    let mut i = InvInput::new(a, action, date(d));
    i.security = Some(s);
    i.quantity = Some(q(shares));
    i.amount = Some(m(amount));
    i
}

const A: &str = "90001234";

#[test]
fn a_dividend_and_its_reinvestment_are_one_reinvest_on_the_reinvestment_date() {
    let (mut b, a, _, _) = setup();
    let f = files(
        "",
        &[
            row(
                A,
                "2026-03-25",
                "2026-03-27",
                "Dividend",
                "VTI",
                "0",
                "0",
                "50.00",
                "0",
                "50.00",
            ),
            row(
                A,
                "2026-03-26",
                "2026-03-26",
                "Reinvestment",
                "VTI",
                "0.2",
                "250.00",
                "-50.00",
                "0",
                "-50.00",
            ),
            row(
                A,
                "2026-04-01",
                "2026-04-02",
                "Buy",
                "VTI",
                "10",
                "250.00",
                "-2500.00",
                "0",
                "-2500.00",
            ),
        ],
    );
    let o = VanguardOptions::default();
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert_eq!(pv.transactions, 2);
    let reinv = &pv.rows[0];
    assert_eq!(reinv.vanguard, "Dividend + Reinvestment");
    assert_eq!(reinv.date, date("2026-03-26"));
    assert_eq!(reinv.lines, vec![2, 3]);

    let r = run(&mut b, &f, &o);
    assert_eq!(r.transactions, 2);
    let rows = register(&b, a);
    let re = rows
        .iter()
        .find(|r| r.action == InvAction::ReinvestDividend)
        .unwrap();
    assert_eq!(re.quantity, Some(q("0.2")));
    assert_eq!(re.price, Some(p("250")));
    let buy = rows.iter().find(|r| r.action == InvAction::Buy).unwrap();
    assert_eq!(buy.settle_date, Some(date("2026-04-02")));
    assert_eq!(buy.cleared, Some(Cleared::Cleared));
    let cash = repo::cash_account(b.conn(), a).unwrap();
    assert_eq!(
        repo::cash_balance(b.conn(), cash, None).unwrap(),
        m("7500.00")
    );
}

#[test]
fn an_unpaired_reinvestment_cannot_be_imported() {
    let (b, _, _, _) = setup();
    let f = files(
        "",
        &[row(
            A,
            "2026-03-26",
            "2026-03-26",
            "Reinvestment",
            "VTI",
            "0.2",
            "250.00",
            "-50.00",
            "0",
            "-50.00",
        )],
    );
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(status(&pv, "Reinvestment"), vec![VgStatus::Error]);
    assert_eq!(pv.errors.len(), 1);
    assert_eq!(pv.errors[0].line, Some(2));
}

#[test]
fn duplicates_by_date_window_total_combination_and_near() {
    let (mut b, a, vti, vxus) = setup();
    // Entered by hand: two days off; a Dividend and a Buy; one Buy for
    // two rows; a Sell with other shares; Cash in on the day.
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-04-03",
        "10",
        "2500.00",
    ))
    .unwrap();
    let mut div = InvInput::new(a, InvAction::Dividend, date("2026-05-01"));
    div.security = Some(vti);
    div.amount = Some(m("30.00"));
    b.invest(&div).unwrap();
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-05-01",
        "0.123",
        "30.00",
    ))
    .unwrap();
    b.invest(&trade(InvAction::Buy, a, vxus, "2026-06-01", "7", "700.00"))
        .unwrap();
    b.invest(&trade(InvAction::Sell, a, vti, "2026-07-01", "2", "500.00"))
        .unwrap();

    let f = files(
        "",
        &[
            row(
                A,
                "2026-04-01",
                "2026-04-02",
                "Buy",
                "VTI",
                "10",
                "250.00",
                "-2500.00",
                "0",
                "-2500.00",
            ),
            row(
                A,
                "2026-05-01",
                "2026-05-01",
                "Dividend",
                "VTI",
                "0",
                "0",
                "30.00",
                "0",
                "30.00",
            ),
            row(
                A,
                "2026-05-01",
                "2026-05-01",
                "Reinvestment",
                "VTI",
                "0.12",
                "250.00",
                "-30.00",
                "0",
                "-30.00",
            ),
            row(
                A,
                "2026-06-01",
                "2026-06-02",
                "Buy",
                "VXUS",
                "3",
                "100.00",
                "-300.00",
                "0",
                "-300.00",
            ),
            row(
                A,
                "2026-06-01",
                "2026-06-02",
                "Buy",
                "VXUS",
                "4",
                "100.00",
                "-400.00",
                "0",
                "-400.00",
            ),
            row(
                A,
                "2026-07-01",
                "2026-07-02",
                "Sell",
                "VTI",
                "2.5",
                "200.00",
                "500.00",
                "0",
                "500.00",
            ),
        ],
    );
    // The newest entry is 2026-07-01: by default all but the Sell would
    // be before the start date, five days before it.
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(pv.accounts[0].default_start, Some(date("2026-06-26")));
    assert_eq!(pv.before_start, 4);
    // All four are in the register, so none is named (#125).
    assert_eq!((pv.late, pv.warnings.len()), (0, 0), "{:?}", pv.warnings);

    let o = no_start(&[A]);
    let pv = preview(&b, &f, &o);
    let st: Vec<VgStatus> = pv.rows.iter().map(|r| r.status).collect();
    use VgStatus::{Duplicate, Near};
    assert_eq!(st, vec![Duplicate, Duplicate, Duplicate, Duplicate, Near]);
    assert_eq!(pv.transactions, 0);
    assert!(
        pv.rows[3].note.contains("total of 2 rows"),
        "{}",
        pv.rows[3].note
    );
    assert!(pv.rows[1].note.contains("Dividend and a Buy"));

    // A near match imported after all.
    let near = pv.rows[4].id;
    let o = VanguardOptions {
        import_near: vec![near],
        ..o
    };
    let pv = preview(&b, &f, &o);
    assert_eq!(pv.transactions, 1);
    let r = run(&mut b, &f, &o);
    assert_eq!(r.transactions, 1);
}

#[test]
fn rows_before_the_start_date_are_left_out() {
    let (b, _, _, _) = setup();
    let f = files(
        "",
        &[
            row(
                A,
                "2025-12-30",
                "2025-12-31",
                "Buy",
                "VTI",
                "1",
                "250.00",
                "-250.00",
                "0",
                "-250.00",
            ),
            row(
                A,
                "2026-02-01",
                "2026-02-02",
                "Buy",
                "VTI",
                "1",
                "250.00",
                "-250.00",
                "0",
                "-250.00",
            ),
        ],
    );
    // The newest entry is 2026-01-02; the start date is five days before.
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(pv.accounts[0].start_date, Some(date("2025-12-28")));
    assert_eq!(pv.before_start, 0);
    assert_eq!(pv.transactions, 2);
    let mut o = VanguardOptions::default();
    o.start_dates.insert(A.into(), Some(date("2026-03-01")));
    assert_eq!(preview(&b, &f, &o).before_start, 2);
}

/// A transaction dated after today does not move the default start date
/// (MIG-205, #125).
#[test]
fn the_default_start_date_ignores_future_transactions() {
    let (mut b, a, vti, _) = setup();
    // Today is 2026-12-19.
    for day in ["2026-12-19", "2027-01-20"] {
        b.invest(&trade(InvAction::Buy, a, vti, day, "2", "500.00"))
            .unwrap();
    }
    let f = files(
        "",
        &[row(
            A,
            "2026-12-18",
            "2026-12-18",
            "Buy",
            "VTI",
            "1",
            "250.00",
            "-250.00",
            "0",
            "-250.00",
        )],
    );
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(pv.accounts[0].default_start, Some(date("2026-12-14")));
    assert_eq!((pv.transactions, pv.before_start), (1, 0));
}

/// A row posted late, dated before the start date and not in the
/// register, stays left out but is named; one in the register is not
/// (MIG-205, #125).
#[test]
fn a_row_before_the_start_date_and_not_in_the_register_is_named() {
    let (mut b, a, vti, vxus) = setup();
    for (day, sec) in [("2026-06-01", vti), ("2026-07-01", vxus)] {
        b.invest(&trade(InvAction::Buy, a, sec, day, "2", "500.00"))
            .unwrap();
    }
    let buy = |day: &str, sym: &str, shares: &str, net: &str| {
        row(A, day, day, "Buy", sym, shares, "250.00", net, "0", net)
    };
    let f = files(
        "",
        &[
            buy("2026-06-01", "VTI", "2", "-500.00"),
            buy("2026-06-02", "VTI", "1", "-250.00"),
        ],
    );
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!((pv.transactions, pv.before_start, pv.late), (0, 2, 1));
    let check: Vec<bool> = pv.rows.iter().map(|r| r.check).collect();
    assert_eq!(check, vec![false, true]);
    assert_eq!(pv.rows[1].status, VgStatus::BeforeStart);
    assert_eq!(pv.warnings.len(), 1, "{:?}", pv.warnings);
    let w = &pv.warnings[0].message;
    assert!(w.contains("2026-06-02 Buy VTI 250.00"), "{w}");
    assert!(!w.contains("2026-06-01"), "{w}");

    // With an earlier start date it is imported, and nothing is named.
    let pv = preview(&b, &f, &no_start(&[A]));
    assert_eq!((pv.transactions, pv.late, pv.warnings.len()), (1, 0, 0));
}

/// The start date defaults to five days before the newest entry, so a
/// trade typed by hand just before it is still checked: a Sell entered
/// without the fee is a near match, not skipped (MIG-205, #97).
#[test]
fn the_default_start_date_still_checks_the_last_five_days() {
    let (mut b, a, vti, _) = setup();
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-04-01",
        "10",
        "2500.00",
    ))
    .unwrap();
    b.invest(&trade(InvAction::Sell, a, vti, "2026-12-07", "2", "500.00"))
        .unwrap();
    let mut div = InvInput::new(a, InvAction::Dividend, date("2026-12-09"));
    div.security = Some(vti);
    div.amount = Some(m("30.00"));
    b.invest(&div).unwrap();

    let f = files(
        "",
        &[
            row(
                A,
                "2026-12-07",
                "2026-12-08",
                "Sell",
                "VTI",
                "-2",
                "250.00",
                "497.84",
                "2.16",
                "497.84",
            ),
            row(
                A,
                "2026-12-09",
                "2026-12-09",
                "Dividend",
                "VTI",
                "0",
                "0",
                "30.00",
                "0",
                "30.00",
            ),
        ],
    );
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(pv.accounts[0].default_start, Some(date("2026-12-04")));
    assert_eq!(pv.before_start, 0);
    assert_eq!(status(&pv, "Sell"), vec![VgStatus::Near]);
    assert!(
        pv.rows[0].note.contains("the commission"),
        "{}",
        pv.rows[0].note
    );
    assert_eq!(status(&pv, "Dividend"), vec![VgStatus::Duplicate]);
}

fn mmf_rows() -> Vec<String> {
    vec![
        row(
            A,
            "2026-03-31",
            "2026-03-31",
            "Dividend",
            "VMFXX",
            "0",
            "1.00",
            "1.23",
            "0",
            "1.23",
        ),
        row(
            A,
            "2026-03-31",
            "2026-03-31",
            "Reinvestment",
            "VMFXX",
            "0",
            "1.00",
            "-1.23",
            "0",
            "-1.23",
        ),
        row(
            A,
            "2026-04-01",
            "2026-04-01",
            "Sweep in",
            "VMFXX",
            "0",
            "1.00",
            "-100.00",
            "0",
            "-100.00",
        ),
    ]
}

#[test]
fn money_market_as_cash_is_a_cash_dividend() {
    let (mut b, a, _, _) = setup();
    let f = files("", &mmf_rows());
    let o = VanguardOptions::default();
    let pv = preview(&b, &f, &o);
    assert_eq!(status(&pv, "Dividend"), vec![VgStatus::New]);
    assert_eq!(pv.rows[0].security, None);
    assert_eq!(status(&pv, "Reinvestment"), vec![VgStatus::LeftOut]);
    assert_eq!(status(&pv, "Sweep in"), vec![VgStatus::LeftOut]);
    assert!(pv.securities.is_empty());
    run(&mut b, &f, &o);
    let div = register(&b, a)
        .into_iter()
        .find(|r| r.action == InvAction::Dividend)
        .unwrap();
    assert_eq!((div.security, div.amount), (None, m("1.23")));
}

#[test]
fn money_market_as_a_security_is_bought_and_reinvested() {
    let (mut b, a, _, _) = setup_with(|f| {
        if let Some(i) = f.investment.as_mut() {
            i.mmf_mode = MmfMode::Security;
        }
    });
    let f = files("", &mmf_rows());
    let o = VanguardOptions::default();
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert_eq!(pv.transactions, 2);
    assert_eq!(pv.securities[0].ticker, "VMFXX");
    run(&mut b, &f, &o);
    let rows = register(&b, a);
    let re = rows
        .iter()
        .find(|r| r.action == InvAction::ReinvestDividend)
        .unwrap();
    assert_eq!(re.quantity, Some(q("1.23")));
    let buy = rows.iter().find(|r| r.action == InvAction::Buy).unwrap();
    assert_eq!(buy.quantity, Some(q("100")));
    let vmfxx = securities::find_by_ticker(b.conn(), "VMFXX")
        .unwrap()
        .unwrap();
    assert_eq!(vmfxx.fields.security_type, SecurityType::MoneyMarket);
}

#[test]
fn cash_in_needs_a_money_source_and_it_is_remembered() {
    let (mut b, a, _, _) = setup();
    let checking = b.account("Checking", AccountType::Checking).unwrap();
    let f = files(
        "",
        &[row(
            A,
            "2026-02-03",
            "2026-02-03",
            "Funds Received",
            "",
            "0",
            "0",
            "6000.00",
            "0",
            "6000.00",
        )],
    );
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert!(pv.accounts[0].source_needed);
    assert!(pv.errors.iter().any(|e| e.line.is_none()));

    let mut o = VanguardOptions::default();
    o.sources.insert(A.into(), Target::Account(checking));
    run(&mut b, &f, &o);
    let cash_in = register(&b, a)
        .into_iter()
        .find(|r| r.date == date("2026-02-03"))
        .unwrap();
    assert_eq!(cash_in.action, InvAction::CashIn);
    assert_eq!(b.balance(checking).unwrap(), m("-6000.00"));
    let key = format!("import.vanguard.source.{}", a.0);
    assert_eq!(
        settings::get(b.conn(), &key).unwrap(),
        Some(format!("account:{}", checking.0))
    );
    let pv = preview(&b, &f, &no_start(&[A]));
    assert_eq!(pv.accounts[0].source, Some(Target::Account(checking)));
    assert_eq!(status(&pv, "Funds Received"), vec![VgStatus::Duplicate]);
}

#[test]
fn a_conversion_goes_to_the_only_roth_and_its_incoming_side_pairs() {
    let mut b = Book::new(date("2026-12-19")).unwrap();
    let mut ira = AccountFields::new("IRA", AccountType::TraditionalIra);
    ira.account_number = "90001111".into();
    let ira = b.account_with(&ira).unwrap();
    let mut roth = AccountFields::new("Roth", AccountType::RothIra);
    roth.account_number = "90002222".into();
    let roth = b.account_with(&roth).unwrap();
    let vti = b.security("Total Stock", "VTI", SecurityType::Etf).unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(ira, InvAction::CashIn, date("2025-01-02"));
    cash.amount = Some(m("5000.00"));
    cash.counterpart = Some(Target::Category(opening));
    b.invest(&cash).unwrap();
    b.invest(&trade(
        InvAction::Buy,
        ira,
        vti,
        "2025-01-10",
        "20",
        "5000.00",
    ))
    .unwrap();

    let f = files(
        "",
        &[
            row(
                "90001111",
                "2026-03-02",
                "2026-03-02",
                "Conversion (outgoing)",
                "VTI",
                "-10",
                "0",
                "-2600.00",
                "0",
                "-2600.00",
            ),
            row(
                "90002222",
                "2026-03-02",
                "2026-03-02",
                "Conversion (incoming)",
                "VTI",
                "10",
                "0",
                "2600.00",
                "0",
                "2600.00",
            ),
        ],
    );
    let o = VanguardOptions::default();
    let alone = files(
        "",
        &[row(
            "90002222",
            "2026-03-02",
            "2026-03-02",
            "Conversion (incoming)",
            "VTI",
            "10",
            "0",
            "2600.00",
            "0",
            "2600.00",
        )],
    );
    let pv = preview(&b, &alone, &o);
    assert_eq!(pv.rows[0].status, VgStatus::LeftOut);
    assert!(pv.errors.is_empty() && pv.warnings.len() == 1);
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert_eq!(pv.accounts[0].roth, Some(roth));
    assert_eq!(
        pv.rows.iter().map(|r| r.status).collect::<Vec<_>>(),
        vec![VgStatus::New, VgStatus::Paired]
    );
    run(&mut b, &f, &o);
    let inc = register(&b, roth);
    assert_eq!(inc.len(), 1);
    assert!(inc[0].incoming);
    assert_eq!(inc[0].quantity, Some(q("10")));

    // The incoming side alone, before the import: left out, with a
    // warning.
    let alone = files(
        "",
        &[row(
            "90002222",
            "2026-03-02",
            "2026-03-02",
            "Conversion (incoming)",
            "VTI",
            "10",
            "0",
            "2600.00",
            "0",
            "2600.00",
        )],
    );
    let pv = preview(&b, &alone, &o);
    assert_eq!(pv.rows[0].status, VgStatus::Duplicate);

    // Again: both sides are in the registers.
    let pv = preview(&b, &f, &no_start(&["90001111", "90002222"]));
    assert_eq!(
        pv.rows.iter().map(|r| r.status).collect::<Vec<_>>(),
        vec![VgStatus::Duplicate, VgStatus::Duplicate]
    );
}

#[test]
fn a_share_transfer_out_is_a_gift_at_the_listed_price() {
    let (mut b, a, vti, _) = setup();
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-01-05",
        "100",
        "5000.00",
    ))
    .unwrap();
    let noncash = b
        .category("Charity:Noncash", CategoryKind::Expense)
        .unwrap();
    let f = files(
        "",
        &[row(
            A,
            "2026-08-03",
            "2026-08-03",
            "Transfer (Outgoing)",
            "VTI",
            "-5",
            "0",
            "0",
            "0",
            "0",
        )],
    );
    let o = VanguardOptions::default();
    let pv = preview(&b, &f, &o);
    assert_eq!(status(&pv, "Transfer (Outgoing)"), vec![VgStatus::Error]);

    b.price(vti, date("2026-08-03"), p("260")).unwrap();
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let row = &pv.rows[0];
    assert!(row.price_from_list);
    assert_eq!(
        row.share_out,
        Some(ShareOutChoice::Gift {
            price: Some(p("260")),
            to: Some(Target::Category(noncash)),
        })
    );
    run(&mut b, &f, &o);
    let gift = register(&b, a)
        .into_iter()
        .find(|r| r.action == InvAction::SharesRemoved)
        .unwrap();
    assert_eq!(gift.quantity, Some(q("5")));
}

#[test]
fn lots_chosen_by_hand_are_taken_first_in_and_listed() {
    let (mut b, a, vti, _) = setup_with(|f| {
        if let Some(i) = f.investment.as_mut() {
            i.default_lot_method = LotMethod::Specific;
        }
    });
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-01-05",
        "100",
        "5000.00",
    ))
    .unwrap();
    let f = files(
        "",
        &[row(
            A,
            "2026-09-01",
            "2026-09-02",
            "Sell",
            "VTI",
            "-10",
            "60.00",
            "600.00",
            "0",
            "600.00",
        )],
    );
    let o = VanguardOptions::default();
    assert!(preview(&b, &f, &o).rows[0].choose_lots);
    let r = run(&mut b, &f, &o);
    assert_eq!(r.lots_to_choose.len(), 1);
    assert_eq!(r.lots_to_choose[0].security, "VTI");
}

#[test]
fn holdings_are_checked_after_the_import_and_rollback_removes_it() {
    let (mut b, a, _, _) = setup();
    let f = files(
        &format!(
            "{A},VXUS FUND,VXUS,10,100.00,1000.00,,,,\n\
             {A},NEW FUND,NEWF,5,20.00,100.00,,,,\n\
             {A},VANGUARD CASH DEPOSIT,null,8900.00,1.00,8900.00,,,,\n"
        ),
        &[
            row(
                A,
                "2026-02-01",
                "2026-02-02",
                "Buy",
                "VXUS",
                "10",
                "100.00",
                "-1000.00",
                "0",
                "-1000.00",
            ),
            row(
                A,
                "2026-02-01",
                "2026-02-02",
                "Buy",
                "NEWF",
                "5",
                "20.00",
                "-100.00",
                "0",
                "-100.00",
            ),
        ],
    );
    let o = VanguardOptions::default();
    let r = run(&mut b, &f, &o);
    assert_eq!(r.securities_created, 1);
    assert_eq!(r.holdings.len(), 2);
    assert!(r.holdings.iter().all(|h| !h.differs), "{:?}", r.holdings);
    assert_eq!(r.cash[0].book, m("8900.00"));
    assert!(!r.cash[0].differs);

    let batch = r.batch.unwrap();
    let clock = *b.clock();
    let rb = rollback(b.db_mut(), &clock, batch).unwrap();
    assert_eq!(rb.transactions, 2);
    assert_eq!(rb.removed, 1);
    assert!(
        securities::find_by_ticker(b.conn(), "NEWF")
            .unwrap()
            .is_none()
    );
    assert_eq!(register(&b, a).len(), 1);
}

#[test]
fn holdings_that_differ_are_adjusted_only_when_chosen() {
    let (mut b, a, vti, vxus) = setup();
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-02-01",
        "10",
        "2000.00",
    ))
    .unwrap();
    b.invest(&trade(InvAction::Buy, a, vxus, "2026-02-01", "5", "300.00"))
        .unwrap();
    // VTI 0.004 short (rounding); VXUS 2 over (a missing sale, say);
    // NEWF not in the book at all.
    let f = files(
        &format!(
            "{A},VTI FUND,VTI,10.004,250.00,2501.00,,,,\n\
             {A},VXUS FUND,VXUS,3,60.00,180.00,,,,\n\
             {A},NEW FUND,NEWF,1,20.00,20.00,,,,\n\
             {A},VANGUARD CASH DEPOSIT,null,7700.00,1.00,7700.00,,,,\n"
        ),
        &[],
    );
    let clock = *b.clock();
    let r = f
        .run(b.db_mut(), &clock, &VanguardOptions::default(), true, None)
        .unwrap();
    assert_eq!(r.adjustments, 0);
    let h = |r: &VgResult, s: &str| {
        r.holdings
            .iter()
            .find(|h| h.security == s)
            .cloned()
            .unwrap()
    };
    let vti_h = h(&r, "VTI");
    assert!(vti_h.differs && vti_h.small && !vti_h.adjusted);
    assert_eq!(vti_h.adjust_action, "Shares added");
    assert_eq!(vti_h.adjust_quantity, q("0.004"));
    assert_eq!(vti_h.price, Some(p("250.00")));
    let vxus_h = h(&r, "VXUS");
    assert!(vxus_h.differs && !vxus_h.small);
    assert_eq!(vxus_h.adjust_action, "Shares removed");
    assert_eq!(vxus_h.adjust_quantity, q("2"));
    // No security to adjust: listed, not adjustable.
    assert_eq!(h(&r, "NEWF").adjust_action, "");
    assert!(!r.cash[0].differs);

    let mut o = VanguardOptions::default();
    for s in ["VTI", "VXUS", "NEWF"] {
        o.adjust.push(VgAdjust {
            number: A.into(),
            security: s.into(),
        });
    }
    let r = run(&mut b, &f, &o);
    assert_eq!(r.adjustments, 2);
    assert!(h(&r, "VTI").adjusted && h(&r, "VXUS").adjusted);
    assert!(!h(&r, "NEWF").adjusted);
    // The check still shows the book before the adjustment.
    assert_eq!(h(&r, "VTI").book, q("10"));

    let rows = register(&b, a);
    let added = rows
        .iter()
        .find(|x| x.action == InvAction::SharesAdded)
        .unwrap();
    assert_eq!(added.date, date("2026-12-19"));
    assert_eq!(added.quantity, Some(q("0.004")));
    assert_eq!(added.price, Some(p("250.00")));
    assert_eq!(added.memo, "Match Vanguard holdings");
    let lots = repo::open_lots(b.conn(), Some(a), None, date("2026-12-19")).unwrap();
    let held = |s: SecurityId| {
        lots.iter()
            .filter(|l| l.lot.security == s)
            .map(|l| l.open_quantity)
            .sum::<Quantity>()
    };
    assert_eq!(held(vti), q("10.004"));
    // Basis: 0.004 × 250.00.
    assert!(lots.iter().any(|l| l.lot.security == vti
        && l.lot.quantity == q("0.004")
        && l.lot.basis == m("1.00")));
    assert_eq!(held(vxus), q("3"));
    // Cash is not touched.
    assert_eq!(r.cash[0].book, m("7700.00"));

    // Checked again: VTI and VXUS match now.
    let again = f
        .run(b.db_mut(), &clock, &VanguardOptions::default(), true, None)
        .unwrap();
    assert!(!h(&again, "VTI").differs && !h(&again, "VXUS").differs);

    // Undoing the import takes the adjustments away.
    let rb = rollback(b.db_mut(), &clock, r.batch.unwrap()).unwrap();
    assert_eq!(rb.transactions, 2);
    assert_eq!(register(&b, a).len(), 3);
}

/// One Dividend + Reinvestment pair of VTI at 250.00.
fn reinvested(day: &str, shares: &str, amount: &str) -> [String; 2] {
    let neg = format!("-{amount}");
    [
        row(
            A, day, day, "Dividend", "VTI", "0", "1.00", amount, "0", amount,
        ),
        row(
            A,
            day,
            day,
            "Reinvestment",
            "VTI",
            shares,
            "250.00",
            &neg,
            "0",
            &neg,
        ),
    ]
}

/// MIG-205: a balance that leaves out the newest rows is not taken for
/// rounding or a missing transaction. Today is 2026-12-19.
#[test]
fn a_gap_the_newest_rows_make_is_named_and_not_small() {
    let check = |file: &str, rows: &[String]| {
        let (mut b, a, vti, _) = setup();
        b.invest(&trade(
            InvAction::Buy,
            a,
            vti,
            "2026-02-01",
            "10",
            "2000.00",
        ))
        .unwrap();
        let f = files(&format!("{A},VTI FUND,VTI,{file},250.00,0,,,,\n"), rows);
        let clock = *b.clock();
        let r = f
            .run(b.db_mut(), &clock, &no_start(&[A]), true, None)
            .unwrap();
        assert!(r.errors.is_empty(), "{:?}", r.errors);
        let h = r.holdings[0].clone();
        let days: Vec<String> = h
            .unposted
            .iter()
            .map(|u| format!("{} {}", u.action, u.date))
            .collect();
        (h.differs, h.small, days)
    };
    let label = InvAction::ReinvestDividend.label();
    let named =
        |days: &[&str]| -> Vec<String> { days.iter().map(|d| format!("{label} {d}")).collect() };
    let new = reinvested("2026-12-18", "0.999", "249.75");
    // The balance is from before the reinvestment.
    assert_eq!(check("10", &new), (true, false, named(&["2026-12-18"])));
    // Even one under the rounding limit.
    let tiny = reinvested("2026-12-18", "0.004", "1.00");
    assert_eq!(check("10", &tiny), (true, false, named(&["2026-12-18"])));
    // Two rows not in it yet, together.
    let two = [reinvested("2026-12-17", "0.5", "125.00"), new.clone()].concat();
    assert_eq!(
        check("10", &two),
        (true, false, named(&["2026-12-17", "2026-12-18"]))
    );
    // The balance has them.
    assert_eq!(check("10.999", &new), (false, false, vec![]));
    // The gap goes the other way: shares the book lacks.
    assert_eq!(check("11.998", &new), (true, false, vec![]));
    // Months old: the balance would have it by now.
    let old = reinvested("2026-06-18", "0.999", "249.75");
    assert_eq!(check("10", &old), (true, false, vec![]));
    // Rounding is under 0.01 share.
    assert_eq!(check("10.009", &[]), (true, true, vec![]));
    assert_eq!(check("10.01", &[]), (true, false, vec![]));
}

/// The same file again, its rows now in the register: still named.
#[test]
fn a_row_already_in_the_register_can_be_the_one_not_in_the_balance() {
    let (mut b, a, vti, _) = setup();
    b.invest(&trade(
        InvAction::Buy,
        a,
        vti,
        "2026-02-01",
        "10",
        "2000.00",
    ))
    .unwrap();
    let f = files(
        &format!("{A},VTI FUND,VTI,10,250.00,2500.00,,,,\n"),
        &reinvested("2026-12-18", "1.206", "301.50"),
    );
    run(&mut b, &f, &no_start(&[A]));
    let clock = *b.clock();
    let r = f
        .run(b.db_mut(), &clock, &no_start(&[A]), true, None)
        .unwrap();
    assert_eq!(r.transactions, 0);
    assert_eq!(r.holdings[0].unposted.len(), 1);
}

#[test]
fn a_dry_run_leaves_nothing() {
    let (mut b, a, _, _) = setup();
    let f = files(
        "",
        &[row(
            A,
            "2026-02-01",
            "2026-02-02",
            "Buy",
            "VTI",
            "1",
            "250.00",
            "-250.00",
            "0",
            "-250.00",
        )],
    );
    let clock = *b.clock();
    let r = f
        .run(b.db_mut(), &clock, &VanguardOptions::default(), true, None)
        .unwrap();
    assert!(r.dry_run && !r.committed);
    assert_eq!(r.transactions, 1);
    assert_eq!(register(&b, a).len(), 1);
}

/// A near match can update the register entry to Vanguard's figures
/// instead (#101): shares, price, commission, and amount; the date
/// stays. Refused for that row when the entry is reconciled or its
/// lots were chosen by hand and the shares differ. Rollback puts the
/// old figures back, unless the entry was changed since.
#[test]
fn a_near_match_updates_the_register_entry_to_vanguards_figures() {
    let (mut b, a, vti, vxus) = setup();
    let lot = b
        .invest(&trade(
            InvAction::Buy,
            a,
            vti,
            "2026-04-01",
            "10",
            "2500.00",
        ))
        .unwrap()
        .lots[0]
        .id;
    b.invest(&trade(
        InvAction::Buy,
        a,
        vxus,
        "2026-04-01",
        "10",
        "1000.00",
    ))
    .unwrap();
    // Entered without the fee.
    let sell = b
        .invest(&trade(InvAction::Sell, a, vti, "2026-12-07", "2", "500.00"))
        .unwrap()
        .txn
        .id;
    // Lots chosen by hand; Vanguard has other shares.
    let mut picked = trade(InvAction::Sell, a, vti, "2026-12-08", "1", "250.00");
    picked.lot_method = Some(LotMethod::Specific);
    picked.lots = vec![invest::LotPick {
        lot,
        quantity: q("1"),
    }];
    let picked = b.invest(&picked).unwrap().txn.id;
    // Reconciled; Vanguard has other shares.
    let rec = b
        .invest(&trade(InvAction::Buy, a, vxus, "2026-12-09", "3", "300.00"))
        .unwrap()
        .txn
        .id;
    b.write(|tx| ledger_repo::set_cleared(tx, rec, a, Cleared::Reconciled))
        .unwrap();

    let f = files(
        "",
        &[
            row(
                A,
                "2026-12-07",
                "2026-12-08",
                "Sell",
                "VTI",
                "-2",
                "250.00",
                "500.00",
                "2.16",
                "497.84",
            ),
            row(
                A,
                "2026-12-08",
                "2026-12-09",
                "Sell",
                "VTI",
                "-1.5",
                "166.666667",
                "250.00",
                "0",
                "250.00",
            ),
            row(
                A,
                "2026-12-09",
                "2026-12-10",
                "Buy",
                "VXUS",
                "4",
                "75.00",
                "-300.00",
                "0",
                "-300.00",
            ),
        ],
    );
    let pv = preview(&b, &f, &VanguardOptions::default());
    use VgStatus::Near;
    assert_eq!(
        pv.rows.iter().map(|r| r.status).collect::<Vec<_>>(),
        vec![Near, Near, Near]
    );
    let ids: Vec<i64> = pv.rows.iter().map(|r| r.id).collect();
    let o = VanguardOptions {
        update_near: ids.clone(),
        skip_errors: true,
        ..VanguardOptions::default()
    };
    let pv = preview(&b, &f, &o);
    assert!(pv.rows.iter().all(|r| r.update && !r.chosen));
    assert_eq!(pv.transactions, 0);

    let r = run(&mut b, &f, &o);
    assert_eq!(r.transactions, 0);
    assert_eq!(r.updated, 1);
    assert_eq!(r.errors.len(), 2, "{:?}", r.errors);
    assert!(
        r.errors[0].message.contains("chosen by hand"),
        "{:?}",
        r.errors
    );
    assert!(r.errors[1].message.contains("reconciled"), "{:?}", r.errors);

    let t = repo::get(b.conn(), sell).unwrap();
    assert_eq!(t.txn.date, date("2026-12-07"));
    assert_eq!(t.quantity, Some(q("2")));
    assert_eq!(t.commission, m("2.16"));
    assert_eq!(t.cash, m("497.84"));
    assert_eq!(repo::get(b.conn(), picked).unwrap().quantity, Some(q("1")));
    assert_eq!(repo::get(b.conn(), rec).unwrap().quantity, Some(q("3")));

    // Rollback puts the old figures back.
    let clock = *b.clock();
    let rb = rollback(b.db_mut(), &clock, r.batch.unwrap()).unwrap();
    assert_eq!(rb.transactions, 0);
    assert_eq!(rb.restored, 1);
    let t = repo::get(b.conn(), sell).unwrap();
    assert_eq!(t.commission, Money::ZERO);
    assert_eq!(t.cash, m("500.00"));

    // Changed by hand since: not rolled back.
    let o = VanguardOptions {
        update_near: vec![ids[0]],
        ..VanguardOptions::default()
    };
    let r = run(&mut b, &f, &o);
    assert_eq!(r.updated, 1);
    let mut edit = repo::get(b.conn(), sell).unwrap().to_input();
    edit.commission = m("3.00");
    edit.amount = Some(m("497.00"));
    b.write(|tx| invest::update(tx, sell, &edit, false))
        .unwrap();
    let err = rollback(b.db_mut(), &clock, r.batch.unwrap()).unwrap_err();
    assert!(
        err.to_string().contains("changed or reconciled since"),
        "{err}"
    );
    assert_eq!(repo::get(b.conn(), sell).unwrap().commission, m("3.00"));
}

/// A Transfer (Outgoing) of cash (no fund, no shares) is a Cash out,
/// like a Withdrawal: matched against Cash out entries in the register,
/// otherwise sent to the money source (MIG-205).
#[test]
fn a_cash_transfer_out_is_a_cash_out() {
    let (mut b, a, _, _) = setup();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    for _ in 0..2 {
        let mut out = InvInput::new(a, InvAction::CashOut, date("2026-02-24"));
        out.amount = Some(m("7500.00"));
        out.counterpart = Some(Target::Category(opening));
        b.invest(&out).unwrap();
    }
    let t = |d: &str, amt: &str| row(A, d, d, "Transfer (Outgoing)", "", "0", "0", amt, "0", amt);
    let f = files(
        "",
        &[
            t("2026-02-25", "-7500"),
            t("2026-02-25", "-7500"),
            t("2026-03-02", "-1000.00"),
        ],
    );
    let mut o = no_start(&[A]);
    o.sources.insert(A.to_string(), Target::Category(opening));
    let pv = preview(&b, &f, &o);
    use VgStatus::{Duplicate, New};
    assert_eq!(
        status(&pv, "Transfer (Outgoing)"),
        vec![Duplicate, Duplicate, New]
    );
    assert_eq!(pv.rows[2].action, "Cash out");
    let r = run(&mut b, &f, &o);
    assert_eq!(r.transactions, 1);
    assert_eq!(b.balance(a).unwrap(), m("-6000.00"));
}

const IRA_NO: &str = "90001111";
const ROTH_NO: &str = "90002222";

/// An IRA with 5,000.00 (in VMFXX when it holds the money market as a
/// security, else in cash) and an empty Roth IRA.
fn mmf_conversion_book(ira_mode: MmfMode, roth_mode: MmfMode) -> (Book, AccountId, AccountId) {
    mmf_conversion_book_of(SecurityType::MoneyMarket, ira_mode, roth_mode)
}

fn mmf_conversion_book_of(
    vmfxx_type: SecurityType,
    ira_mode: MmfMode,
    roth_mode: MmfMode,
) -> (Book, AccountId, AccountId) {
    let mut b = Book::new(date("2026-12-19")).unwrap();
    let mut open = |name: &str, number: &str, kind: AccountType, mode: MmfMode| {
        let mut f = AccountFields::new(name, kind);
        f.account_number = number.into();
        f.investment.as_mut().unwrap().mmf_mode = mode;
        b.account_with(&f).unwrap()
    };
    let ira = open("IRA", IRA_NO, AccountType::TraditionalIra, ira_mode);
    let roth = open("Roth", ROTH_NO, AccountType::RothIra, roth_mode);
    let vmfxx = b
        .security("Federal Money Market", "VMFXX", vmfxx_type)
        .unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(ira, InvAction::CashIn, date("2025-01-02"));
    cash.amount = Some(m("5000.00"));
    cash.counterpart = Some(Target::Category(opening));
    b.invest(&cash).unwrap();
    if ira_mode == MmfMode::Security {
        b.invest(&trade(
            InvAction::Buy,
            ira,
            vmfxx,
            "2025-01-02",
            "5000",
            "5000.00",
        ))
        .unwrap();
    }
    (b, ira, roth)
}

/// Both sides of a conversion of 1,200.50 of VMFXX; `net` as the file
/// gives it.
fn mmf_conversion_rows(net: &str) -> Vec<String> {
    let side = |acct, kind, sign: &str| {
        let amount = if net == "0" {
            net.to_string()
        } else {
            format!("{sign}{net}")
        };
        row(
            acct,
            "2026-03-02",
            "2026-03-02",
            kind,
            "VMFXX",
            &format!("{sign}1200.50"),
            "0",
            &amount,
            "0",
            &amount,
        )
    };
    vec![
        side(IRA_NO, "Conversion (outgoing)", "-"),
        side(ROTH_NO, "Conversion (incoming)", ""),
    ]
}

fn in_2026(b: &Book, a: AccountId) -> Vec<(InvAction, bool, Option<Quantity>, Money)> {
    register(b, a)
        .into_iter()
        .filter(|r| r.date >= date("2026-01-01"))
        .map(|r| {
            (
                r.action,
                r.security.is_some(),
                r.quantity,
                Money::from_cents(r.amount.cents().abs()),
            )
        })
        .collect()
}

fn all_in_the_register(b: &Book, f: &VanguardFiles) {
    let pv = preview(b, f, &no_start(&[IRA_NO, ROTH_NO]));
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert!(
        pv.rows.iter().all(|r| r.status == VgStatus::Duplicate),
        "{:?}",
        pv.rows
    );
}

#[test]
fn a_money_market_conversion_to_a_roth_holding_cash_is_a_sale_and_a_cash_conversion() {
    // Without an amount in the file, a share is $1.00.
    for net in ["1200.50", "0"] {
        let (mut b, ira, roth) = mmf_conversion_book(MmfMode::Security, MmfMode::Cash);
        let vti = b.security("Total Stock", "VTI", SecurityType::Etf).unwrap();
        // The Roth spends the cash the next day: not below zero.
        let mut rows = mmf_conversion_rows(net);
        rows.push(row(
            ROTH_NO,
            "2026-03-03",
            "2026-03-03",
            "Buy",
            "VTI",
            "4",
            "300",
            "-1200.00",
            "0",
            "-1200.00",
        ));
        let f = files("", &rows);
        let pv = preview(&b, &f, &VanguardOptions::default());
        assert!(pv.errors.is_empty(), "{:?}", pv.errors);
        assert!(pv.warnings.is_empty(), "{:?}", pv.warnings);
        assert_eq!(
            status(&pv, "Conversion (outgoing)"),
            vec![VgStatus::New, VgStatus::New]
        );
        assert_eq!(status(&pv, "Conversion (incoming)"), vec![VgStatus::Paired]);
        let ids: std::collections::HashSet<i64> = pv.rows.iter().map(|r| r.id).collect();
        assert_eq!(ids.len(), pv.rows.len());

        run(&mut b, &f, &VanguardOptions::default());
        assert_eq!(
            in_2026(&b, ira),
            vec![
                (InvAction::Sell, true, Some(q("1200.50")), m("1200.50")),
                (InvAction::RothConversion, false, None, m("1200.50")),
            ]
        );
        let inc = in_2026(&b, roth);
        assert_eq!(
            inc[0],
            (InvAction::RothConversion, false, None, m("1200.50"))
        );
        assert!(
            register(&b, roth)
                .iter()
                .all(|r| r.security.is_none_or(|s| s == vti))
        );
        all_in_the_register(&b, &f);
    }
}

#[test]
fn a_money_market_conversion_typed_by_hand_is_not_entered_again() {
    // As a sale and a cash conversion.
    let (mut b, ira, roth) = mmf_conversion_book(MmfMode::Security, MmfMode::Cash);
    let vmfxx = securities::find_by_ticker(b.conn(), "VMFXX")
        .unwrap()
        .unwrap()
        .id;
    b.invest(&trade(
        InvAction::Sell,
        ira,
        vmfxx,
        "2026-03-02",
        "1200.50",
        "1200.50",
    ))
    .unwrap();
    let mut conv = InvInput::new(ira, InvAction::RothConversion, date("2026-03-02"));
    conv.to_account = Some(roth);
    conv.amount = Some(m("1200.50"));
    b.invest(&conv).unwrap();
    let f = files("", &mmf_conversion_rows("1200.50"));
    all_in_the_register(&b, &f);

    // In kind, which a book that calls VMFXX a mutual fund allows.
    let (mut b, ira, roth) =
        mmf_conversion_book_of(SecurityType::MutualFund, MmfMode::Security, MmfMode::Cash);
    let mut conv = trade(
        InvAction::RothConversion,
        ira,
        securities::find_by_ticker(b.conn(), "VMFXX")
            .unwrap()
            .unwrap()
            .id,
        "2026-03-02",
        "1200.50",
        "1200.50",
    );
    conv.to_account = Some(roth);
    b.invest(&conv).unwrap();
    all_in_the_register(&b, &f);
}

#[test]
fn a_money_market_conversion_follows_how_each_ira_holds_it() {
    let conv = InvAction::RothConversion;
    let shares = Some(q("1200.50"));
    let amount = m("1200.50");
    let f = files("", &mmf_conversion_rows("1200.50"));
    // In kind, the register's amount is the cash moved: none.
    for (ira_mode, roth_mode, want_ira, want_roth) in [
        (
            MmfMode::Cash,
            MmfMode::Cash,
            vec![(conv, false, None, amount)],
            vec![(conv, false, None, amount)],
        ),
        (
            MmfMode::Security,
            MmfMode::Security,
            vec![(conv, true, shares, Money::ZERO)],
            vec![(conv, true, shares, Money::ZERO)],
        ),
        (
            MmfMode::Cash,
            MmfMode::Security,
            vec![(conv, false, None, amount)],
            vec![
                (InvAction::Buy, true, shares, amount),
                (conv, false, None, amount),
            ],
        ),
    ] {
        let (mut b, ira, roth) = mmf_conversion_book(ira_mode, roth_mode);
        let pv = preview(&b, &f, &VanguardOptions::default());
        assert!(pv.errors.is_empty(), "{:?}", pv.errors);
        assert!(pv.warnings.is_empty(), "{:?}", pv.warnings);
        run(&mut b, &f, &VanguardOptions::default());
        assert_eq!(in_2026(&b, ira), want_ira);
        let mut got = in_2026(&b, roth);
        got.sort_by_key(|r| r.0 != InvAction::Buy);
        assert_eq!(got, want_roth);
        all_in_the_register(&b, &f);
    }
}

/// A QFX of one account that sells 10 VTI on 2026-03-03.
fn sale_qfx(number: &str) -> VanguardFiles {
    let text = format!(
        "OFXHEADER:100\nDATA:OFXSGML\n\n<OFX><INVSTMTMSGSRSV1><INVSTMTTRNRS><INVSTMTRS>\
         <CURDEF>USD<INVACCTFROM><BROKERID>vanguard.com<ACCTID>{number}</INVACCTFROM>\
         <INVTRANLIST><SELLMF><INVSELL><INVTRAN><FITID>S1<DTTRADE>20260303<DTSETTLE>20260303\
         </INVTRAN><SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><UNITS>-10<UNITPRICE>260\
         <TOTAL>2600.00</INVSELL></SELLMF></INVTRANLIST><INVPOSLIST></INVPOSLIST>\
         <INVBAL><AVAILCASH>0.00</INVBAL></INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1>\
         <SECLISTMSGSRSV1><SECLIST><MFINFO><SECINFO><SECID><UNIQUEID>FUNDA\
         <UNIQUEIDTYPE>CUSIP</SECID><SECNAME>Total Stock<TICKER>VTI</SECINFO></MFINFO>\
         </SECLIST></SECLISTMSGSRSV1></OFX>"
    );
    VanguardFiles::new(vec![Staged::new("vg.qfx", text.into_bytes())]).unwrap()
}

#[test]
fn a_qfx_selling_more_than_a_roth_holds_warns_of_a_missing_conversion() {
    // The book, with 10 VTI converted on `converted`.
    let book = |converted: Option<&str>| {
        let (mut b, ira, roth) = mmf_conversion_book(MmfMode::Cash, MmfMode::Cash);
        let vti = b.security("Total Stock", "VTI", SecurityType::Etf).unwrap();
        b.invest(&trade(
            InvAction::Buy,
            ira,
            vti,
            "2025-01-10",
            "20",
            "4000.00",
        ))
        .unwrap();
        if let Some(day) = converted {
            let mut conv = trade(InvAction::RothConversion, ira, vti, day, "10", "2600.00");
            conv.to_account = Some(roth);
            b.invest(&conv).unwrap();
        }
        b
    };
    let b = book(None);
    let hint = |pv: &VgPreview| {
        pv.warnings
            .iter()
            .filter(|w| w.message.contains("Roth conversion"))
            .map(|w| (w.account.clone(), w.message.clone()))
            .collect::<Vec<_>>()
    };
    let o = no_start(&[IRA_NO, ROTH_NO]);
    let f = sale_qfx(ROTH_NO);
    let got = hint(&preview(&b, &f, &o));
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, ROTH_NO);
    assert!(got[0].1.contains("VTI") && got[0].1.contains("CSV"));

    // The traditional IRA holds the shares; a CSV has its conversions.
    assert!(hint(&preview(&b, &sale_qfx(IRA_NO), &o)).is_empty());
    let csv = files(
        "",
        &[row(
            ROTH_NO,
            "2026-03-03",
            "2026-03-03",
            "Sell",
            "VTI",
            "-10",
            "260",
            "2600.00",
            "0",
            "2600.00",
        )],
    );
    assert!(hint(&preview(&b, &csv, &o)).is_empty());

    // A conversion dated after the sale does not cover it; one before does.
    assert_eq!(hint(&preview(&book(Some("2026-03-04")), &f, &o)).len(), 1);
    assert!(hint(&preview(&book(Some("2026-03-02")), &f, &o)).is_empty());
}

/// FA-80: a row whose sign goes against its type reverses another row.
/// It is listed as an error with its amount, never entered as one more.
#[test]
fn a_row_that_reverses_another_is_listed_not_entered() {
    let r = |d: &str, kind: &str, sym: &str, shares: &str, net: &str| {
        row(A, d, d, kind, sym, shares, "50", net, "0", net)
    };
    let (mut b, a, ..) = setup();
    let checking = b.account("Checking", AccountType::Checking).unwrap();
    let f = files(
        "",
        &[
            r("2026-03-25", "Dividend", "VTI", "0", "50.00"),
            r("2026-03-28", "Dividend", "VTI", "0", "-50.00"),
            r("2026-03-28", "Dividend", "VTI", "0", "45.00"),
            // Not the pair of the dividend taken back.
            r("2026-03-28", "Reinvestment", "VTI", "-1", "50.00"),
            r("2026-04-06", "Contribution", "", "0", "500.00"),
            r("2026-04-08", "Contribution", "", "0", "-500.00"),
            r("2026-04-20", "Withdrawal", "", "0", "30.00"),
            r("2026-05-04", "Buy", "VXUS", "10", "-500.00"),
            r("2026-05-06", "Buy", "VXUS", "-10", "500.00"),
            r("2026-05-11", "Sell", "VXUS", "-2", "100.00"),
            r("2026-05-13", "Sell", "VXUS", "2", "-100.00"),
        ],
    );
    let mut o = no_start(&[A]);
    o.sources.insert(A.into(), Target::Account(checking));
    let pv = preview(&b, &f, &o);
    assert_eq!(pv.errors.len(), 6, "{:?}", pv.errors);
    assert!(
        pv.errors[0].message.contains("-50.00"),
        "{}",
        pv.errors[0].message
    );
    assert_eq!(
        status(&pv, "Dividend"),
        vec![VgStatus::New, VgStatus::Error, VgStatus::New]
    );
    assert_eq!(
        status(&pv, "Buy"),
        vec![VgStatus::New, VgStatus::Error],
        "{:?}",
        pv.rows
    );
    let clock = *b.clock();
    let stopped = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(!stopped.committed);
    // Left out by choice, the others are entered.
    o.skip_errors = true;
    let done = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(done.committed, "{:?}", done.errors);
    assert_eq!(done.transactions, 5);
    let c = repo::cash_account(b.conn(), a).unwrap();
    // 10,000 + 50 + 45 + 500 − 500 + 100.
    assert_eq!(
        repo::cash_balance(b.conn(), c, None).unwrap(),
        m("10195.00")
    );

    // Before the start date it is left out like any other row.
    let mut o = VanguardOptions::default();
    o.start_dates.insert(A.into(), Some(date("2026-06-01")));
    assert!(preview(&b, &f, &o).errors.is_empty());
}

/// FA-81: the register entry of a row before the start date is that
/// row's, not a later row's of the same amount.
#[test]
fn a_row_before_the_start_date_keeps_its_register_entry() {
    for (entered, before) in [("2026-06-04", "2026-06-04"), ("2026-06-04", "2026-06-03")] {
        let (mut b, a, ..) = setup();
        let checking = b.account("Checking", AccountType::Checking).unwrap();
        let mut c = InvInput::new(a, InvAction::CashIn, date(entered));
        c.amount = Some(m("100.00"));
        c.counterpart = Some(Target::Account(checking));
        b.invest(&c).unwrap();
        let r = |d: &str| {
            row(
                A,
                d,
                d,
                "Contribution",
                "",
                "0",
                "0",
                "100.00",
                "0",
                "100.00",
            )
        };
        let mut o = VanguardOptions::default();
        o.sources.insert(A.into(), Target::Account(checking));
        o.start_dates.insert(A.into(), Some(date("2026-06-05")));
        let pv = preview(&b, &files("", &[r(before), r("2026-06-09")]), &o);
        assert_eq!(
            status(&pv, "Contribution"),
            vec![VgStatus::BeforeStart, VgStatus::New],
            "{before}"
        );
        assert_eq!(pv.late, 0, "{:?}", pv.warnings);
        // The later row takes the entry nearer to it than to the row
        // before the start.
        let pv = preview(&b, &files("", &[r("2026-05-31"), r("2026-06-05")]), &o);
        assert_eq!(
            status(&pv, "Contribution"),
            vec![VgStatus::BeforeStart, VgStatus::Duplicate]
        );
        assert_eq!(pv.late, 1);
    }
}

/// FA-82: every settlement fund, and a fund the book calls a money
/// market fund, counts as cash in the holdings check.
#[test]
fn money_market_holdings_are_cash_whatever_the_fund() {
    for fund in ["VMFXX", "SPAXX", "FDRXX", "FZFXX", "SPRXX", "EXMMX"] {
        let (mut b, ..) = setup_with(|f| {
            if let Some(i) = f.investment.as_mut() {
                i.mmf_mode = MmfMode::Cash;
            }
        });
        b.security("Example Money Market", "EXMMX", SecurityType::MoneyMarket)
            .unwrap();
        let f = files(
            &format!("{A},MONEY MARKET,{fund},10050,1,10050,,,,\n"),
            &[row(
                A,
                "2026-03-25",
                "2026-03-25",
                "Dividend",
                "VTI",
                "0",
                "0",
                "50.00",
                "0",
                "50.00",
            )],
        );
        let r = run(&mut b, &f, &no_start(&[A]));
        assert!(r.holdings.is_empty(), "{fund}: {:?}", r.holdings);
        assert_eq!(r.cash[0].file, m("10050.00"), "{fund}");
        assert!(!r.cash[0].differs, "{fund}");
    }
}

/// The investment account's institution is the payee of cash moved to or
/// from a checking or savings account, and of nothing else (#175).
#[test]
fn cash_from_or_to_a_bank_account_has_the_institution_as_payee() {
    let t = |d: &str, kind: &str, amt: &str| row(A, d, d, kind, "", "0", "0", amt, "0", amt);
    let f = files(
        "",
        &[
            t("2026-02-03", "Funds Received", "6000.00"),
            t("2026-03-02", "Withdrawal", "-1000.00"),
        ],
    );
    // Institution; the money source, or none for a category; the payee.
    for (institution, source, payee) in [
        (
            " Example Brokers ",
            Some(AccountType::Savings),
            "Example Brokers",
        ),
        (
            "Example Brokers",
            Some(AccountType::Checking),
            "Example Brokers",
        ),
        ("Example Brokers", Some(AccountType::Cash), ""),
        ("Example Brokers", None, ""),
        ("  ", Some(AccountType::Savings), ""),
    ] {
        let (mut b, a, _, _) = setup();
        let mut fields = kansha_core::persistence::accounts::get(b.conn(), a)
            .unwrap()
            .fields;
        fields.institution = institution.into();
        b.write(|tx| kansha_core::persistence::accounts::update(tx, a, &fields))
            .unwrap();
        let source = match source {
            Some(kind) => Target::Account(b.account("Bank", kind).unwrap()),
            None => Target::Category(b.find_category("Opening Balance").unwrap().unwrap()),
        };
        let mut o = no_start(&[A]);
        o.sources.insert(A.into(), source);
        assert_eq!(run(&mut b, &f, &o).transactions, 2);
        let name = |b: &Book, id| {
            let p = kansha_core::ledger::get(b.conn(), id).unwrap().payee;
            p.map_or(String::new(), |p| {
                kansha_core::persistence::payees::get(b.conn(), p)
                    .unwrap()
                    .fields
                    .name
            })
        };
        let moved: Vec<InvRegisterRow> = register(&b, a)
            .into_iter()
            .filter(|r| r.date == date("2026-02-03") || r.date == date("2026-03-02"))
            .collect();
        assert_eq!(moved.len(), 2);
        for r in &moved {
            assert_eq!(name(&b, r.txn_id), payee, "{institution:?} {source:?}");
        }
        if payee.is_empty() {
            continue;
        }
        // One changed by hand stays when the file comes in again.
        let other = b.payee("Somebody Else").unwrap();
        let mut i = repo::get(b.conn(), moved[0].txn_id).unwrap().to_input();
        i.payee = Some(other);
        b.write(|tx| invest::update(tx, moved[0].txn_id, &i, false))
            .unwrap();
        assert_eq!(run(&mut b, &f, &o).transactions, 0);
        assert_eq!(name(&b, moved[0].txn_id), "Somebody Else");
        assert_eq!(name(&b, moved[1].txn_id), payee);
    }
}
