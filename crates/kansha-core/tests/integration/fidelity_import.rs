//! Fidelity account history download (MIG-206): read through the
//! Vanguard import's planning, duplicate and rollback code. Made-up
//! account numbers, funds and amounts only.

use kansha_core::accounts::{AccountFields, AccountId, AccountType, MmfMode};
use kansha_core::date::Clock;
use kansha_core::import::Staged;
use kansha_core::import::vanguard::{VanguardFiles, VanguardOptions, VgPreview, VgStatus};
use kansha_core::invest::{self, InvAction, InvInput, InvRegisterRow};
use kansha_core::ledger::Target;
use kansha_core::persistence::invest as repo;
use kansha_core::securities::SecurityType;
use kansha_core::testkit::Book;
use kansha_core::{Money, Price, Quantity};

use crate::fixture::date;

const IRA: &str = "111222333";
const HSA: &str = "444555666";

const HEAD: &str = "Run Date,Account,Account Number,Action,Symbol,Description,Type,\
Price ($),Quantity,Commission ($),Fees ($),Accrued Interest ($),Amount ($),Settlement Date\n";

const FOOT: &str = "\n\"The data and information in this spreadsheet is provided to you solely for your use, and is not for distribution.\"\n\
\"informational purposes only, and is not intended to provide advice, nor should it be construed as an offer\"\n\
recommendation for any security by Fidelity or any third party. Data, as of the date it was\n\
\n\
\"Brokerage services are provided by Fidelity Brokerage Services LLC (FBS), 1 Main Street, Town, RI 00000.\"\n\
\n\
Date downloaded 12/20/2026 02:05 pm\n";

fn m(s: &str) -> Money {
    s.parse().unwrap()
}
fn q(s: &str) -> Quantity {
    s.parse().unwrap()
}
fn p(s: &str) -> Price {
    s.parse().unwrap()
}

/// One line: run date, account number, what Fidelity's Action says
/// before the fund, fund, price, quantity, amount, settlement date.
#[allow(clippy::too_many_arguments)]
fn row(
    run: &str,
    acct: &str,
    what: &str,
    sym: &str,
    price: &str,
    qty: &str,
    amount: &str,
    settle: &str,
) -> String {
    let name = format!("{sym} TEST FUND");
    let account = if acct == IRA {
        "Rollover IRA"
    } else {
        "Health Savings Account"
    };
    let price = if price.is_empty() { "\"\"" } else { price };
    let settle = if settle.is_empty() { "\"\"" } else { settle };
    format!(
        "{run},{account},{acct},{what} {name} ({sym}) (Cash),{sym},{name},Cash,{price},\"{qty}\",\"\",\"\",\"\",\"{amount}\",{settle}\n"
    )
}

fn files(rows: &[String]) -> VanguardFiles {
    let mut text = String::from("\u{feff}\n\n");
    text.push_str(HEAD);
    for r in rows {
        text.push_str(r);
    }
    text.push_str(FOOT);
    VanguardFiles::new(vec![Staged::new("Accounts_History.csv", text.into_bytes())]).unwrap()
}

fn no_start() -> VanguardOptions {
    let mut o = VanguardOptions::default();
    o.start_dates.insert(IRA.into(), None);
    o.start_dates.insert(HSA.into(), None);
    o
}

fn preview(b: &Book, f: &VanguardFiles, o: &VanguardOptions) -> VgPreview {
    f.preview(b.conn(), b.clock().today(), o).unwrap()
}

fn register(b: &Book, a: AccountId) -> Vec<InvRegisterRow> {
    invest::register(b.conn(), a, b.clock().today())
        .unwrap()
        .rows
}

fn cash(b: &Book, a: AccountId) -> Money {
    let c = repo::cash_account(b.conn(), a).unwrap();
    repo::cash_balance(b.conn(), c, None).unwrap()
}

