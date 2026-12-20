//! Vanguard transaction download (MIG-205): pairing, the duplicate
//! rules, start dates, the money market, money sources, conversions,
//! gifts, lots chosen by hand, holdings, and rollback. Made-up account
//! numbers and amounts only.

use kansha_core::accounts::{AccountFields, AccountId, AccountType, LotMethod, MmfMode};
use kansha_core::categories::CategoryKind;
use kansha_core::date::Clock;
use kansha_core::import::vanguard::{
    ShareOutChoice, VanguardFiles, VanguardOptions, VgPreview, VgResult, VgStatus,
};
use kansha_core::import::{Staged, rollback};
use kansha_core::invest::{self, InvAction, InvInput, InvRegisterRow};
use kansha_core::ledger::{Cleared, Target};
use kansha_core::persistence::{invest as repo, securities, settings};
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
    // be before the start date.
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(pv.accounts[0].default_start, Some(date("2026-07-01")));
    assert_eq!(pv.before_start, 4);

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
    let pv = preview(&b, &f, &VanguardOptions::default());
    assert_eq!(pv.accounts[0].start_date, Some(date("2026-01-02")));
    assert_eq!(pv.before_start, 1);
    assert_eq!(pv.transactions, 1);
    let mut o = VanguardOptions::default();
    o.start_dates.insert(A.into(), Some(date("2026-03-01")));
    assert_eq!(preview(&b, &f, &o).before_start, 2);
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
