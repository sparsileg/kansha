//! Investment downloads in QFX (MIG-208, #109): read into the Vanguard
//! import's planning, duplicate and rollback code; rows taken kept by
//! FITID. Made-up broker, account numbers, funds and amounts only.

use kansha_core::accounts::{AccountFields, AccountId, AccountType, MmfMode};
use kansha_core::date::Clock;
use kansha_core::import::vanguard::{
    VanguardFiles, VanguardOptions, VgPreview, VgResult, VgStatus,
};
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

fn income(fitid: &str, day: &str, total: &str) -> String {
    format!(
        "<INCOME><INVTRAN><FITID>{fitid}<DTTRADE>202603{day}<DTSETTLE>202603{day}</INVTRAN>\
         <SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><INCOMETYPE>DIV<TOTAL>{total}\
         <SUBACCTSEC>CASH<SUBACCTFUND>CASH</INCOME>\r\n"
    )
}

/// FA-80: income, a purchase and a sale taken back are listed with their
/// amounts; the settlement fund's sweeps of them add no cash rows.
#[test]
fn a_transaction_taken_back_is_listed_not_entered() {
    let (mut b, a, mut o) = setup();
    let f = files(
        "march.qfx",
        &[
            income("I1", "05", "20.00"),
            trade("BUYMF", "W1", "05", "SETTLE", "20", "1", "-20.00"),
            income("I2", "09", "-20.00"),
            trade("SELLMF", "W2", "09", "SETTLE", "-20", "1", "20.00"),
            income("I3", "09", "18.00"),
            trade("BUYMF", "W3", "09", "SETTLE", "18", "1", "-18.00"),
            trade("BUYMF", "B1", "10", "FUNDA", "10", "50", "-500.00"),
            trade("BUYMF", "B2", "11", "FUNDA", "-10", "50", "500.00"),
            trade("SELLMF", "S1", "16", "FUNDA", "-2", "50", "100.00"),
            trade("SELLMF", "S2", "17", "FUNDA", "2", "50", "-100.00"),
        ],
    );
    let pv = preview(&b, &f, &o);
    assert_eq!(pv.errors.len(), 3, "{:?}", pv.errors);
    assert!(pv.errors[0].message.contains("-20.00"));
    assert!(
        pv.rows
            .iter()
            .all(|r| r.vanguard != "Withdrawal" && r.vanguard != "Funds received"),
        "{:?}",
        pv.rows
    );
    o.skip_errors = true;
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    // 10,000 + 20 + 18 − 500 + 100; what was taken back is entered by hand.
    assert_eq!(cash(&b, a), m("9638.00"));
}

// --- Holdings: one file for each account (#173), the cash deposit (#174) ---

/// An investment download with only holdings: the day they are of, the
/// positions (security, units), and the available cash.
fn held(name: &str, acct: &str, as_of: &str, pos: &[(&str, &str)], avail: &str) -> Staged {
    held_with(name, acct, as_of, "", pos, avail)
}

fn held_with(
    name: &str,
    acct: &str,
    as_of: &str,
    body: &str,
    pos: &[(&str, &str)],
    avail: &str,
) -> Staged {
    let day = if as_of.is_empty() {
        String::new()
    } else {
        format!("<DTASOF>{as_of}")
    };
    let positions: String = pos
        .iter()
        .map(|(sec, units)| {
            let price = if *sec == "FUNDA" { "50" } else { "1" };
            format!(
                "<POSMF><INVPOS><SECID><UNIQUEID>{sec}<UNIQUEIDTYPE>CUSIP</SECID>\
                 <UNITS>{units}<UNITPRICE>{price}</INVPOS></POSMF>"
            )
        })
        .collect();
    let text = format!(
        "OFXHEADER:100\r\n\r\n<OFX><INVSTMTMSGSRSV1><INVSTMTTRNRS><INVSTMTRS>{day}<CURDEF>USD\
         <INVACCTFROM><BROKERID>broker.example<ACCTID>{acct}</INVACCTFROM>\
         <INVTRANLIST>{body}</INVTRANLIST><INVPOSLIST>{positions}</INVPOSLIST>\
         <INVBAL><AVAILCASH>{avail}</INVBAL></INVSTMTRS></INVSTMTTRNRS></INVSTMTMSGSRSV1>\
         <SECLISTMSGSRSV1><SECLIST>{SECS}<MFINFO><SECINFO><SECID><UNIQUEID>PBK1\
         <UNIQUEIDTYPE>CUSIP</SECID><SECNAME>VANGUARD CASH DEPOSIT<TICKER>PBK1</SECINFO></MFINFO>\
         <MFINFO><SECINFO><SECID><UNIQUEID>FUNDC<UNIQUEIDTYPE>CUSIP</SECID>\
         <SECNAME>Example Trust C<TICKER>FUNDC</SECINFO></MFINFO>\
         </SECLIST></SECLISTMSGSRSV1></OFX>"
    );
    Staged::new(name, text.into_bytes())
}