/// A rollover IRA and an HSA, each with 100,000.00 cash and the funds
/// AAAAX and BBBBX; the money market held as `mmf`.
fn setup(mmf: MmfMode) -> (Book, AccountId, AccountId) {
    let mut b = Book::new(date("2026-12-20")).unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut ids = Vec::new();
    for (name, ty, number) in [
        ("Rollover IRA", AccountType::TraditionalIra, IRA),
        ("HSA", AccountType::Hsa, HSA),
    ] {
        let mut fields = AccountFields::new(name, ty);
        fields.account_number = number.into();
        if let Some(i) = fields.investment.as_mut() {
            i.mmf_mode = mmf;
        }
        let a = b.account_with(&fields).unwrap();
        let mut c = InvInput::new(a, InvAction::CashIn, date("2025-01-02"));
        c.amount = Some(m("100000.00"));
        c.counterpart = Some(Target::Category(opening));
        b.invest(&c).unwrap();
        ids.push(a);
    }
    b.security("Fund A", "AAAAX", SecurityType::MutualFund)
        .unwrap();
    b.security("Fund B", "BBBBX", SecurityType::MutualFund)
        .unwrap();
    // Shares to sell.
    for (sym, shares, amount) in [("AAAAX", "500", "5000.00"), ("BBBBX", "1000", "10000.00")] {
        let s = kansha_core::persistence::securities::find_by_ticker(b.conn(), sym)
            .unwrap()
            .unwrap()
            .id;
        let mut i = InvInput::new(ids[0], InvAction::Buy, date("2025-01-03"));
        i.security = Some(s);
        i.quantity = Some(q(shares));
        i.amount = Some(m(amount));
        b.invest(&i).unwrap();
    }
    (b, ids[0], ids[1])
}

/// Newest first, as Fidelity writes it, both accounts mixed.
fn history() -> Vec<String> {
    vec![
        row(
            "12/18/2026",
            IRA,
            "REINVESTMENT",
            "AAAAX",
            "12.50",
            "8.000",
            "-100.00",
            "",
        ),
        row(
            "12/18/2026",
            IRA,
            "DIVIDEND RECEIVED",
            "AAAAX",
            "",
            "0",
            "100.00",
            "",
        ),
        row(
            "12/18/2026",
            HSA,
            "REINVESTMENT",
            "BBBBX",
            "20.00",
            "2.500",
            "-50.00",
            "",
        ),
        row(
            "12/18/2026",
            HSA,
            "DIVIDEND RECEIVED",
            "BBBBX",
            "",
            "0",
            "50.00",
            "",
        ),
        row(
            "11/30/2026",
            IRA,
            "REINVESTMENT",
            "SPAXX",
            "1",
            "3.21",
            "-3.21",
            "",
        ),
        row(
            "11/30/2026",
            IRA,
            "DIVIDEND RECEIVED",
            "SPAXX",
            "",
            "0",
            "3.21",
            "",
        ),
        row(
            "04/27/2026",
            IRA,
            "PURCHASE INTO CORE ACCOUNT",
            "SPAXX",
            "1",
            "3000",
            "-3000",
            "",
        )
        .replace("(SPAXX) (Cash)", "(SPAXX) MORNING TRADE (Cash)"),
        row(
            "04/24/2026",
            IRA,
            "YOU SOLD",
            "AAAAX",
            "10.00",
            "-100",
            "1000",
            "04/27/2026",
        ),
        row(
            "04/24/2026",
            IRA,
            "YOU SOLD",
            "BBBBX",
            "10.00",
            "-200",
            "2000",
            "04/27/2026",
        ),
        row(
            "03/31/2026",
            IRA,
            "PURCHASE INTO CORE ACCOUNT",
            "SPAXX",
            "1",
            "0.19",
            "-0.19",
            "",
        ),
        row(
            "03/31/2026",
            IRA,
            "DIVIDEND RECEIVED",
            "SPAXX",
            "",
            "0",
            "0.19",
            "",
        ),
    ]
}

