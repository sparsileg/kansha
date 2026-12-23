//! Investment downloads in QFX (MIG-208, #109): read into the Vanguard
//! import's planning, duplicate and rollback code; rows taken kept by
//! FITID. Made-up broker, account numbers, funds and amounts only.

use kansha_core::accounts::{AccountFields, AccountId, AccountType, MmfMode};
use kansha_core::date::Clock;
use kansha_core::import::vanguard::{VanguardFiles, VanguardOptions, VgPreview, VgStatus};
use kansha_core::import::{Staged, rollback};
use kansha_core::invest::{InvAction, InvInput};
use kansha_core::ledger::Target;
use kansha_core::persistence::invest as repo;
use kansha_core::securities::SecurityType;
use kansha_core::testkit::Book;
use kansha_core::{Money, Quantity};

use crate::fixture::date;

const ACCT: &str = "11112222";

fn m(s: &str) -> Money {
    s.parse().unwrap()
}
fn q(s: &str) -> Quantity {
    s.parse().unwrap()
}

const SECS: &str = "<MFINFO><SECINFO><SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID>\
    <SECNAME>EXAMPLE FUND A<TICKER>EXAAX</SECINFO></MFINFO>\
    <MFINFO><SECINFO><SECID><UNIQUEID>SETTLE<UNIQUEIDTYPE>CUSIP</SECID>\
    <SECNAME>FEDERAL MONEY MARKET<TICKER>VMFXX</SECINFO></MFINFO>";

fn qfx(body: &[String]) -> String {
    format!(
        "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\n\r\n<OFX>\r\n<INVSTMTMSGSRSV1>\
         <INVSTMTTRNRS><INVSTMTRS><DTASOF>20260320<CURDEF>USD\r\n\
         <INVACCTFROM><BROKERID>broker.example<ACCTID>{ACCT}</INVACCTFROM>\r\n<INVTRANLIST>\r\n{}\
         </INVTRANLIST>\r\n</INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1>\r\n\
         <SECLISTMSGSRSV1><SECLIST>{SECS}</SECLIST></SECLISTMSGSRSV1></OFX>\r\n",
        body.concat()
    )
}

fn trade(
    kind: &str,
    fitid: &str,
    day: &str,
    sec: &str,
    units: &str,
    price: &str,
    total: &str,
) -> String {
    let inner = if kind.starts_with("BUY") {
        "INVBUY"
    } else {
        "INVSELL"
    };
    format!(
        "<{kind}><{inner}><INVTRAN><FITID>{fitid}<DTTRADE>202603{day}<DTSETTLE>202603{day}</INVTRAN>\
         <SECID><UNIQUEID>{sec}<UNIQUEIDTYPE>CUSIP</SECID><UNITS>{units}<UNITPRICE>{price}\
         <TOTAL>{total}</{inner}></{kind}>\r\n"
    )
}

fn reinvest(fitid: &str, day: &str, sec: &str, units: &str, price: &str, total: &str) -> String {
    format!(
        "<REINVEST><INVTRAN><FITID>{fitid}<DTTRADE>202603{day}</INVTRAN>\
         <SECID><UNIQUEID>{sec}<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
         <TOTAL>-{total}<UNITS>{units}<UNITPRICE>{price}</REINVEST>\r\n"
    )
}

fn deposit(fitid: &str, day: &str, amount: &str) -> String {
    format!(
        "<INVBANKTRAN><STMTTRN><TRNTYPE>CREDIT<DTPOSTED>202603{day}<TRNAMT>{amount}\
         <FITID>{fitid}<NAME>Deposit</STMTTRN><SUBACCTFUND>CASH</INVBANKTRAN>\r\n"
    )
}

/// A deposit swept into the settlement fund; a purchase paid from it;
/// a reinvested dividend; the settlement fund's own dividend.
fn march() -> Vec<String> {
    vec![
        deposit("D1", "02", "1000.00"),
        trade("BUYMF", "W1", "02", "SETTLE", "1000", "1", "-1000.00"),
        trade("BUYMF", "B1", "05", "FUNDA", "10", "50", "-500.00"),
        trade("SELLMF", "W2", "05", "SETTLE", "-500", "1", "500.00"),
        reinvest("R1", "10", "FUNDA", "0.5", "50", "25.00"),
        reinvest("R2", "16", "SETTLE", "1.23", "1", "1.23"),
    ]
}