/// The book of [`setup`] with 100 shares of EXAAX and 5,000.00 cash.
fn held_book() -> (Book, AccountId, VanguardOptions) {
    let (mut b, a, mut o) = setup();
    let fund = kansha_core::persistence::securities::find_by_ticker(b.conn(), "EXAAX")
        .unwrap()
        .unwrap()
        .id;
    let mut i = InvInput::new(a, InvAction::Buy, date("2026-02-02"));
    i.security = Some(fund);
    i.quantity = Some(q("100"));
    i.price = Some("50".parse().unwrap());
    i.amount = Some(m("5000.00"));
    b.invest(&i).unwrap();
    // Asked to adjust: what a tick in the window sends.
    o.adjust.push(kansha_core::import::vanguard::VgAdjust {
        number: ACCT.into(),
        security: "EXAAX".into(),
    });
    (b, a, o)
}

fn check(b: &mut Book, files: Vec<Staged>, o: &VanguardOptions) -> VgResult {
    let f = VanguardFiles::new(files).unwrap();
    let clock = *b.clock();
    f.run(b.db_mut(), &clock, o, false, None).unwrap()
}

/// Each holding's shares and the cash, on the files' side.
fn on_file(r: &VgResult) -> (Vec<(String, Quantity)>, Vec<Money>) {
    (
        r.holdings
            .iter()
            .map(|h| (h.security.clone(), h.file))
            .collect(),
        r.cash.iter().map(|c| c.file).collect(),
    )
}

#[test]
fn an_accounts_holdings_in_two_files_are_counted_once() {
    // The same day, and no day in either.
    for day in ["20260320", ""] {
        let (mut b, a, o) = held_book();
        let r = check(
            &mut b,
            vec![
                held("month.qfx", ACCT, day, &[("FUNDA", "100")], "5000.00"),
                held("year.qfx", ACCT, day, &[("FUNDA", "100")], "5000.00"),
            ],
            &o,
        );
        assert_eq!(
            on_file(&r),
            (vec![("EXAAX".into(), q("100"))], vec![m("5000.00")]),
            "{day}"
        );
        assert!(!r.holdings[0].differs && !r.cash[0].differs);
        assert_eq!(r.adjustments, 0);
        assert_eq!(cash(&b, a), m("5000.00"));
        assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
        assert!(r.notes[0].message.contains("month.qfx"), "{:?}", r.notes);
    }
}

#[test]
fn the_newest_of_an_accounts_holdings_are_checked() {
    for newest_first in [true, false] {
        let (mut b, _, o) = held_book();
        let mut files = vec![
            held("new.qfx", ACCT, "20260320", &[("FUNDA", "100")], "5000.00"),
            held("old.qfx", ACCT, "20260227", &[("FUNDA", "90")], "5500.00"),
        ];
        if !newest_first {
            files.reverse();
        }
        let r = check(&mut b, files, &o);
        assert_eq!(
            on_file(&r),
            (vec![("EXAAX".into(), q("100"))], vec![m("5000.00")])
        );
        assert_eq!(r.adjustments, 0);
        assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
        assert!(r.notes[0].message.contains("new.qfx"), "{:?}", r.notes);
        assert!(r.notes[0].message.contains("2026-03-20"), "{:?}", r.notes);
    }
}

#[test]
fn holdings_that_differ_with_nothing_to_choose_by_are_not_checked() {
    // Shares apart, cash apart; no day, the same day, a day in one only.
    for (days, shares, avail) in [
        (["", ""], "90", "5000.00"),
        (["20260320", "20260320"], "90", "5000.00"),
        (["20260320", ""], "90", "5000.00"),
        (["", ""], "100", "5500.00"),
    ] {
        let (mut b, _, o) = held_book();
        let r = check(
            &mut b,
            vec![
                held("a.qfx", ACCT, days[0], &[("FUNDA", shares)], avail),
                held("b.qfx", ACCT, days[1], &[("FUNDA", "100")], "5000.00"),
            ],
            &o,
        );
        assert!(r.committed);
        assert_eq!(r.adjustments, 0);
        assert_eq!(on_file(&r), (vec![], vec![]));
        assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
        let n = &r.notes[0];
        assert_eq!(n.account, ACCT);
        assert!(
            n.message.contains("a.qfx") && n.message.contains("b.qfx"),
            "{n:?}"
        );
        let what = if shares == "90" { "EXAAX" } else { "cash" };
        assert!(n.message.contains(what), "{n:?}");
    }
}