#[test]
fn a_fidelity_history_with_two_accounts_imports_with_the_money_market_as_cash() {
    let (b, ira, hsa) = setup(MmfMode::Cash);
    let mut b = b;
    let f = files(&history());
    let o = no_start();
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    assert_eq!(pv.accounts.len(), 2);
    let actions: Vec<(&str, VgStatus)> = pv
        .rows
        .iter()
        .map(|r| (r.action.as_str(), r.status))
        .collect();
    // By account, then date: each pair as one row; sweeps and money
    // market reinvestments left out; its dividends to cash.
    assert_eq!(
        actions,
        vec![
            ("", VgStatus::LeftOut),
            ("Dividend", VgStatus::New),
            ("Sell", VgStatus::New),
            ("Sell", VgStatus::New),
            ("", VgStatus::LeftOut),
            ("", VgStatus::LeftOut),
            ("Dividend", VgStatus::New),
            ("Reinvest div", VgStatus::New),
            ("Reinvest div", VgStatus::New),
        ]
    );
    let keys: Vec<(&str, _)> = pv
        .rows
        .iter()
        .map(|r| (r.account.as_str(), r.date))
        .collect();
    let mut sorted = keys.clone();
    sorted.sort_by_key(|k| (k.0 != keys[0].0, k.1));
    assert_eq!(keys, sorted);
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    assert_eq!(r.transactions, 6);

    let rows = register(&b, ira);
    let sell = rows
        .iter()
        .find(|r| r.action == InvAction::Sell && r.quantity == Some(q("200")))
        .unwrap();
    assert_eq!(sell.date, date("2026-04-24"));
    assert_eq!(sell.settle_date, Some(date("2026-04-27")));
    assert_eq!(sell.price, Some(p("10")));
    // 100,000 − 15,000 bought + 3,000 sold + 3.40 money market dividends.
    assert_eq!(cash(&b, ira), m("88003.40"));
    let re = register(&b, hsa)
        .into_iter()
        .find(|r| r.action == InvAction::ReinvestDividend)
        .unwrap();
    assert_eq!((re.quantity, re.price), (Some(q("2.5")), Some(p("20"))));

    // Imported again: all in the register.
    let pv = preview(&b, &f, &o);
    assert_eq!(pv.transactions, 0);
}

#[test]
fn with_the_money_market_as_a_fund_core_purchases_are_reinvestments_or_buys() {
    let (mut b, ira, _) = setup(MmfMode::Security);
    let f = files(&history());
    let o = no_start();
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let spaxx: Vec<(&str, &str)> = pv
        .rows
        .iter()
        .filter(|r| r.security.as_deref() == Some("SPAXX"))
        .map(|r| (r.action.as_str(), r.vanguard.as_str()))
        .collect();
    assert_eq!(
        spaxx,
        vec![
            ("Reinvest div", "Dividend + Reinvestment"),
            ("Buy", "Sweep in"),
            ("Reinvest div", "Dividend + Reinvestment"),
        ]
    );
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    let rows = register(&b, ira);
    let buy = rows
        .iter()
        .find(|r| r.action == InvAction::Buy && r.date == date("2026-04-27"))
        .unwrap();
    assert_eq!(buy.quantity, Some(q("3000")));
    let small = rows
        .iter()
        .find(|r| r.action == InvAction::ReinvestDividend && r.date == date("2026-03-31"))
        .unwrap();
    assert_eq!(small.quantity, Some(q("0.19")));
}

#[test]
fn an_exchange_is_a_sell_and_a_buy() {
    let (mut b, ira, _) = setup(MmfMode::Cash);
    let f = files(&[
        row(
            "07/10/2026",
            IRA,
            "YOU BOUGHT PROSPECTUS UNDER SEPARATE COVER EXCHANGE",
            "AAAAX",
            "10.00",
            "150",
            "-1500.00",
            "07/10/2026",
        ),
        row(
            "07/10/2026",
            IRA,
            "YOU SOLD EXCHANGE",
            "BBBBX",
            "10.00",
            "-150",
            "1500.00",
            "07/10/2026",
        ),
    ]);
    let o = no_start();
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let kinds: Vec<(&str, &str)> = pv
        .rows
        .iter()
        .map(|r| (r.action.as_str(), r.vanguard.as_str()))
        .collect();
    assert_eq!(
        kinds,
        vec![("Buy", "Buy (exchange)"), ("Sell", "Sell (exchange)")]
    );
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    assert_eq!(r.transactions, 2);
    assert_eq!(cash(&b, ira), m("85000.00"));
}