fn files(name: &str, body: &[String]) -> VanguardFiles {
    VanguardFiles::new(vec![Staged::new(name, qfx(body).into_bytes())]).unwrap()
}

/// A brokerage account with 10,000.00 cash, the settlement fund held as
/// cash, money coming from checking.
fn setup() -> (Book, AccountId, VanguardOptions) {
    let mut b = Book::new(date("2026-03-20")).unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let checking = b.account("Checking", AccountType::Checking).unwrap();
    let mut fields = AccountFields::new("Brokerage", AccountType::Brokerage);
    fields.account_number = ACCT.into();
    if let Some(i) = fields.investment.as_mut() {
        i.mmf_mode = MmfMode::Cash;
    }
    let a = b.account_with(&fields).unwrap();
    let mut c = InvInput::new(a, InvAction::CashIn, date("2026-01-02"));
    c.amount = Some(m("10000.00"));
    c.counterpart = Some(Target::Category(opening));
    b.invest(&c).unwrap();
    b.security("Example Fund A", "EXAAX", SecurityType::MutualFund)
        .unwrap();
    let mut o = VanguardOptions::default();
    o.start_dates.insert(ACCT.into(), None);
    o.sources.insert(ACCT.into(), Target::Account(checking));
    (b, a, o)
}

fn preview(b: &Book, f: &VanguardFiles, o: &VanguardOptions) -> VgPreview {
    f.preview(b.conn(), b.clock().today(), o).unwrap()
}

fn cash(b: &Book, a: AccountId) -> Money {
    let c = repo::cash_account(b.conn(), a).unwrap();
    repo::cash_balance(b.conn(), c, None).unwrap()
}