#[test]
fn two_accounts_in_two_files_are_each_checked_and_a_fund_on_two_lines_is_added_up() {
    let (mut b, _, mut o) = held_book();
    let mut fields = AccountFields::new("Second", AccountType::Brokerage);
    fields.account_number = "33334444".into();
    b.account_with(&fields).unwrap();
    o.start_dates.insert("33334444".into(), None);
    let r = check(
        &mut b,
        vec![
            held(
                "a.qfx",
                ACCT,
                "20260320",
                &[("FUNDA", "60"), ("FUNDA", "40")],
                "5000.00",
            ),
            held("b.qfx", "33334444", "20260227", &[], "7.00"),
        ],
        &o,
    );
    assert_eq!(
        on_file(&r),
        (
            vec![("EXAAX".into(), q("100"))],
            vec![m("5000.00"), m("7.00")]
        )
    );
    assert!(!r.holdings[0].differs && !r.cash[0].differs);
    assert!(r.cash[1].differs);
    assert_eq!(r.adjustments, 0);
    assert!(r.notes.is_empty(), "{:?}", r.notes);
}

/// A purchase of one share of EXAAX for 50.00.
fn settling(traded: &str, settles: &str) -> String {
    format!(
        "<BUYMF><INVBUY><INVTRAN><FITID>B9<DTTRADE>{traded}<DTSETTLE>{settles}</INVTRAN>\
         <SECID><UNIQUEID>FUNDA<UNIQUEIDTYPE>CUSIP</SECID><UNITS>1<UNITPRICE>50\
         <TOTAL>-50.00</INVBUY></BUYMF>"
    )
}

#[test]
fn the_cash_deposit_is_cash_whatever_the_available_cash_says() {
    let run = |body: &str, deposit: &str, avail: &str| {
        let (mut b, _, o) = held_book();
        let shares = if body.is_empty() { "100" } else { "101" };
        let pos = [("PBK1", deposit), ("FUNDA", shares)];
        check(
            &mut b,
            vec![held_with("m.qfx", ACCT, "20260320", body, &pos, avail)],
            &o,
        )
    };
    // The same money, listed twice in the file.
    let r = run("", "5000", "5000.00");
    assert_eq!(
        on_file(&r),
        (vec![("EXAAX".into(), q("100"))], vec![m("5000.00")])
    );
    assert!(r.notes.is_empty(), "{:?}", r.notes);

    // A purchase still settling is out of the cash, not yet out of the
    // deposit.
    let r = run(&settling("20260320", "20260323"), "5000", "4950.00");
    assert_eq!(
        on_file(&r),
        (vec![("EXAAX".into(), q("101"))], vec![m("4950.00")])
    );
    assert!(!r.holdings[0].differs && !r.cash[0].differs);
    assert_eq!(r.notes.len(), 1, "{:?}", r.notes);
    assert!(r.notes[0].message.contains("50.00"), "{:?}", r.notes);

    // A purchase that had settled explains nothing.
    let r = run(&settling("20260318", "20260319"), "5000", "4950.00");
    assert_eq!(on_file(&r).1, vec![m("5000.00")]);
    assert!(r.cash[0].differs && r.notes.is_empty());

    // Nothing explains it: the Cash line shows the difference.
    let r = run("", "5025", "0.00");
    assert_eq!(
        on_file(&r),
        (vec![("EXAAX".into(), q("100"))], vec![m("5025.00")])
    );
    assert!(r.cash[0].differs && r.notes.is_empty());
}

#[test]
fn another_fund_with_its_id_for_a_ticker_is_listed() {
    let (mut b, _, o) = held_book();
    let r = check(
        &mut b,
        vec![held(
            "m.qfx",
            ACCT,
            "20260320",
            &[("FUNDA", "100"), ("FUNDC", "7")],
            "5000.00",
        )],
        &o,
    );
    assert_eq!(
        on_file(&r),
        (
            vec![("EXAAX".into(), q("100")), ("FUNDC".into(), q("7"))],
            vec![m("5000.00")]
        )
    );
}