#[test]
fn an_action_not_understood_is_listed_not_guessed() {
    let (b, _, _) = setup(MmfMode::Cash);
    let f = files(&[row(
        "12/01/2026",
        IRA,
        "LONG-TERM CAP GAIN",
        "AAAAX",
        "",
        "0",
        "25.00",
        "",
    )]);
    let pv = preview(&b, &f, &no_start());
    assert_eq!(pv.rows[0].status, VgStatus::Error);
    assert!(
        pv.rows[0].note.contains("LONG-TERM CAP GAIN"),
        "{}",
        pv.rows[0].note
    );
}

/// A cash line: no fund, Fidelity's "No Description".
fn cash_row(run: &str, acct: &str, what: &str, amount: &str) -> String {
    let account = if acct == IRA {
        "Rollover IRA"
    } else {
        "Health Savings Account"
    };
    format!(
        "{run},{account},{acct},{what} (Cash),\"\",No Description,Cash,\"\",0,\"\",\"\",\"\",\"{amount}\",\"\"\n"
    )
}

fn named(list: &[(&str, &[String])]) -> VanguardFiles {
    let staged = list
        .iter()
        .map(|(name, rows)| {
            let mut text = String::from("\u{feff}\n\n");
            text.push_str(HEAD);
            for r in *rows {
                text.push_str(r);
            }
            text.push_str(FOOT);
            Staged::new(name, text.into_bytes())
        })
        .collect();
    VanguardFiles::new(staged).unwrap()
}

#[test]
fn a_distribution_is_a_cash_out_and_its_tax_withheld_goes_to_tax_withheld() {
    let (mut b, ira, hsa) = setup(MmfMode::Cash);
    let checking = b.account("Checking", AccountType::Checking).unwrap();
    let f = files(&[
        row(
            "03/11/2026",
            IRA,
            "REDEMPTION FROM CORE ACCOUNT",
            "SPAXX",
            "1",
            "-5000.00",
            "5000.00",
            "",
        ),
        cash_row(
            "03/11/2026",
            IRA,
            "NORMAL DISTR PARTIAL ED11111111 /WEB",
            "-3900.00",
        ),
        cash_row(
            "03/11/2026",
            IRA,
            "FED TAX W/H RET FED WTH ED11111111 /WEB",
            "-800",
        ),
        cash_row(
            "03/11/2026",
            IRA,
            "STATE TAX W/H XX STAT WTH ED11111111 /WEB",
            "-300",
        ),
        cash_row(
            "02/10/2026",
            HSA,
            "RETURN EXCESS CONTR ED22222222",
            "-125.50",
        ),
    ]);
    let mut o = no_start();
    o.sources.insert(IRA.into(), Target::Account(checking));
    o.sources.insert(HSA.into(), Target::Account(checking));
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let actions: Vec<(&str, &str, VgStatus)> = pv
        .rows
        .iter()
        .map(|r| (r.action.as_str(), r.vanguard.as_str(), r.status))
        .collect();
    assert_eq!(
        actions,
        vec![
            ("", "Sweep out", VgStatus::LeftOut),
            ("Cash out", "Withdrawal", VgStatus::New),
            ("Tax withheld", "Tax withheld", VgStatus::New),
            ("Tax withheld", "Tax withheld", VgStatus::New),
            ("Cash out", "Withdrawal", VgStatus::New),
        ]
    );
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    assert_eq!(r.transactions, 4);
    // 100,000 − 15,000 bought − 5,000 taken out.
    assert_eq!(cash(&b, ira), m("80000.00"));
    assert_eq!(cash(&b, hsa), m("99874.50"));
    assert_eq!(b.balance(checking).unwrap(), m("4025.50"));
    let tax = register(&b, ira)
        .iter()
        .filter(|r| r.action == InvAction::TaxWithholding)
        .count();
    assert_eq!(tax, 2);

    // Imported again: all in the register.
    assert_eq!(preview(&b, &f, &o).transactions, 0);
}