fn fitids(b: &Book) -> i64 {
    b.conn()
        .query_row("SELECT count(*) FROM import_fitid", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn a_qfx_download_imports_and_a_second_download_leaves_out_its_fitids() {
    let (mut b, a, o) = setup();
    let f = files("march.qfx", &march());
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let rows: Vec<(&str, &str, VgStatus)> = pv
        .rows
        .iter()
        .map(|r| (r.action.as_str(), r.vanguard.as_str(), r.status))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("Cash in", "Funds received", VgStatus::New),
            ("", "Sweep in", VgStatus::LeftOut),
            ("Buy", "Buy", VgStatus::New),
            ("", "Sweep out", VgStatus::LeftOut),
            ("Reinvest div", "Dividend + Reinvestment", VgStatus::New),
            ("Dividend", "Dividend", VgStatus::New),
            ("", "Reinvestment", VgStatus::LeftOut),
        ]
    );
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    assert_eq!(r.transactions, 4);
    // 10,000 + 1,000 deposited − 500 bought + 1.23 money market dividend.
    assert_eq!(cash(&b, a), m("10501.23"));
    let batch = r.batch.unwrap();
    let format: String = b
        .conn()
        .query_row(
            "SELECT format FROM import_batch WHERE id = ?1",
            [batch],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(format, "qfx");
    // Deposit, buy, the reinvestment's two rows, the dividend.
    assert_eq!(fitids(&b), 5);

    // A later download of overlapping days: the buy re-dated beyond the
    // register's window is still left out by its FITID; a new row is
    // taken.
    let mut later = march();
    later[2] = trade("BUYMF", "B1", "19", "FUNDA", "10", "50", "-500.00");
    later[3] = trade("SELLMF", "W2", "19", "SETTLE", "-500", "1", "500.00");
    later.push(reinvest("R3", "19", "FUNDA", "0.2", "50", "10.00"));
    let f2 = files("later.qfx", &later);
    let pv = preview(&b, &f2, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert_eq!(pv.transactions, 1);
    let buy = pv.rows.iter().find(|r| r.vanguard == "Buy").unwrap();
    assert_eq!(buy.status, VgStatus::Duplicate);
    assert!(buy.note.contains("FITID"), "{}", buy.note);
    // Its new date is named (#125).
    assert!(buy.check && pv.changed == 1, "{}", buy.note);
    assert!(buy.note.contains("dated 2026-03-19 here, 2026-03-05"));
    assert!(buy.matched.is_some());
    let r2 = f2.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r2.committed, "{:?}", r2.errors);
    assert_eq!(r2.transactions, 1);
    assert_eq!(fitids(&b), 7);

    // Rolled back newest first: its FITIDs go with it.
    rollback(b.db_mut(), &clock, r2.batch.unwrap()).unwrap();
    assert_eq!(fitids(&b), 5);
    rollback(b.db_mut(), &clock, batch).unwrap();
    assert_eq!(fitids(&b), 0);
    assert_eq!(cash(&b, a), m("10000.00"));
}

/// Vanguard lists a dividend and its later reinvestment as two rows; the
/// reinvestment alone may have been imported before they were paired.
#[test]
fn a_dividend_reinvested_later_is_entered_once() {
    let (mut b, a, o) = setup();
    let clock = *b.clock();
    let re = reinvest("R1", "09", "FUNDA", "0.5", "50", "25.00");
    let div = "<INCOME><INVTRAN><FITID>I1<DTTRADE>20260306<DTSETTLE>20260309</INVTRAN>\
        <SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV\
        <TOTAL>25.00</INCOME>\r\n"
        .to_string();
    let both = files("both.qfx", &[div, re.clone()]);
    let pv = preview(&b, &both, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert_eq!(pv.transactions, 1);
    assert_eq!(pv.rows[0].date, date("2026-03-09"));
    let before = cash(&b, a);
    let r = both.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed);
    assert_eq!(cash(&b, a), before);
    let pv = preview(&b, &both, &o);
    assert_eq!((pv.transactions, pv.duplicates), (0, 1));

    // The reinvestment imported by itself, then both rows.
    let (mut b, _, o) = setup();
    let r = files("one.qfx", &[re])
        .run(b.db_mut(), &clock, &o, false, None)
        .unwrap();
    assert!(r.committed);
    let pv = preview(&b, &both, &o);
    assert_eq!((pv.transactions, pv.duplicates), (0, 1));
}

/// A row taken by FITID stays left out when the broker corrects it, and
/// both figures are named; the same file again names nothing (#125).
#[test]
fn a_row_changed_since_it_was_imported_is_named() {
    let (mut b, a, o) = setup();
    let clock = *b.clock();
    let f = files("march.qfx", &march());
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    let again = preview(&b, &f, &o);
    assert_eq!((again.transactions, again.changed, again.late), (0, 0, 0));
    assert!(again.warnings.is_empty(), "{:?}", again.warnings);

    let mut fixed = march();
    fixed[4] = reinvest("R1", "10", "FUNDA", "0.6", "50", "30.00");
    let pv = preview(&b, &files("fixed.qfx", &fixed), &o);
    assert_eq!((pv.transactions, pv.changed), (0, 1));
    let row = pv.rows.iter().find(|r| r.check).unwrap();
    assert_eq!(row.status, VgStatus::Duplicate);
    assert_eq!(pv.warnings.len(), 1, "{:?}", pv.warnings);
    let w = &pv.warnings[0].message;
    assert!(
        w.contains("amount 30.00 here, 25.00 in the register"),
        "{w}"
    );
    assert!(w.contains("shares 0.6 here, 0.5 in the register"), "{w}");
    // The register keeps its figures.
    assert_eq!(cash(&b, a), m("10501.23"));
}

/// Two rows that went to one hand-typed entry are compared as their
/// total (#125).
#[test]
fn rows_taken_as_a_total_are_compared_as_a_total() {
    let (mut b, a, o) = setup();
    let fund = kansha_core::persistence::securities::find_by_ticker(b.conn(), "EXAAX")
        .unwrap()
        .unwrap()
        .id;
    let mut buy = InvInput::new(a, InvAction::Buy, date("2026-03-05"));
    buy.security = Some(fund);
    buy.quantity = Some(q("10"));
    buy.amount = Some(m("500.00"));
    b.invest(&buy).unwrap();
    let body = |second: &str, total: &str| {
        vec![
            trade("BUYMF", "B1", "05", "FUNDA", "4", "50", "-200.00"),
            trade("BUYMF", "B2", "05", "FUNDA", second, "50", total),
        ]
    };
    let clock = *b.clock();
    let f = files("two.qfx", &body("6", "-300.00"));
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed && r.transactions == 0, "{:?}", r.errors);
    assert_eq!(preview(&b, &f, &o).changed, 0);
    let pv = preview(&b, &files("two2.qfx", &body("7", "-350.00")), &o);
    assert_eq!(pv.changed, 2);
    assert!(
        pv.warnings[0]
            .message
            .contains("amount 550.00 here, 500.00 in the register"),
        "{:?}",
        pv.warnings
    );
}