#[test]
fn rolled_over_shares_are_added_at_their_value_on_the_as_of_day() {
    let (mut b, ira, hsa) = setup(MmfMode::Cash);
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let f = files(&[
        row(
            "10/05/2026",
            IRA,
            "ROLLOVER SHARES as of 2026-10-04",
            "AAAAX",
            "",
            "1500.000",
            "30000.00",
            "",
        ),
        cash_row(
            "09/16/2026",
            HSA,
            "TRANSFER OF ASSETS CHECK RECEIVED OLDBANK",
            "2500.00",
        ),
    ]);
    let mut o = no_start();
    o.sources.insert(HSA.into(), Target::Category(opening));
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let actions: Vec<(&str, &str)> = pv
        .rows
        .iter()
        .map(|r| (r.action.as_str(), r.vanguard.as_str()))
        .collect();
    assert_eq!(
        actions,
        vec![
            ("Shares added", "Shares received"),
            ("Cash in", "Funds received")
        ]
    );
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    let added = register(&b, ira)
        .into_iter()
        .find(|r| r.action == InvAction::SharesAdded)
        .unwrap();
    assert_eq!(added.date, date("2026-10-04"));
    assert_eq!(added.quantity, Some(q("1500.000")));
    // Its lot costs the value Fidelity gives.
    let lot = invest::open_lots(b.conn(), ira, added.security, date("2026-12-20"))
        .unwrap()
        .into_iter()
        .find(|l| l.lot.acquired == date("2026-10-04"))
        .unwrap();
    assert_eq!(lot.open_basis, m("30000.00"));
    assert_eq!(cash(&b, ira), m("85000.00"));
    assert_eq!(cash(&b, hsa), m("102500.00"));
    assert_eq!(preview(&b, &f, &o).transactions, 0);
}

#[test]
fn a_row_in_two_files_is_entered_once_and_repeats_in_one_file_stay() {
    let (mut b, ira, _) = setup(MmfMode::Cash);
    let checking = b.account("Checking", AccountType::Checking).unwrap();
    let distr = cash_row(
        "05/01/2026",
        IRA,
        "NORMAL DISTR PARTIAL ED33333333 /WEB",
        "-600",
    );
    let sell = |sym: &str| {
        row(
            "04/24/2026",
            IRA,
            "YOU SOLD",
            sym,
            "10.00",
            "-100",
            "1000",
            "04/27/2026",
        )
    };
    let year = [distr.clone(), distr.clone(), sell("AAAAX")];
    let quarter = [distr.clone(), distr, sell("AAAAX"), sell("BBBBX")];
    let f = named(&[("year.csv", &year), ("quarter.csv", &quarter)]);
    let mut o = no_start();
    o.sources.insert(IRA.into(), Target::Account(checking));
    let pv = preview(&b, &f, &o);
    assert!(pv.errors.is_empty(), "{:?}", pv.errors);
    let left: Vec<(&str, &str)> = pv
        .rows
        .iter()
        .filter(|r| r.status == VgStatus::LeftOut)
        .map(|r| (r.file.as_str(), r.note.as_str()))
        .collect();
    assert_eq!(left, vec![("quarter.csv", "also in year.csv"); 3]);
    assert_eq!(pv.transactions, 4);
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    // 100,000 − 15,000 bought + 2,000 sold − 1,200 taken out.
    assert_eq!(cash(&b, ira), m("85800.00"));
    assert_eq!(b.balance(checking).unwrap(), m("1200.00"));
}

/// FA-80: a dividend taken back is listed with its amount, not entered
/// as one more, and no core purchase becomes its reinvestment.
#[test]
fn a_dividend_taken_back_is_listed_not_entered() {
    let (mut b, a, _) = setup(MmfMode::Cash);
    let before = cash(&b, a);
    let div = |d: &str, amount: &str| {
        row(
            d,
            IRA,
            "DIVIDEND RECEIVED",
            "AAAAX",
            "",
            "0.000",
            amount,
            "",
        )
    };
    let f = files(&[
        div("2026-03-25", "50"),
        div("2026-03-28", "-50"),
        div("2026-03-28", "45"),
    ]);
    let mut o = no_start();
    let pv = preview(&b, &f, &o);
    assert_eq!(pv.errors.len(), 1, "{:?}", pv.errors);
    assert!(pv.errors[0].message.contains("-50.00"));
    o.skip_errors = true;
    let clock = *b.clock();
    let r = f.run(b.db_mut(), &clock, &o, false, None).unwrap();
    assert!(r.committed, "{:?}", r.errors);
    assert_eq!(
        cash(&b, a),
        Money::from_cents(before.cents() + m("95.00").cents())
    );
}