#[test]
fn a_row_whose_transaction_was_deleted_stays_out_and_says_so() {
    let (mut b, _, o) = setup();
    let f = files("march.qfx", &march());
    let clock = *b.clock();
    assert!(
        f.run(b.db_mut(), &clock, &o, false, None)
            .unwrap()
            .committed
    );
    let buy = |b: &Book| {
        preview(b, &f, &o)
            .rows
            .into_iter()
            .find(|r| r.vanguard == "Buy")
            .unwrap()
    };
    let id = buy(&b).matched.unwrap();
    b.write(|tx| kansha_core::invest::delete(tx, id, false))
        .unwrap();
    let row = buy(&b);
    assert_eq!(row.status, VgStatus::Duplicate);
    assert_eq!(row.matched, None);
    assert_eq!(row.note, "imported before, since deleted");
    assert_eq!(preview(&b, &f, &o).transactions, 0);
}

#[test]
fn a_row_already_in_the_register_is_taken_and_a_near_match_left_undecided_is_not() {
    let (mut b, a, o) = setup();
    let exa = kansha_core::persistence::securities::find_by_ticker(b.conn(), "EXAAX")
        .unwrap()
        .unwrap()
        .id;
    // Typed by hand: the buy exactly, a second buy with other shares.
    for (day, shares) in [("2026-03-05", "10"), ("2026-03-12", "7")] {
        let mut i = InvInput::new(a, InvAction::Buy, date(day));
        i.security = Some(exa);
        i.quantity = Some(q(shares));
        i.amount = Some(m("500.00"));
        b.invest(&i).unwrap();
    }
    let f = files(
        "march.qfx",
        &[
            trade("BUYMF", "B1", "05", "FUNDA", "10", "50", "-500.00"),
            trade("BUYMF", "B2", "12", "FUNDA", "8", "62.5", "-500.00"),
        ],
    );
    let pv = preview(&b, &f, &o);
    let st: Vec<VgStatus> = pv.rows.iter().map(|r| r.status).collect();
    assert_eq!(st, vec![VgStatus::Duplicate, VgStatus::Near]);
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    assert_eq!(r.transactions, 0);
    let kept: Vec<String> = {
        let mut s = b.conn().prepare("SELECT fitid FROM import_fitid").unwrap();
        s.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(kept, vec!["B1".to_string()]);
}

#[test]
fn a_card_download_is_refused_with_a_reason() {
    let card = "OFXHEADER:100\n\n<OFX><CREDITCARDMSGSRSV1><CCSTMTTRNRS><CCSTMTRS>\
        <CURDEF>USD</CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>";
    let e = VanguardFiles::new(vec![Staged::new("card.qfx", card.as_bytes().to_vec())])
        .err()
        .unwrap();
    assert!(e.to_string().contains("no investment statement"), "{e}");
}

#[test]
fn a_card_download_and_an_investment_download_roll_back_in_either_order() {
    use kansha_core::import::bank::{BankFile, BankOptions};
    use kansha_core::persistence::imports;
    // Rollback order is per account (MIG-080, #114): the card and the
    // brokerage share none.
    let (mut b, _, o) = setup();
    let mut card = AccountFields::new("Card", AccountType::CreditCard);
    card.account_number = "4111 0000 0000 5063".into();
    b.account_with(&card).unwrap();
    let qfx_card = "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\n\r\n\
        <OFX><CREDITCARDMSGSRSV1><CCSTMTTRNRS><TRNUID>1<CCSTMTRS><CURDEF>USD\
        <CCACCTFROM><ACCTID>000000-5063</CCACCTFROM><BANKTRANLIST>\
        <STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20260310120000<TRNAMT>-12.00\
        <FITID>C1<NAME>SHOP</STMTTRN></BANKTRANLIST>\
        </CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>";
    let clock = *b.clock();
    let card_file = BankFile::new("card.qfx", qfx_card.as_bytes().to_vec()).unwrap();
    let r = card_file
        .run(b.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!(r.added, 1);
    let r = files("march.qfx", &march())
        .run(b.db_mut(), &clock, &o, false, None)
        .unwrap();
    assert!(r.committed, "{:?}", r.errors);
    let list = imports::list(b.conn()).unwrap();
    assert!(
        list.iter()
            .all(|x| x.can_roll_back && x.blocked_by.is_none())
    );
    let (vanguard, card_batch) = (list[0].id, list[1].id);
    rollback(b.db_mut(), &clock, card_batch).unwrap();
    rollback(b.db_mut(), &clock, vanguard).unwrap();
}
