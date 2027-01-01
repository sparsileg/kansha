//! Investments against a real database (Phase 6): securities and prices
//! repositories, investment transaction storage and audit, the rules the
//! scenarios can't reach, the integrity checks, and the schema's enums.

use kansha_core::accounts::{AccountType, CashMode, LotMethod};
use kansha_core::categories::CategoryKind;
use kansha_core::integrity::{self, Check};
use kansha_core::invest::{self, AdjustmentKind, DisposalKind, InvAction, InvInput, LotPick, Term};
use kansha_core::ledger::{self, Cleared, Target, TxnSource};
use kansha_core::persistence::audit::{self, AuditAction, AuditEntity};
use kansha_core::persistence::imports::{self, BatchStatus, ImportFormat};
use kansha_core::persistence::{accounts, securities};
use kansha_core::securities::{
    AssetClass, ClassShare, PricePoint, PriceSource, SecurityFields, SecurityId, SecurityType,
};
use kansha_core::testkit::Book;
use kansha_core::{Error, Money, Price, Quantity};
use rusqlite::params;

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}
fn q(s: &str) -> Quantity {
    s.parse().unwrap()
}
fn p(s: &str) -> Price {
    s.parse().unwrap()
}

fn book() -> Book {
    Book::new(date("2026-06-30")).unwrap()
}

/// A brokerage funded with 10,000.00 and a VTI security.
fn funded(book: &mut Book) -> (kansha_core::accounts::AccountId, SecurityId) {
    let brk = book.account("Brokerage", AccountType::Brokerage).unwrap();
    let vti = book
        .security("Total Stock Market", "VTI", SecurityType::Etf)
        .unwrap();
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(brk, InvAction::CashIn, date("2026-01-02"));
    cash.amount = Some(m("10000.00"));
    cash.counterpart = Some(Target::Category(opening));
    book.invest(&cash).unwrap();
    (brk, vti)
}

fn buy(
    brk: kansha_core::accounts::AccountId,
    s: SecurityId,
    d: &str,
    shares: &str,
    amount: &str,
) -> InvInput {
    let mut i = InvInput::new(brk, InvAction::Buy, date(d));
    i.security = Some(s);
    i.quantity = Some(q(shares));
    i.amount = Some(m(amount));
    i
}

#[test]
fn securities_are_normalized_unique_and_deleted_only_when_unused() {
    let mut b = book();
    let mut f = SecurityFields::new("  Apple Inc ", SecurityType::Stock);
    f.ticker = Some(" aapl ".into());
    f.cusip = Some("037833100".into());
    let id = b.security_with(&f).unwrap();
    let s = securities::get(b.conn(), id).unwrap();
    assert_eq!(s.fields.name, "Apple Inc");
    assert_eq!(s.fields.ticker.as_deref(), Some("AAPL"));
    assert_eq!(s.fields.asset_class, AssetClass::UsEquity);
    assert_eq!(s.label(), "AAPL");

    let mut dup = SecurityFields::new("Other", SecurityType::Stock);
    dup.ticker = Some("AAPL".into());
    let err = b.security_with(&dup).unwrap_err();
    assert!(err.to_string().contains("already has ticker AAPL"), "{err}");

    let mut bad = SecurityFields::new("Short CUSIP", SecurityType::Bond);
    bad.cusip = Some("12345".into());
    assert!(
        b.security_with(&bad)
            .unwrap_err()
            .to_string()
            .contains("9 characters")
    );
    // Every lot method is available as a security's default (LOT-110,
    // LOT-115).
    bad.cusip = None;
    for m in [LotMethod::Average, LotMethod::Hifo, LotMethod::MinTax] {
        bad.name = format!("Fund {m}");
        bad.default_lot_method = Some(m);
        b.security_with(&bad).unwrap();
    }

    // Unused: deleted with its prices. Used: InUse, hide it instead.
    b.price(id, date("2026-06-01"), p("200")).unwrap();
    b.write(|tx| securities::delete(tx, id)).unwrap();
    assert!(securities::find(b.conn(), id).unwrap().is_none());
    assert!(securities::prices(b.conn(), id).unwrap().is_empty());

    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-01-10", "1", "100.00"))
        .unwrap();
    let err = b.write(|tx| securities::delete(tx, vti)).unwrap_err();
    assert!(
        matches!(
            err,
            Error::InUse {
                entity: "security",
                ..
            }
        ),
        "{err}"
    );

    let history = audit::history(b.conn(), AuditEntity::Security, id.0).unwrap();
    let actions: Vec<_> = history.iter().map(|h| h.action).collect();
    assert_eq!(actions, vec![AuditAction::Create, AuditAction::Delete]);
}

#[test]
fn prices_replace_by_date_are_not_audited_and_found_on_or_before() {
    let mut b = book();
    let vti = b.security("Total", "VTI", SecurityType::Etf).unwrap();
    b.price(vti, date("2026-06-01"), p("300")).unwrap();
    b.price(vti, date("2026-06-20"), p("310")).unwrap();
    b.price(vti, date("2026-06-01"), p("305")).unwrap();
    let all = securities::prices(b.conn(), vti).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].price, p("305"));

    let at = |b: &Book, d: &str| {
        securities::latest_price(b.conn(), vti, date(d))
            .unwrap()
            .map(|x| x.price.to_string())
    };
    assert_eq!(at(&b, "2026-05-31"), None);
    assert_eq!(at(&b, "2026-06-19").as_deref(), Some("305"));
    assert_eq!(at(&b, "2026-12-31").as_deref(), Some("310"));

    b.write(|tx| securities::delete_price(tx, vti, date("2026-06-20")))
        .unwrap();
    assert_eq!(at(&b, "2026-12-31").as_deref(), Some("305"));
    assert!(
        b.write(|tx| securities::delete_price(tx, vti, date("2026-06-20")))
            .is_err()
    );

    // Prices are not audited (CONVENTIONS §5, spec 0.7).
    assert!(
        audit::history(b.conn(), AuditEntity::Price, vti.0)
            .unwrap()
            .is_empty()
    );
    let negative = PricePoint {
        security: vti,
        date: date("2026-06-02"),
        price: p("-1"),
        source: PriceSource::Manual,
    };
    assert!(b.write(|tx| securities::set_price(tx, &negative)).is_err());
}

#[test]
fn an_investment_transaction_is_stored_audited_and_edited_whole() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let mut input = buy(brk, vti, "2026-01-10", "10", "2005.00");
    input.price = Some(p("200"));
    input.commission = m("5.00");
    input.memo = "first".into();
    let t = b.invest(&input).unwrap();

    // Postings: cash out, holding in; one lot with the whole cost.
    let amounts: Vec<_> = t
        .txn
        .postings
        .iter()
        .map(|x| (x.target, x.security, x.amount))
        .collect();
    assert_eq!(
        amounts,
        vec![
            (Target::Account(brk), None, m("-2005.00")),
            (Target::Account(brk), Some(vti), m("2005.00")),
        ]
    );
    assert_eq!(t.cash, m("-2005.00"));
    assert_eq!(t.lots.len(), 1);
    assert_eq!(t.lots[0].basis, m("2005.00"));
    assert_eq!(t.to_input(), input);

    // The audit entry holds the whole transaction, lots included.
    let history = audit::history(b.conn(), AuditEntity::Txn, t.txn.id.0).unwrap();
    let created: serde_json::Value =
        serde_json::from_str(history[0].after_json.as_deref().unwrap()).unwrap();
    assert_eq!(created["action"], "buy");
    assert_eq!(created["lots"][0]["basis"], "2005.00");
    assert_eq!(created["postings"][1]["security"], vti.0);

    // A memo change touches nothing else; the lot keeps its ID.
    let mut memo = input.clone();
    memo.memo = "renamed".into();
    let after = b
        .write(|tx| invest::update(tx, t.txn.id, &memo, false))
        .unwrap();
    assert_eq!(after.lots[0].id, t.lots[0].id);
    assert_eq!(after.txn.memo, "renamed");

    // The general ledger refuses to touch it.
    let err = b
        .write(|tx| ledger::delete(tx, t.txn.id, false))
        .unwrap_err();
    assert!(err.to_string().contains("investment register"), "{err}");
    let err = b.write(|tx| ledger::void(tx, t.txn.id, true)).unwrap_err();
    assert!(err.to_string().contains("investment register"), "{err}");

    b.write(|tx| invest::delete(tx, t.txn.id, false)).unwrap();
    assert!(invest::find(b.conn(), t.txn.id).unwrap().is_none());
    let last = audit::history(b.conn(), AuditEntity::Txn, t.txn.id.0).unwrap();
    assert_eq!(last.last().unwrap().action, AuditAction::Delete);
    assert!(integrity::check(b.conn()).unwrap().is_clean());
}

/// A dividend paid by the account's cash (a settlement fund) has no
/// security: cash in, Dividends out, and the income report's
/// no-security row (INV-010).
#[test]
fn a_dividend_may_be_paid_by_the_cash() {
    let mut b = book();
    let (brk, _) = funded(&mut b);
    let mut input = InvInput::new(brk, InvAction::Dividend, date("2026-02-28"));
    input.amount = Some(m("4.17"));
    let t = b.invest(&input).unwrap();
    let div = b.find_category("Dividends").unwrap().unwrap();
    let postings: Vec<_> = t
        .txn
        .postings
        .iter()
        .map(|x| (x.target, x.security, x.amount))
        .collect();
    assert_eq!(
        postings,
        vec![
            (Target::Account(brk), None, m("4.17")),
            (Target::Category(div), None, m("-4.17")),
        ]
    );
    assert_eq!(t.to_input(), input);
    let stored = invest::find(b.conn(), t.txn.id).unwrap().unwrap();
    assert_eq!(stored.to_input().security, None);

    let income = invest::income(b.conn(), brk, None, None).unwrap();
    assert_eq!(income.rows.len(), 1);
    assert_eq!(income.rows[0].security, None);
    assert_eq!(income.rows[0].dividends, m("4.17"));
    assert_eq!(income.total.dividends, m("4.17"));
    assert!(integrity::check(b.conn()).unwrap().is_clean());

    // Distributions still name the fund that paid them.
    let mut cg = InvInput::new(brk, InvAction::CgDistLong, date("2026-02-28"));
    cg.amount = Some(m("1.00"));
    let err = b.invest(&cg).unwrap_err();
    assert!(err.to_string().contains("needs a security"), "{err}");
}

/// A reinvested dividend with no security is reinvested in the cash (a
/// settlement fund): like a cash dividend, cash in and Dividends out, no
/// shares and no lot. The capital gain reinvestments still name a fund
/// (INV-010).
#[test]
fn a_dividend_may_be_reinvested_in_the_cash() {
    let mut b = book();
    let (brk, _) = funded(&mut b);
    let mut input = InvInput::new(brk, InvAction::ReinvestDividend, date("2026-02-28"));
    input.amount = Some(m("4.17"));
    let t = b.invest(&input).unwrap();
    let div = b.find_category("Dividends").unwrap().unwrap();
    let postings: Vec<_> = t
        .txn
        .postings
        .iter()
        .map(|x| (x.target, x.security, x.amount))
        .collect();
    assert_eq!(
        postings,
        vec![
            (Target::Account(brk), None, m("4.17")),
            (Target::Category(div), None, m("-4.17")),
        ]
    );
    assert!(t.lots.is_empty());
    assert_eq!(t.cash, m("4.17"));
    assert_eq!(t.to_input(), input);
    let stored = invest::find(b.conn(), t.txn.id).unwrap().unwrap();
    assert_eq!(stored.action, InvAction::ReinvestDividend);
    assert_eq!(stored.to_input(), input);

    let income = invest::income(b.conn(), brk, None, None).unwrap();
    assert_eq!(income.rows.len(), 1);
    assert_eq!(income.rows[0].security, None);
    assert_eq!(income.rows[0].dividends, m("4.17"));
    assert!(integrity::check(b.conn()).unwrap().is_clean());

    // In the cash there are no shares to count.
    let mut shares = input.clone();
    shares.quantity = Some(q("1"));
    let err = b.invest(&shares).unwrap_err();
    assert!(err.to_string().contains("takes no shares"), "{err}");

    for action in [InvAction::ReinvestCgShort, InvAction::ReinvestCgLong] {
        let mut cg = InvInput::new(brk, action, date("2026-02-28"));
        cg.amount = Some(m("1.00"));
        let err = b.invest(&cg).unwrap_err();
        assert!(err.to_string().contains("needs a security"), "{err}");
    }
}

/// A reinvestment moves no cash, but the register's Amount shows what was
/// reinvested; the cash balance is unchanged (INV-030).
#[test]
fn the_register_shows_the_amount_reinvested() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let before = invest::register(b.conn(), brk, date("2026-06-30")).unwrap();
    let cash = before.rows.last().unwrap().cash_balance;
    for action in [
        InvAction::ReinvestDividend,
        InvAction::ReinvestCgShort,
        InvAction::ReinvestCgLong,
    ] {
        let mut r = InvInput::new(brk, action, date("2026-03-31"));
        r.security = Some(vti);
        r.quantity = Some(q("0.5"));
        r.price = Some(p("24.68"));
        b.invest(&r).unwrap();
    }
    let reg = invest::register(b.conn(), brk, date("2026-06-30")).unwrap();
    let reinvested: Vec<_> = reg
        .rows
        .iter()
        .filter(|r| r.date == date("2026-03-31"))
        .map(|r| (r.amount, r.cash_balance))
        .collect();
    assert_eq!(reinvested, vec![(m("12.34"), cash); 3]);
}

#[test]
fn a_cash_posting_can_be_cleared_and_keeps_it_through_an_edit() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let mut div = InvInput::new(brk, InvAction::Dividend, date("2026-03-15"));
    div.security = Some(vti);
    div.amount = Some(m("12.00"));
    let t = b.invest(&div).unwrap();
    b.write(|tx| ledger::set_cleared(tx, t.txn.id, brk, Cleared::Cleared, false))
        .unwrap();
    div.amount = Some(m("12.50"));
    let after = b
        .write(|tx| invest::update(tx, t.txn.id, &div, false))
        .unwrap();
    let cash = after.txn.posting_for(brk).unwrap();
    assert_eq!((cash.amount, cash.cleared), (m("12.50"), Cleared::Cleared));
    let reg = invest::register(b.conn(), brk, date("2026-06-30")).unwrap();
    assert_eq!(reg.rows[1].cleared, Some(Cleared::Cleared));

    // A holding posting has no cleared status to set.
    let bought = b
        .invest(&buy(brk, vti, "2026-04-01", "1", "100.00"))
        .unwrap();
    let holding = bought
        .txn
        .postings
        .iter()
        .find(|x| x.security.is_some())
        .unwrap();
    assert_eq!(holding.cleared, Cleared::Unmarked);
}

#[test]
fn cash_handling_is_fixed_once_the_account_has_investment_transactions() {
    let mut b = book();
    let chk = b.account("Checking", AccountType::Checking).unwrap();
    let brk = b.account("Brokerage", AccountType::Brokerage).unwrap();
    let mut f = accounts::get(b.conn(), brk).unwrap().fields;
    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Linked;
        inv.linked_cash_account = Some(chk);
    }
    b.write(|tx| accounts::update(tx, brk, &f)).unwrap();

    let vti = b.security("Total", "VTI", SecurityType::Etf).unwrap();
    b.invest(&buy(brk, vti, "2026-01-10", "1", "100.00"))
        .unwrap();
    assert_eq!(b.balance(chk).unwrap(), m("-100.00"));

    if let Some(inv) = f.investment.as_mut() {
        inv.cash_mode = CashMode::Internal;
        inv.linked_cash_account = None;
    }
    let err = b.write(|tx| accounts::update(tx, brk, &f)).unwrap_err();
    assert!(
        err.to_string().contains("cash handling cannot change"),
        "{err}"
    );
    // Other settings still can.
    let mut g = accounts::get(b.conn(), brk).unwrap().fields;
    g.notes = "kept".into();
    b.write(|tx| accounts::update(tx, brk, &g)).unwrap();
}

#[test]
fn lot_seeding_is_one_committed_import() {
    let mut b = book();
    b.account("Brokerage", AccountType::Brokerage).unwrap();
    b.security("Total", "VTI", SecurityType::Etf).unwrap();
    let text = "account,security,acquired,quantity,basis\nBrokerage,VTI,2020-01-02,5,500\n";

    let err = b
        .write(|tx| invest::commit_seed(tx, text, date("2026-01-01")))
        .unwrap_err();
    assert!(err.to_string().contains("runs as an import"), "{err}");

    let preview = invest::preview_seed(b.conn(), text, date("2026-01-01")).unwrap();
    assert_eq!((preview.good, preview.errors), (1, 0));
    assert_eq!(preview.totals[0].basis, m("500.00"));
    assert_eq!(b.seed_lots(text, date("2026-01-01")).unwrap(), 1);

    let id: i64 = b
        .conn()
        .query_row("SELECT max(id) FROM txn", [], |r| r.get(0))
        .unwrap();
    let t = invest::get(b.conn(), kansha_core::ledger::TxnId(id)).unwrap();
    let TxnSource::Import { batch } = t.txn.source else {
        panic!("not an import: {:?}", t.txn.source);
    };
    let batch = imports::get(b.conn(), batch).unwrap();
    assert_eq!(batch.status, BatchStatus::Committed);
    assert_eq!(batch.format, ImportFormat::Csv);
    assert_eq!(t.lots[0].acquired, date("2020-01-02"));
}

#[test]
fn specific_lots_survive_an_edit_of_the_sale() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let b1 = b
        .invest(&buy(brk, vti, "2026-01-10", "10", "1000.00"))
        .unwrap();
    let b2 = b
        .invest(&buy(brk, vti, "2026-02-10", "10", "2000.00"))
        .unwrap();
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-03-01"));
    sell.security = Some(vti);
    sell.quantity = Some(q("4"));
    sell.amount = Some(m("1000.00"));
    sell.lots = vec![LotPick {
        lot: b2.lots[0].id,
        quantity: q("4"),
    }];
    let s = b.invest(&sell).unwrap();
    // Chosen lots mean specific identification; the method is stored.
    assert_eq!(s.lot_method, Some(LotMethod::Specific));
    sell.lot_method = Some(LotMethod::Specific);
    assert_eq!(s.to_input(), sell);

    sell.quantity = Some(q("6"));
    sell.lots = vec![
        LotPick {
            lot: b1.lots[0].id,
            quantity: q("1"),
        },
        LotPick {
            lot: b2.lots[0].id,
            quantity: q("5"),
        },
    ];
    let s = b
        .write(|tx| invest::update(tx, s.txn.id, &sell, false))
        .unwrap();
    let basis: Vec<_> = s.disposals.iter().map(|d| (d.lot, d.basis)).collect();
    assert_eq!(
        basis,
        vec![(b1.lots[0].id, m("100.00")), (b2.lots[0].id, m("1000.00"))]
    );
    assert!(integrity::check(b.conn()).unwrap().is_clean());
}

/// LOT-100: an edit of a buy keeps its lot's id, so a later sale that
/// picked that lot by specific identification is put back with the same
/// pick and its basis from the new cost. A pick the edit makes too big is
/// still refused, and nothing changes.
#[test]
fn a_buy_edit_keeps_the_lot_a_later_specific_sale_picked() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let mut first = buy(brk, vti, "2026-02-01", "10", "1000.00");
    let b1 = b.invest(&first).unwrap();
    b.invest(&buy(brk, vti, "2026-03-01", "10", "1200.00"))
        .unwrap();
    let lot = b1.lots[0].id;
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-04-01"));
    sell.security = Some(vti);
    sell.quantity = Some(q("5"));
    sell.amount = Some(m("600.00"));
    sell.lots = vec![LotPick {
        lot,
        quantity: q("5"),
    }];
    let sale = b.invest(&sell).unwrap().txn.id;
    let picked = |b: &Book| -> Vec<_> {
        invest::get(b.conn(), sale)
            .unwrap()
            .disposals
            .iter()
            .map(|d| (d.lot, d.basis))
            .collect()
    };

    // The cost, then the date.
    first.amount = Some(m("1001.00"));
    let edited = b
        .write(|tx| invest::update(tx, b1.txn.id, &first, false))
        .unwrap();
    assert_eq!(edited.lots[0].id, lot);
    assert_eq!(picked(&b), vec![(lot, m("500.50"))]);
    first.date = date("2026-01-15");
    let edited = b
        .write(|tx| invest::update(tx, b1.txn.id, &first, false))
        .unwrap();
    assert_eq!(edited.lots[0].id, lot);
    assert_eq!(picked(&b), vec![(lot, m("500.50"))]);
    assert!(integrity::check(b.conn()).unwrap().is_clean());

    // Fewer shares than the sale took: refused, nothing changes.
    let mut fewer = first.clone();
    fewer.quantity = Some(q("4"));
    let refused = b.write(|tx| invest::update(tx, b1.txn.id, &fewer, false));
    let Err(Error::Invalid(msg)) = refused else {
        panic!("{refused:?}")
    };
    assert!(msg.contains("holds"), "{msg}");
    assert_eq!(invest::get(b.conn(), b1.txn.id).unwrap().to_input(), first);
    assert_eq!(picked(&b), vec![(lot, m("500.50"))]);

    // A reinvested dividend's lot too.
    let mut reinvest = InvInput::new(brk, InvAction::ReinvestDividend, date("2026-04-10"));
    reinvest.security = Some(vti);
    reinvest.quantity = Some(q("1"));
    reinvest.amount = Some(m("120.00"));
    let r = b.invest(&reinvest).unwrap();
    let r_lot = r.lots[0].id;
    let mut sell2 = InvInput::new(brk, InvAction::Sell, date("2026-05-01"));
    sell2.security = Some(vti);
    sell2.quantity = Some(q("1"));
    sell2.amount = Some(m("130.00"));
    sell2.lots = vec![LotPick {
        lot: r_lot,
        quantity: q("1"),
    }];
    let sale2 = b.invest(&sell2).unwrap().txn.id;
    reinvest.amount = Some(m("121.00"));
    b.write(|tx| invest::update(tx, r.txn.id, &reinvest, false))
        .unwrap();
    let d = &invest::get(b.conn(), sale2).unwrap().disposals[0];
    assert_eq!((d.lot, d.basis), (r_lot, m("121.00")));

    // A new transaction's lot still gets a new id.
    let b4 = b
        .invest(&buy(brk, vti, "2026-06-01", "1", "100.00"))
        .unwrap();
    assert!(b4.lots[0].id.0 > r_lot.0);
    assert!(integrity::check(b.conn()).unwrap().is_clean());
}

#[test]
fn integrity_check_finds_damaged_lots() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let t = b
        .invest(&buy(brk, vti, "2026-01-10", "10", "1000.00"))
        .unwrap();
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-03-01"));
    sell.security = Some(vti);
    sell.quantity = Some(q("4"));
    sell.amount = Some(m("500.00"));
    let s = b.invest(&sell).unwrap();
    assert!(integrity::check(b.conn()).unwrap().is_clean());

    let failed = |b: &Book| -> Vec<Check> {
        let mut c: Vec<Check> = integrity::check(b.conn())
            .unwrap()
            .issues
            .iter()
            .map(|i| i.check)
            .collect();
        c.dedup();
        c
    };
    let c = b.conn();
    // The lot claims more shares than were bought.
    c.execute(
        "UPDATE lot SET quantity = quantity + 1000000 WHERE id = ?1",
        [t.lots[0].id.0],
    )
    .unwrap();
    assert_eq!(
        failed(&b),
        vec![Check::ShareBalanceMismatch, Check::LotQuantityMismatch]
    );
    c.execute(
        "UPDATE lot SET quantity = quantity - 1000000 WHERE id = ?1",
        [t.lots[0].id.0],
    )
    .unwrap();

    // Basis taken by the sale no longer matches the ledger.
    c.execute(
        "UPDATE lot_disposal SET basis = basis + 1, gain = gain - 1 WHERE txn_id = ?1",
        [s.txn.id.0],
    )
    .unwrap();
    assert_eq!(failed(&b), vec![Check::LotBasisMismatch]);

    // More shares out of the lot than it holds.
    c.execute(
        "UPDATE lot_disposal SET quantity = 11000000, basis = basis - 1, gain = gain + 1
         WHERE txn_id = ?1",
        [s.txn.id.0],
    )
    .unwrap();
    let got = failed(&b);
    assert!(got.contains(&Check::LotOverdrawn), "{got:?}");
    assert!(got.contains(&Check::LotQuantityMismatch), "{got:?}");
}

#[test]
fn every_investment_enum_value_is_accepted_by_the_schema() {
    let mut b = book();
    let brk = b.account("Brokerage", AccountType::Brokerage).unwrap();
    let other = b.account("Other", AccountType::Brokerage).unwrap();
    // Security type × asset class through the repository.
    let mut last = None;
    for (i, t) in SecurityType::ALL.iter().enumerate() {
        for (j, a) in AssetClass::ALL.iter().enumerate() {
            let mut f = SecurityFields::new(format!("S{i}-{j}"), *t);
            f.asset_class = *a;
            last = Some(b.security_with(&f).unwrap());
        }
    }
    let sec = last.unwrap();
    for (i, s) in PriceSource::ALL.iter().enumerate() {
        let pp = PricePoint {
            security: sec,
            date: date(&format!("2026-01-0{}", i + 1)),
            price: p("1"),
            source: *s,
        };
        b.write(|tx| securities::set_price(tx, &pp)).unwrap();
    }
    let t = "2026-06-30T12:00:00Z";
    let c = b.conn();
    let txn = || -> i64 {
        c.execute(
            "INSERT INTO txn (txn_date, origin, created_at) VALUES ('2026-01-01', 'manual', ?1)",
            [t],
        )
        .unwrap();
        c.last_insert_rowid()
    };
    for a in InvAction::ALL {
        let id = txn();
        let security = a.needs_security().then_some(sec.0);
        // A reinvested dividend with no security is in the cash: no shares.
        let quantity = (a.takes_quantity() && security.is_some()).then_some(1_000_000_i64);
        let (new, old) = if *a == InvAction::Split {
            (Some(2_i64), Some(1_i64))
        } else {
            (None, None)
        };
        let to =
            matches!(a, InvAction::TransferShares | InvAction::RothConversion).then_some(other.0);
        let method = (a.disposes() && *a != InvAction::RothConversion).then_some(LotMethod::Fifo);
        // A Roth conversion (in cash here) carries its tax columns.
        let tax = (*a == InvAction::RothConversion).then_some(0_i64);
        c.execute(
            "INSERT INTO investment_txn (txn_id, account_id, security_id, action, quantity,
                 split_new, split_old, to_account_id, lot_method, nontaxable,
                 withheld_federal, withheld_state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10, ?10)",
            params![id, brk.0, security, a, quantity, new, old, to, method, tax],
        )
        .unwrap_or_else(|e| panic!("{a}: {e}"));
    }
    for m_ in LotMethod::ALL {
        let id = txn();
        c.execute(
            "INSERT INTO investment_txn (txn_id, account_id, security_id, action, quantity, lot_method)
             VALUES (?1, ?2, ?3, 'sell', 1000000, ?4)",
            params![id, brk.0, sec.0, m_],
        )
        .unwrap();
    }
    let origin = txn();
    c.execute(
        "INSERT INTO lot (account_id, security_id, acquired_date, quantity, cost_basis, origin_txn_id)
         VALUES (?1, ?2, '2026-01-01', 100000000, 100000, ?3)",
        params![brk.0, sec.0, origin],
    )
    .unwrap();
    let lot = c.last_insert_rowid();
    for k in DisposalKind::ALL {
        for term in Term::ALL {
            let sale = *k == DisposalKind::Sale;
            c.execute(
                "INSERT INTO lot_disposal (lot_id, txn_id, kind, quantity, basis, proceeds, gain, term)
                 VALUES (?1, ?2, ?3, 1, 1, ?4, ?5, ?6)",
                params![
                    lot,
                    origin,
                    k,
                    sale.then_some(3),
                    sale.then_some(2),
                    sale.then_some(*term)
                ],
            )
            .unwrap_or_else(|e| panic!("{k} {term}: {e}"));
        }
    }
    for k in AdjustmentKind::ALL {
        let (dq, db) = match k {
            AdjustmentKind::Split => (5, 0),
            AdjustmentKind::ReturnOfCapital => (0, -5),
            AdjustmentKind::Average => (0, 7),
        };
        c.execute(
            "INSERT INTO lot_adjustment (lot_id, txn_id, kind, quantity_delta, basis_delta)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![lot, origin, k, dq, db],
        )
        .unwrap();
    }
    for f in ImportFormat::ALL {
        b.write(|tx| imports::stage(tx, "x", *f)).unwrap();
    }
    for s in BatchStatus::ALL {
        let (committed, rolled) = match s {
            BatchStatus::Staged => (None, None),
            BatchStatus::Committed => (Some(t), None),
            BatchStatus::RolledBack => (Some(t), Some(t)),
        };
        b.conn()
            .execute(
                "INSERT INTO import_batch (source_file, format, status, created_at, committed_at,
                     rolled_back_at)
                 VALUES ('y', 'csv', ?1, ?2, ?3, ?4)",
                params![s, t, committed, rolled],
            )
            .unwrap();
    }
}

#[test]
fn trade_amount_is_computed_in_rust() {
    assert_eq!(
        invest::trade_amount(InvAction::Buy, q("10"), p("200.005"), m("4.95")).unwrap(),
        m("2005.00")
    );
    assert_eq!(
        invest::trade_amount(InvAction::Sell, q("3"), p("33.333333"), m("1.00")).unwrap(),
        m("99.00")
    );
    // Shares given away: their value, shares × price.
    assert_eq!(
        invest::trade_amount(InvAction::SharesRemoved, q("4"), p("250"), Money::ZERO).unwrap(),
        m("1000.00")
    );
    assert!(invest::trade_amount(InvAction::Dividend, q("1"), p("1"), Money::ZERO).is_err());
}

/// INV-030 (#66): Price per share worked out again from Amount and
/// Shares, less or plus the commission, six decimals, half-even.
#[test]
fn trade_price_is_amount_over_shares() {
    let price = |a, sh, amt, c| invest::trade_price(a, q(sh), m(amt), m(c)).unwrap();
    // A reinvestment (#66): a non-terminating quotient.
    // 1342.80 ÷ 87.251 = 15.3900814…
    assert_eq!(
        price(InvAction::ReinvestDividend, "87.251", "1342.80", "0.00"),
        Some(p("15.390081"))
    );
    assert_eq!(
        price(InvAction::ReinvestCgShort, "2", "21.00", "0.00"),
        Some(p("10.5"))
    );
    assert_eq!(
        price(InvAction::ReinvestCgLong, "3", "10.00", "0.00"),
        Some(p("3.333333"))
    );
    // Buy: the commission is not part of the price.
    assert_eq!(
        price(InvAction::Buy, "10", "2005.00", "4.95"),
        Some(p("200.005"))
    );
    // Sell: the commission came off the proceeds.
    assert_eq!(
        price(InvAction::Sell, "3", "99.00", "1.00"),
        Some(p("33.333333"))
    );
    // Half-even at the sixth decimal: 0.05 ÷ 4000 = 0.0000125 →
    // 0.000012; 54.00 ÷ 4000000 = 0.0000135 → 0.000014.
    assert_eq!(
        price(InvAction::Buy, "4000", "0.05", "0.00"),
        Some(p("0.000012"))
    );
    assert_eq!(
        price(InvAction::Buy, "4000000", "54.00", "0.00"),
        Some(p("0.000014"))
    );
    // Round trip: the worked-out price gives the amount back.
    let pr = price(InvAction::ReinvestDividend, "87.251", "1342.80", "0.00").unwrap();
    assert_eq!(
        invest::trade_amount(InvAction::ReinvestDividend, q("87.251"), pr, Money::ZERO).unwrap(),
        m("1342.80")
    );
    // No shares, or a commission above a buy's amount: no price.
    assert_eq!(price(InvAction::Buy, "0", "100.00", "0.00"), None);
    assert_eq!(price(InvAction::Buy, "1", "4.00", "4.95"), None);
    // Not a trade: Shares added, Shares removed (no amount), dividend.
    for a in [
        InvAction::SharesAdded,
        InvAction::SharesRemoved,
        InvAction::Dividend,
    ] {
        assert!(invest::trade_price(a, q("1"), m("1.00"), Money::ZERO).is_err());
    }
}

#[test]
fn portfolio_rolls_up_lots_and_day_change() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let other = b
        .security("Other Fund", "OTH", SecurityType::MutualFund)
        .unwrap();
    b.invest(&buy(brk, vti, "2026-02-01", "10", "2000.00"))
        .unwrap();
    b.invest(&buy(brk, vti, "2026-03-01", "5", "1100.00"))
        .unwrap();
    b.price(vti, date("2026-06-29"), p("200")).unwrap();
    b.price(vti, date("2026-06-30"), p("210")).unwrap();

    let pf = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), false).unwrap();
    let acct = &pf.accounts[0];
    assert_eq!(acct.cash, Some(m("6900.00")));
    let pos = &acct.positions[0];
    assert_eq!(pos.shares, q("15"));
    assert_eq!(pos.market_value, Some(m("3150.00")));
    assert_eq!(pos.gain, Some(m("50.00")));
    assert_eq!(pos.day_gain, Some(m("150.00")));
    assert_eq!(pos.day_percent.as_deref(), Some("5.00"));
    // Gain ÷ basis: 50 ÷ 3100.
    assert_eq!(pos.gain_percent.as_deref(), Some("1.61"));
    let lots: Vec<_> = pos
        .lots
        .iter()
        .map(|l| {
            (
                l.market_value,
                l.gain,
                l.day_gain,
                l.gain_percent.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        lots,
        vec![
            (
                Some(m("2100.00")),
                Some(m("100.00")),
                Some(m("100.00")),
                Some("5.00")
            ),
            (
                Some(m("1050.00")),
                Some(m("-50.00")),
                Some(m("50.00")),
                Some("-4.55")
            ),
        ]
    );
    // Account and grand totals: cash counts in market value, not in gain
    // or the day percent.
    assert_eq!(acct.totals.market_value, m("10050.00"));
    assert_eq!(acct.totals.basis, m("3100.00"));
    assert_eq!(acct.totals.gain, m("50.00"));
    assert_eq!(acct.totals.day_gain, Some(m("150.00")));
    assert_eq!(acct.totals.day_percent.as_deref(), Some("5.00"));
    assert_eq!(acct.totals.gain_percent.as_deref(), Some("1.61"));
    assert_eq!(pf.total, acct.totals);

    // No price dated exactly that day: valued at the latest, no day change.
    let later = invest::portfolio(b.conn(), &[brk], None, date("2026-07-05"), false).unwrap();
    assert_eq!(
        later.accounts[0].positions[0].market_value,
        Some(m("3150.00"))
    );
    assert_eq!(later.accounts[0].positions[0].day_gain, None);
    assert_eq!(later.total.day_gain, None);
    assert_eq!(later.total.day_percent, None);
    // A first price has nothing to compare with.
    let first = invest::portfolio(b.conn(), &[brk], None, date("2026-06-29"), false).unwrap();
    assert_eq!(first.accounts[0].positions[0].day_gain, None);

    // Limited to other securities: no positions, cash stays.
    let none =
        invest::portfolio(b.conn(), &[brk], Some(&[other]), date("2026-06-30"), false).unwrap();
    assert!(none.accounts[0].positions.is_empty());
    assert_eq!(none.total.market_value, m("6900.00"));
}

/// POS-040 "Show closed lots": each sale from a lot, even a partial one,
/// under its security; the lot's rest stays open. A security sold out
/// shows with no shares and its sales, and adds nothing to the totals.
#[test]
fn portfolio_shows_sales_when_asked() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let bnd = b.security("Bond Fund", "BND", SecurityType::Etf).unwrap();
    b.invest(&buy(brk, vti, "2026-02-02", "40", "4000.00"))
        .unwrap();
    b.invest(&buy(brk, bnd, "2026-02-03", "10", "1000.00"))
        .unwrap();
    let sell = |s: SecurityId, d: &str, shares: &str, amount: &str| {
        let mut i = InvInput::new(brk, InvAction::Sell, date(d));
        i.security = Some(s);
        i.quantity = Some(q(shares));
        i.amount = Some(m(amount));
        i
    };
    b.invest(&sell(vti, "2026-03-01", "15", "1800.00")).unwrap();
    b.invest(&sell(bnd, "2026-04-01", "10", "900.00")).unwrap();
    b.price(vti, date("2026-06-30"), p("110")).unwrap();
    b.price(bnd, date("2026-06-30"), p("95")).unwrap();

    let open = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), false).unwrap();
    assert_eq!(open.accounts[0].positions.len(), 1);
    assert!(open.accounts[0].positions[0].sales.is_empty());

    let pf = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), true).unwrap();
    let acct = &pf.accounts[0];
    let names: Vec<_> = acct.positions.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, vec!["Bond Fund", "Total Stock Market"]);
    let (sold_out, held) = (&acct.positions[0], &acct.positions[1]);
    assert_eq!(held.shares, q("25"));
    assert_eq!(held.lots.len(), 1);
    assert_eq!(held.lots[0].shares, q("25"));
    let sale = &held.sales[0];
    assert_eq!(
        (
            sale.acquired,
            sale.sold,
            sale.shares,
            sale.basis,
            sale.proceeds,
            sale.gain
        ),
        (
            date("2026-02-02"),
            date("2026-03-01"),
            q("15"),
            m("1500.00"),
            m("1800.00"),
            m("300.00")
        )
    );
    assert_eq!(sale.gain_percent.as_deref(), Some("20.00"));
    assert_eq!(sold_out.shares, Quantity::ZERO);
    assert!(sold_out.lots.is_empty());
    assert_eq!(sold_out.sales[0].gain, m("-100.00"));
    assert_eq!(sold_out.sales[0].gain_percent.as_deref(), Some("-10.00"));
    assert_eq!(sold_out.gain_percent, None);
    assert_eq!(sold_out.market_value, Some(Money::ZERO));
    assert_eq!(pf.total, open.total, "sales change no total");
    // Before the sale, nothing is closed.
    let early = invest::portfolio(b.conn(), &[brk], None, date("2026-02-28"), true).unwrap();
    assert!(
        early.accounts[0]
            .positions
            .iter()
            .all(|p| p.sales.is_empty())
    );
}

#[test]
fn portfolio_flags_positions_without_a_price() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-02-01", "10", "2000.00"))
        .unwrap();
    let pf = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), false).unwrap();
    let pos = &pf.accounts[0].positions[0];
    assert_eq!(pos.market_value, None);
    assert_eq!(pos.gain, None);
    assert_eq!(pos.gain_percent, None);
    assert_eq!(pos.lots[0].gain_percent, None);
    assert_eq!(pf.total.gain_percent, None, "no priced basis");
    assert!(pf.total.missing_prices);
    assert_eq!(pf.total.basis, m("2000.00"));
    assert_eq!(pf.total.market_value, m("8000.00"));
}

/// POS-040: Gain/Loss % of the totals counts only priced positions; a
/// zero basis has no percent.
#[test]
fn portfolio_gain_percent_leaves_out_unpriced_and_zero_basis() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let oth = b
        .security("Other Fund", "OTH", SecurityType::MutualFund)
        .unwrap();
    let free = b.security("Free Fund", "FRE", SecurityType::Etf).unwrap();
    b.invest(&buy(brk, vti, "2026-02-01", "10", "2000.00"))
        .unwrap();
    b.invest(&buy(brk, oth, "2026-02-01", "1", "100.00"))
        .unwrap();
    b.invest(&buy(brk, free, "2026-02-01", "1", "0.00"))
        .unwrap();
    b.price(vti, date("2026-06-30"), p("190")).unwrap();
    b.price(free, date("2026-06-30"), p("5")).unwrap();
    let pf = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), false).unwrap();
    let by = |n: &str| {
        pf.accounts[0]
            .positions
            .iter()
            .find(|p| p.name == n)
            .unwrap()
    };
    assert_eq!(by("Free Fund").gain, Some(m("5.00")));
    assert_eq!(by("Free Fund").gain_percent, None);
    // (−100 + 5) ÷ (2000 + 0): Other Fund has no price.
    assert_eq!(pf.total.gain, m("-95.00"));
    assert_eq!(pf.total.gain_percent.as_deref(), Some("-4.75"));
}

/// POS-040: a column sorts equities, lots, and sales, either way; blanks
/// go last both ways and ties keep the default order.
#[test]
fn portfolio_sorts_by_a_column() {
    use invest::{PortfolioColumn as C, PortfolioSort};
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let bnd = b.security("Bond Fund", "BND", SecurityType::Etf).unwrap();
    let oth = b
        .security("Other Fund", "OTH", SecurityType::MutualFund)
        .unwrap();
    b.invest(&buy(brk, vti, "2026-02-01", "10", "2000.00"))
        .unwrap();
    b.invest(&buy(brk, vti, "2026-03-01", "5", "1100.00"))
        .unwrap();
    b.invest(&buy(brk, vti, "2026-04-01", "2", "500.00"))
        .unwrap();
    b.invest(&buy(brk, bnd, "2026-02-01", "10", "1000.00"))
        .unwrap();
    b.invest(&buy(brk, oth, "2026-02-01", "1", "100.00"))
        .unwrap();
    let sell = |d: &str, amount: &str| {
        let mut i = InvInput::new(brk, InvAction::Sell, date(d));
        i.security = Some(vti);
        i.quantity = Some(q("1"));
        i.amount = Some(m(amount));
        i
    };
    // FIFO from the 02-01 lot (200.00 a share): +10%, then −10%.
    b.invest(&sell("2026-05-01", "220.00")).unwrap();
    b.invest(&sell("2026-05-02", "180.00")).unwrap();
    b.price(vti, date("2026-06-30"), p("210")).unwrap();
    b.price(bnd, date("2026-06-30"), p("95")).unwrap();

    let sorted = |by: C, desc: bool| {
        let mut pf = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), true).unwrap();
        invest::sort_portfolio(&mut pf, PortfolioSort { by, desc });
        pf
    };
    let names = |pf: &invest::Portfolio| -> Vec<String> {
        pf.accounts[0]
            .positions
            .iter()
            .map(|p| p.name.clone())
            .collect()
    };
    let vti_of = |pf: &invest::Portfolio| {
        pf.accounts[0]
            .positions
            .iter()
            .find(|p| p.security == vti)
            .unwrap()
            .clone()
    };
    let lots = |pf: &invest::Portfolio| -> Vec<String> {
        vti_of(pf)
            .lots
            .iter()
            .map(|l| l.acquired.to_string())
            .collect()
    };
    let sales = |pf: &invest::Portfolio| -> Vec<String> {
        vti_of(pf)
            .sales
            .iter()
            .map(|x| x.sold.to_string())
            .collect()
    };

    // Default order is Name ascending: equities by name, lots by date.
    let plain = invest::portfolio(b.conn(), &[brk], None, date("2026-06-30"), true).unwrap();
    assert_eq!(sorted(C::Name, false), plain);
    let pf = sorted(C::Name, true);
    assert_eq!(
        names(&pf),
        ["Total Stock Market", "Other Fund", "Bond Fund"]
    );
    assert_eq!(lots(&pf), ["2026-04-01", "2026-03-01", "2026-02-01"]);
    assert_eq!(sales(&pf), ["2026-05-02", "2026-05-01"]);

    // VTI −50 ÷ 3200 = −1.56%, BND −5.00%, OTH no price (last).
    // Lots 5.00%, −4.55%, −16.00%; sales +10%, −10%.
    let pf = sorted(C::GainPercent, true);
    assert_eq!(
        names(&pf),
        ["Total Stock Market", "Bond Fund", "Other Fund"]
    );
    assert_eq!(lots(&pf), ["2026-02-01", "2026-03-01", "2026-04-01"]);
    assert_eq!(sales(&pf), ["2026-05-01", "2026-05-02"]);
    let pf = sorted(C::GainPercent, false);
    assert_eq!(
        names(&pf),
        ["Bond Fund", "Total Stock Market", "Other Fund"]
    );
    assert_eq!(lots(&pf), ["2026-04-01", "2026-03-01", "2026-02-01"]);
    assert_eq!(sales(&pf), ["2026-05-02", "2026-05-01"]);

    let pf = sorted(C::Ticker, true);
    assert_eq!(
        names(&pf),
        ["Total Stock Market", "Other Fund", "Bond Fund"]
    );
    // Lots have no ticker: default order.
    assert_eq!(lots(&pf), ["2026-02-01", "2026-03-01", "2026-04-01"]);

    // Basis: OTH 100, BND 1000, VTI 3200; lots 500, 1100, 1600.
    let pf = sorted(C::CostBasis, false);
    assert_eq!(
        names(&pf),
        ["Other Fund", "Bond Fund", "Total Stock Market"]
    );
    assert_eq!(lots(&pf), ["2026-04-01", "2026-03-01", "2026-02-01"]);
    // Market value: OTH none, last both ways.
    let pf = sorted(C::MarketValue, true);
    assert_eq!(
        names(&pf),
        ["Total Stock Market", "Bond Fund", "Other Fund"]
    );
    let pf = sorted(C::MarketValue, false);
    assert_eq!(
        names(&pf),
        ["Bond Fund", "Total Stock Market", "Other Fund"]
    );
    // Sales: proceeds under Market Value.
    assert_eq!(sales(&pf), ["2026-05-02", "2026-05-01"]);

    // Every column sorts without moving the totals.
    for &by in C::ALL {
        for desc in [false, true] {
            let pf = sorted(by, desc);
            assert_eq!(pf.total, plain.total, "{by} {desc}");
            assert_eq!(pf.accounts[0].positions.len(), 3, "{by} {desc}");
        }
    }
}

/// PRC-040, SECU-070: download targets are the shown securities with a
/// ticker, only once the setting is on; quotes are stored with source
/// `download`, and failures are listed, not stored.
#[test]
fn price_download_targets_and_store() {
    use kansha_core::securities::download::{self, Fetched, Miss, Quote};
    let mut book = book();
    let vti = book
        .security("Total Stock Market", "VTI", SecurityType::Etf)
        .unwrap();
    let hidden = book
        .security("Old Fund", "OLDX", SecurityType::MutualFund)
        .unwrap();
    let mut f = SecurityFields::new("A CD", SecurityType::Cd);
    f.ticker = None;
    book.security_with(&f).unwrap();
    book.write(|tx| {
        let mut s = securities::get(tx.conn(), hidden)?.fields;
        s.hidden = true;
        securities::update(tx, hidden, &s).map(|_| ())
    })
    .unwrap();

    let off = download::targets(book.conn()).unwrap_err().to_string();
    assert!(off.contains("turn it on in Settings"), "{off}");
    book.write(|tx| {
        let mut s = kansha_core::settings::load(tx.conn())?;
        s.price_download = true;
        kansha_core::settings::save(tx, &s)
    })
    .unwrap();
    let t = download::targets(book.conn()).unwrap();
    assert_eq!(t.len(), 1);
    assert_eq!((t[0].security, t[0].ticker.as_str()), (vti, "VTI"));

    let fetched = vec![
        Fetched {
            target: t[0].clone(),
            result: Ok(Quote {
                price: p("310.25"),
                date: date("2026-06-29"),
            }),
        },
        Fetched {
            target: download::Target {
                security: hidden,
                ticker: "OLDX".into(),
            },
            result: Err(Miss::NoPrice("No data found".into())),
        },
    ];
    let sum = book
        .write(|tx| download::store(tx, &fetched, date("2026-06-30")))
        .unwrap();
    assert_eq!(sum.stored, 1);
    assert_eq!(sum.failed.len(), 1);
    assert_eq!(sum.failed[0].ticker, "OLDX");
    let stored = securities::find_price(book.conn(), vti, date("2026-06-29"))
        .unwrap()
        .unwrap();
    assert_eq!(stored.price, p("310.25"));
    assert_eq!(stored.source, PriceSource::Download);
    assert!(securities::prices(book.conn(), hidden).unwrap().is_empty());
}

/// PRC-040 (#137): a money market fund the provider has no price for is
/// not reported, and no price is made up; any other failure is.
#[test]
fn a_money_market_fund_without_a_price_is_not_a_failed_download() {
    use kansha_core::securities::download::{self, Fetched, Miss, Target};
    let mut book = book();
    let fund = book
        .security(
            "Government Money Market",
            "SPAXX",
            SecurityType::MoneyMarket,
        )
        .unwrap();
    let vti = book
        .security("Total Stock Market", "VTI", SecurityType::Etf)
        .unwrap();
    let miss = |security, ticker: &str, why: Miss| Fetched {
        target: Target {
            security,
            ticker: ticker.into(),
        },
        result: Err(why),
    };
    let none = || Miss::NoPrice("no price on or before 2026-10-15".into());
    let fetched = [miss(fund, "SPAXX", none()), miss(vti, "VTI", none())];
    let sum = book
        .write(|tx| download::store(tx, &fetched, date("2026-06-30")))
        .unwrap();
    assert_eq!(sum.stored, 0);
    let failed: Vec<_> = sum.failed.iter().map(|f| f.ticker.as_str()).collect();
    assert_eq!(failed, ["VTI"]);
    assert!(securities::prices(book.conn(), fund).unwrap().is_empty());

    let offline = [miss(fund, "SPAXX", Miss::Failed("no connection".into()))];
    let sum = book
        .write(|tx| download::store(tx, &offline, date("2026-06-30")))
        .unwrap();
    assert_eq!(sum.failed.len(), 1);
    assert_eq!(sum.failed[0].reason, "no connection");
}

#[test]
fn an_edit_ignores_lots_bought_later_the_same_day() {
    // Same-day entries happen in entry order: editing one must not reach
    // lots that a later entry that day created.
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-01-05", "10", "1000.00"))
        .unwrap();
    let mut split = InvInput::new(brk, InvAction::Split, date("2026-02-01"));
    split.security = Some(vti);
    split.split = Some(invest::SplitRatio { new: 2, old: 1 });
    let split_id = b.invest(&split).unwrap().txn.id;
    let later = b
        .invest(&buy(brk, vti, "2026-02-01", "3", "150.00"))
        .unwrap();
    let later_lot = later.lots[0].id;

    split.split = Some(invest::SplitRatio { new: 3, old: 1 });
    let t = b
        .write(|tx| invest::update(tx, split_id, &split, false))
        .unwrap();
    assert!(t.adjustments.iter().all(|a| a.lot != later_lot));
    let open = invest::open_lots(b.conn(), brk, Some(vti), date("2026-06-30")).unwrap();
    let shares = |id| {
        open.iter()
            .find(|l| l.lot.id == id)
            .map(|l| l.open_quantity)
    };
    assert_eq!(shares(later_lot), Some(q("3")));

    // A highest-cost sale keeps to the lots it could see.
    let mut sale = InvInput::new(brk, InvAction::Sell, date("2026-03-01"));
    sale.security = Some(vti);
    sale.quantity = Some(q("5"));
    sale.amount = Some(m("600.00"));
    sale.lot_method = Some(LotMethod::Hifo);
    let sale_id = b.invest(&sale).unwrap().txn.id;
    let pricier = b
        .invest(&buy(brk, vti, "2026-03-01", "5", "650.00"))
        .unwrap()
        .lots[0]
        .id;
    let mut edit = invest::get(b.conn(), sale_id).unwrap().to_input();
    edit.amount = Some(m("601.00"));
    let t = b
        .write(|tx| invest::update(tx, sale_id, &edit, false))
        .unwrap();
    assert!(t.disposals.iter().all(|d| d.lot != pricier), "{t:?}");
    assert_eq!(t.disposals[0].lot, later_lot);
    assert!(integrity::check(b.conn()).unwrap().is_clean());
}

#[test]
fn shares_given_away_leave_with_no_gain_and_the_value_goes_to_the_recipient() {
    // A gift of shares (a DAF contribution): the chosen lots leave at
    // basis, the recipient gets shares × price, and the difference is
    // Opening Balance, never a realized gain.
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let cheap = b
        .invest(&buy(brk, vti, "2026-01-10", "10", "1000.00"))
        .unwrap();
    b.invest(&buy(brk, vti, "2026-02-10", "10", "2000.00"))
        .unwrap();
    let charity = b
        .category("Charity:Noncash", CategoryKind::Expense)
        .unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();

    let mut gift = InvInput::new(brk, InvAction::SharesRemoved, date("2026-03-02"));
    gift.security = Some(vti);
    gift.quantity = Some(q("4"));
    gift.price = Some(p("250"));
    gift.lots = vec![LotPick {
        lot: cheap.lots[0].id,
        quantity: q("4"),
    }];
    gift.counterpart = Some(Target::Category(charity));
    gift.memo = "Example Giving Fund".into();
    let t = b.invest(&gift).unwrap();
    let postings: Vec<_> = t
        .txn
        .postings
        .iter()
        .map(|x| (x.target, x.security, x.amount))
        .collect();
    assert_eq!(
        postings,
        vec![
            (Target::Account(brk), Some(vti), m("-400.00")),
            (Target::Category(charity), None, m("1000.00")),
            (Target::Category(opening), None, m("-600.00")),
        ]
    );
    assert_eq!(t.cash, Money::ZERO);
    assert_eq!(t.disposals.len(), 1);
    assert_eq!(t.disposals[0].kind, DisposalKind::Removed);
    assert_eq!(t.disposals[0].gain, None);
    gift.lot_method = Some(LotMethod::Specific);
    assert_eq!(t.to_input(), gift);

    // An edit of the price moves the value; the basis stays.
    gift.price = Some(p("300"));
    let t = b
        .write(|tx| invest::update(tx, t.txn.id, &gift, false))
        .unwrap();
    let amounts: Vec<_> = t.txn.postings.iter().map(|x| x.amount).collect();
    assert_eq!(amounts, vec![m("-400.00"), m("1200.00"), m("-800.00")]);
    assert_eq!(t.to_input(), gift);

    // Worth exactly its basis: the Opening Balance line stays, at zero.
    gift.price = Some(p("100"));
    let t = b
        .write(|tx| invest::update(tx, t.txn.id, &gift, false))
        .unwrap();
    let amounts: Vec<_> = t.txn.postings.iter().map(|x| x.amount).collect();
    assert_eq!(amounts, vec![m("-400.00"), m("400.00"), Money::ZERO]);
    assert_eq!(t.to_input(), gift);

    // Plain shares removed: basis against Opening Balance, no recipient.
    let mut plain = InvInput::new(brk, InvAction::SharesRemoved, date("2026-03-03"));
    plain.security = Some(vti);
    plain.quantity = Some(q("1"));
    plain.price = Some(p("250"));
    let r = b.invest(&plain).unwrap();
    assert_eq!(r.txn.postings.len(), 2);
    assert_eq!(r.to_input().counterpart, None);

    // A recipient needs the price; an investment account can't be one.
    let mut no_price = gift.clone();
    no_price.date = date("2026-03-04");
    no_price.price = None;
    no_price.lots = Vec::new();
    no_price.lot_method = None;
    let err = b.invest(&no_price).unwrap_err();
    assert!(err.to_string().contains("price"), "{err}");
    let daf = b
        .account("Example Giving Fund", AccountType::DonorAdvisedFund)
        .unwrap();
    let mut to_daf = no_price.clone();
    to_daf.price = Some(p("250"));
    to_daf.counterpart = Some(Target::Account(daf));
    let err = b.invest(&to_daf).unwrap_err();
    assert!(err.to_string().contains("investment account"), "{err}");

    // Nothing realized: no Realized Gain posting anywhere.
    let rg = b.find_category("Realized Gain/Loss").unwrap().unwrap();
    let n: i64 = b
        .conn()
        .query_row(
            "SELECT count(*) FROM posting WHERE category_id = ?1",
            params![rg.0],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(n, 0);
    assert!(integrity::check(b.conn()).unwrap().is_clean());
}

#[test]
fn a_gift_with_no_memo_is_marked_as_a_noncash_donation() {
    // INV-060: the Action column says Shares Removed, so the memo says
    // what it was. A memo the user typed stays; a plain removal gets none.
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-01-10", "10", "1000.00"))
        .unwrap();
    let charity = b
        .category("Charity:Noncash", CategoryKind::Expense)
        .unwrap();
    let mut gift = InvInput::new(brk, InvAction::SharesRemoved, date("2026-03-02"));
    gift.security = Some(vti);
    gift.quantity = Some(q("1"));
    gift.price = Some(p("250"));
    gift.counterpart = Some(Target::Category(charity));
    let t = b.invest(&gift).unwrap();
    assert_eq!(t.txn.memo, "Gift / noncash donation");

    // An edit that changes the lots with the memo cleared gets it back.
    let mut edit = t.to_input();
    edit.memo = String::new();
    edit.price = Some(p("260"));
    let t = b
        .write(|tx| invest::update(tx, t.txn.id, &edit, false))
        .unwrap();
    assert_eq!(t.txn.memo, "Gift / noncash donation");

    gift.date = date("2026-03-03");
    gift.memo = "Example Giving Fund".into();
    let t = b.invest(&gift).unwrap();
    assert_eq!(t.txn.memo, "Example Giving Fund");

    let mut plain = InvInput::new(brk, InvAction::SharesRemoved, date("2026-03-04"));
    plain.security = Some(vti);
    plain.quantity = Some(q("1"));
    let t = b.invest(&plain).unwrap();
    assert_eq!(t.txn.memo, "");
}

#[test]
fn reconciled_balance_check_counts_cash_not_holdings() {
    use kansha_core::reconcile::{self, StartInput};
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let rec = b
        .write(|tx| {
            reconcile::start(
                tx,
                &StartInput {
                    account: brk,
                    statement_date: date("2026-01-31"),
                    statement_balance: m("10000.00"),
                    interest: None,
                    service_charge: None,
                },
            )
        })
        .unwrap();
    let cash_in = reconcile::session(b.conn(), rec.id).unwrap().deposits[0].txn_id;
    b.write(|tx| reconcile::set_checked(tx, rec.id, &[cash_in], true))
        .unwrap();
    b.write(|tx| reconcile::finish(tx, rec.id)).unwrap();
    b.invest(&buy(brk, vti, "2026-02-10", "10", "2005.00"))
        .unwrap();
    // A holding marked reconciled (an old import could): not cash, so the
    // statement still matches, as the reconcile code counts it.
    b.conn()
        .execute(
            "UPDATE posting SET cleared = 'reconciled' WHERE security_id IS NOT NULL",
            [],
        )
        .unwrap();
    let report = integrity::check(b.conn()).unwrap();
    assert!(report.is_clean(), "{:?}", report.issues);
}

/// SEC-060: a security's transactions in every account, and its graph of
/// market value (shares held × price on each price date) or price.
#[test]
fn security_details_list_its_transactions_and_graph_them() {
    use kansha_core::reports::{self, SecurityChartKind};
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let ira = b.account("IRA", AccountType::TraditionalIra).unwrap();
    b.invest(&buy(brk, vti, "2026-02-01", "10", "1000.00"))
        .unwrap();
    let mut add = InvInput::new(ira, InvAction::SharesAdded, date("2026-03-01"));
    add.security = Some(vti);
    add.quantity = Some(q("5"));
    add.amount = Some(m("500.00"));
    b.invest(&add).unwrap();
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-04-01"));
    sell.security = Some(vti);
    sell.quantity = Some(q("4"));
    sell.amount = Some(m("480.00"));
    b.invest(&sell).unwrap();
    for (d, px) in [
        ("2026-02-01", "100"),
        ("2026-03-15", "110"),
        ("2026-04-15", "120.125"),
    ] {
        b.price(vti, date(d), p(px)).unwrap();
    }

    let t = reports::security_transactions(b.conn(), vti, date("2026-06-30")).unwrap();
    let got: Vec<_> = t
        .iter()
        .map(|x| (x.date.to_string(), x.account == ira, x.action))
        .collect();
    assert_eq!(
        got,
        vec![
            ("2026-02-01".into(), false, InvAction::Buy),
            ("2026-03-01".into(), true, InvAction::SharesAdded),
            ("2026-04-01".into(), false, InvAction::Sell),
        ]
    );

    let (from, to) = (date("2026-01-01"), date("2026-06-30"));
    let mv = reports::security_chart(
        b.conn(),
        vti,
        SecurityChartKind::MarketValue,
        from,
        to,
        false,
    )
    .unwrap();
    assert_eq!(
        mv.dates.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["2026-02-01", "2026-03-15", "2026-04-15"]
    );
    // 10 × 100; 15 × 110; 11 × 120.125 = 1,321.375 → 1,321.38.
    assert_eq!(
        mv.series[0].values,
        vec![m("1000.00"), m("1650.00"), m("1321.38")]
    );
    let px = reports::security_chart(
        b.conn(),
        vti,
        SecurityChartKind::PriceHistory,
        from,
        to,
        false,
    )
    .unwrap();
    assert_eq!(
        px.series[0].values,
        vec![m("100.00"), m("110.00"), m("120.12")]
    );
    // Not fitted: the axis reaches zero. Fitted: it starts near the data.
    assert_eq!(px.ticks[0].label, "$0");
    let fit = reports::security_chart(
        b.conn(),
        vti,
        SecurityChartKind::PriceHistory,
        from,
        to,
        true,
    )
    .unwrap();
    assert_eq!(fit.series[0].values, px.series[0].values);
    assert_ne!(fit.ticks[0].label, "$0");
    assert!(fit.series[0].pos[0] > 0);
    // No price in the span: its two ends.
    let empty = reports::security_chart(
        b.conn(),
        vti,
        SecurityChartKind::PriceHistory,
        date("2025-01-01"),
        date("2025-12-31"),
        false,
    )
    .unwrap();
    assert_eq!(empty.dates.len(), 2);
}

/// An account holding money market funds as securities names the fund a
/// dividend was reinvested in: no reinvesting in the cash there. One
/// already entered so can still be edited (#112, INV-010).
#[test]
fn a_dividend_is_reinvested_in_the_cash_only_where_money_market_is_cash() {
    let mut b = book();
    let mut f = kansha_core::accounts::AccountFields::new("Vanguard", AccountType::Brokerage);
    if let Some(inv) = f.investment.as_mut() {
        inv.mmf_mode = kansha_core::accounts::MmfMode::Security;
    }
    let brk = b.account_with(&f).unwrap();
    let mut input = InvInput::new(brk, InvAction::ReinvestDividend, date("2026-02-28"));
    input.amount = Some(m("0.01"));
    let err = b.invest(&input).unwrap_err();
    assert!(err.to_string().contains("name the fund"), "{err}");

    // One entered before the rule (as when the account held them as
    // cash) can still be edited.
    let mut f = kansha_core::persistence::accounts::get(b.conn(), brk)
        .unwrap()
        .fields;
    if let Some(inv) = f.investment.as_mut() {
        inv.mmf_mode = kansha_core::accounts::MmfMode::Cash;
    }
    b.write(|tx| kansha_core::persistence::accounts::update(tx, brk, &f))
        .unwrap();
    let t = b.invest(&input).unwrap();
    if let Some(inv) = f.investment.as_mut() {
        inv.mmf_mode = kansha_core::accounts::MmfMode::Security;
    }
    b.write(|tx| kansha_core::persistence::accounts::update(tx, brk, &f))
        .unwrap();
    let mut memo = input.clone();
    memo.memo = "money market".into();
    b.write(|tx| invest::update(tx, t.txn.id, &memo, true))
        .unwrap();
}

/// A money market fund stays at $1.00, so an old price is never stale; an
/// old price of anything else is (PRC-050).
#[test]
fn a_money_market_price_is_never_stale() {
    let mut b = book();
    let (_, vti) = funded(&mut b);
    // This account holds money market funds as securities.
    let mut f = kansha_core::accounts::AccountFields::new("Vanguard", AccountType::Brokerage);
    if let Some(inv) = f.investment.as_mut() {
        inv.mmf_mode = kansha_core::accounts::MmfMode::Security;
    }
    let brk = b.account_with(&f).unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(brk, InvAction::CashIn, date("2026-01-02"));
    cash.amount = Some(m("10000.00"));
    cash.counterpart = Some(Target::Category(opening));
    b.invest(&cash).unwrap();
    let mm = b
        .security("Money Market", "VMFXX", SecurityType::MoneyMarket)
        .unwrap();
    b.invest(&buy(brk, vti, "2026-01-05", "10", "1000.00"))
        .unwrap();
    b.invest(&buy(brk, mm, "2026-01-05", "500", "500.00"))
        .unwrap();
    b.price(vti, date("2026-01-10"), p("100")).unwrap();
    b.price(mm, date("2026-01-10"), p("1")).unwrap();
    let h = invest::holdings(b.conn(), brk, date("2026-06-30"), None).unwrap();
    let stale = |s| h.positions.iter().find(|x| x.security == s).unwrap().stale;
    assert!(stale(vti));
    assert!(!stale(mm));
}

/// An account's value on many dates, read in one pass, equals one date
/// at a time (NFR-040): a money market fund with no price at $1.00, a
/// security never priced at cost, a priced one at its latest price,
/// through a sale and a return of capital.
#[test]
fn account_values_over_many_dates_match_one_date_at_a_time() {
    let mut b = book();
    let mut f = kansha_core::accounts::AccountFields::new("Vanguard", AccountType::Brokerage);
    if let Some(inv) = f.investment.as_mut() {
        inv.mmf_mode = kansha_core::accounts::MmfMode::Security;
    }
    let brk = b.account_with(&f).unwrap();
    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(brk, InvAction::CashIn, date("2026-01-02"));
    cash.amount = Some(m("10000.00"));
    cash.counterpart = Some(Target::Category(opening));
    b.invest(&cash).unwrap();
    let vti = b
        .security("Total Stock Market", "VTI", SecurityType::Etf)
        .unwrap();
    let mm = b
        .security("Money Market", "VMFXX", SecurityType::MoneyMarket)
        .unwrap();
    let abc = b.security("Unpriced", "ABC", SecurityType::Stock).unwrap();
    b.invest(&buy(brk, vti, "2026-01-05", "10", "1000.00"))
        .unwrap();
    b.invest(&buy(brk, mm, "2026-01-05", "500", "500.00"))
        .unwrap();
    b.invest(&buy(brk, abc, "2026-02-01", "5", "250.00"))
        .unwrap();
    b.price(vti, date("2026-01-10"), p("100")).unwrap();
    b.price(vti, date("2026-03-01"), p("120")).unwrap();
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-04-01"));
    sell.security = Some(vti);
    sell.quantity = Some(q("4"));
    sell.amount = Some(m("480.00"));
    b.invest(&sell).unwrap();
    let mut roc = InvInput::new(brk, InvAction::ReturnOfCapital, date("2026-05-01"));
    roc.security = Some(abc);
    roc.amount = Some(m("50.00"));
    b.invest(&roc).unwrap();

    let dates: Vec<_> = (0..=181)
        .map(|n| kansha_core::schedule::add_days(date("2026-01-01"), n).unwrap())
        .collect();
    let values = invest::account_values(b.conn(), brk, &dates).unwrap();
    for (d, v) in dates.iter().zip(&values) {
        assert_eq!(*v, invest::account_value(b.conn(), brk, *d).unwrap(), "{d}");
    }
    // Cash 8,780.00; VTI 6 × 120.00; the fund 500.00; ABC at cost less
    // the return of capital, 200.00.
    assert_eq!(values.last(), Some(&m("10200.00")));
    assert_eq!(values[0], Money::ZERO);
}

/// Cash below zero is allowed but flagged (INV-310).
///
/// covers: INV-310
#[test]
fn negative_cash_is_allowed_and_flagged() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-03-01", "60", "12000.00"))
        .unwrap();
    let reg = invest::register(b.conn(), brk, date("2026-06-30")).unwrap();
    assert_eq!(reg.cash, Some(m("-2000.00")));
    assert!(reg.negative_cash);

    let opening = b.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(brk, InvAction::CashIn, date("2026-04-01"));
    cash.amount = Some(m("3000.00"));
    cash.counterpart = Some(Target::Category(opening));
    b.invest(&cash).unwrap();
    let reg = invest::register(b.conn(), brk, date("2026-06-30")).unwrap();
    assert_eq!(reg.cash, Some(m("1000.00")));
    assert!(!reg.negative_cash);
}

/// The lot view (LOT-150): each open lot's date, open shares and basis,
/// basis per share, market value, unrealized gain, and holding period.
///
/// covers: LOT-150
#[test]
fn lot_view_values_each_open_lot() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-02-01", "10", "2000.00"))
        .unwrap();
    b.invest(&buy(brk, vti, "2026-06-01", "5", "1100.00"))
        .unwrap();
    // First in, first out: 4 shares leave the February lot.
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-06-15"));
    sell.security = Some(vti);
    sell.quantity = Some(q("4"));
    sell.amount = Some(m("900.00"));
    b.invest(&sell).unwrap();
    b.price(vti, date("2027-03-01"), p("200")).unwrap();

    let lots = invest::open_lots(b.conn(), brk, None, date("2027-03-01")).unwrap();
    let got: Vec<_> = lots
        .iter()
        .map(|l| {
            (
                l.lot.acquired,
                l.open_quantity,
                l.open_basis,
                l.per_share,
                l.market_value,
                l.unrealized,
                l.term,
            )
        })
        .collect();
    assert_eq!(
        got,
        vec![
            (
                date("2026-02-01"),
                q("6"),
                m("1200.00"),
                Some(p("200")),
                Some(m("1200.00")),
                Some(m("0.00")),
                Term::Long,
            ),
            (
                date("2026-06-01"),
                q("5"),
                m("1100.00"),
                Some(p("220")),
                Some(m("1000.00")),
                Some(m("-100.00")),
                Term::Short,
            ),
        ]
    );
    assert!(lots.iter().all(|l| l.security_label == "VTI"));
}

#[test]
fn a_class_mix_is_stored_in_order_audited_and_removed() {
    let mut b = book();
    let share = |c: AssetClass, p: &str| ClassShare {
        asset_class: c,
        percent: p.parse().unwrap(),
    };
    let mut f = SecurityFields::new("Balanced", SecurityType::MutualFund);
    f.class_mix = vec![
        share(AssetClass::BondIntermediate, "40"),
        share(AssetClass::IntlEquity, "15.5"),
        share(AssetClass::UsEquity, "44.5"),
    ];
    let id = b.security_with(&f).unwrap();
    let s = securities::get(b.conn(), id).unwrap();
    let classes: Vec<AssetClass> = s.fields.class_mix.iter().map(|c| c.asset_class).collect();
    assert_eq!(
        classes,
        [
            AssetClass::UsEquity,
            AssetClass::BondIntermediate,
            AssetClass::IntlEquity
        ],
        "largest share first"
    );
    assert_eq!(
        s.fields.asset_class,
        AssetClass::UsEquity,
        "class of the largest share"
    );
    let listed = securities::list(b.conn()).unwrap();
    assert_eq!(
        listed.iter().find(|x| x.id == id).unwrap().fields.class_mix,
        s.fields.class_mix
    );

    // A mix that does not total 100 is refused and changes nothing.
    let mut bad = s.fields.clone();
    bad.class_mix[0].percent = "40".parse().unwrap();
    let err = b.write(|tx| securities::update(tx, id, &bad)).unwrap_err();
    assert!(err.to_string().contains("total 95.5%"), "{err}");
    assert_eq!(securities::get(b.conn(), id).unwrap(), s);

    // Clearing the mix leaves the class it had; the audit shows the change.
    let mut plain = s.fields.clone();
    plain.class_mix.clear();
    b.write(|tx| securities::update(tx, id, &plain)).unwrap();
    let after = securities::get(b.conn(), id).unwrap();
    assert!(after.fields.class_mix.is_empty());
    assert_eq!(after.fields.asset_class, AssetClass::UsEquity);
    let history = audit::history(b.conn(), AuditEntity::Security, id.0).unwrap();
    assert_eq!(history.len(), 2, "create and update");

    // Deleting an unused security removes its mix.
    b.write(|tx| securities::update(tx, id, &s.fields)).unwrap();
    b.write(|tx| securities::delete(tx, id)).unwrap();
    let rows: i64 = b
        .conn()
        .query_row("SELECT count(*) FROM security_class_mix", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 0);
}

/// INV-080 (#65): Export CSV… writes every transaction from From
/// through To, both included, in date order, shares and prices as
/// stored, Cash the register's running balance.
///
/// covers: INV-080
#[test]
fn register_csv_exports_the_range_as_stored() {
    use kansha_core::reports::{DatePreset, DateRange};
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    // Before the range: counts in the first row's Cash.
    b.invest(&buy(brk, vti, "2026-01-30", "10", "1000.00"))
        .unwrap();
    // From: a reinvestment at full precision.
    let mut r = InvInput::new(brk, InvAction::ReinvestDividend, date("2026-02-01"));
    r.security = Some(vti);
    r.quantity = Some(q("87.251"));
    r.price = Some(p("15.39643"));
    r.amount = Some(m("1342.80"));
    r.memo = "=HYPERLINK(\"x\"), \"quoted\"".into();
    b.invest(&r).unwrap();
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-03-15"));
    sell.security = Some(vti);
    sell.quantity = Some(q("2.5"));
    sell.price = Some(p("120"));
    sell.commission = m("4.95");
    b.invest(&sell).unwrap();
    // To, then after it.
    b.invest(&buy(brk, vti, "2026-03-31", "1", "130.00"))
        .unwrap();
    b.invest(&buy(brk, vti, "2026-04-01", "1", "140.00"))
        .unwrap();

    let range = DateRange {
        preset: DatePreset::Custom,
        from: Some(date("2026-02-01")),
        to: Some(date("2026-03-31")),
    };
    let out = invest::register_csv(b.conn(), brk, &range, date("2026-06-30")).unwrap();
    assert_eq!(out.title, "Brokerage transactions");
    let lines: Vec<&str> = out.text.split("\r\n").collect();
    assert_eq!(
        lines,
        vec![
            "\"Brokerage transactions\"",
            "\"2026-02-01 through 2026-03-31\"",
            "\"Date\",\"Action\",\"Security\",\"Ticker\",\"Shares\",\"Price\",\"Comm.\",\"Amount\",\"Cash\",\"Clr\",\"Memo\"",
            // Text quoted, so a spreadsheet splitting on spaces keeps
            // "Total Stock Market" in one cell; numbers and dates bare.
            // Cash 9,000.00: the cash in and the buy before From.
            "2026-02-01,\"Reinvest div\",\"Total Stock Market\",\"VTI\",87.251,15.39643,,1342.80,9000.00,,\"'=HYPERLINK(\"\"x\"\"), \"\"quoted\"\"\"",
            "2026-03-15,\"Sell\",\"Total Stock Market\",\"VTI\",-2.5,120,4.95,295.05,9295.05,,",
            "2026-03-31,\"Buy\",\"Total Stock Market\",\"VTI\",1,,,-130.00,9165.05,,",
            "",
        ]
    );

    // Year to date on 2026-06-30: from 2026-01-01, all rows.
    let ytd = DateRange {
        preset: DatePreset::YearToDate,
        from: None,
        to: None,
    };
    let all = invest::register_csv(b.conn(), brk, &ytd, date("2026-06-30")).unwrap();
    assert!(
        all.text
            .starts_with("\"Brokerage transactions\"\r\n\"2026-01-01 through 2026-06-30\"\r\n")
    );
    // Six rows after the three heading lines, and a final line end.
    assert_eq!(all.text.split("\r\n").count(), 3 + 6 + 1);

    // Not an investment account: refused.
    let chk = b.account("Checking", AccountType::Checking).unwrap();
    assert!(invest::register_csv(b.conn(), chk, &ytd, date("2026-06-30")).is_err());
}

/// INV-080: shares leaving the account are negative and those arriving
/// from another are not, so a column of shares adds up.
#[test]
fn register_csv_has_shares_going_out_negative() {
    use kansha_core::reports::{DatePreset, DateRange};
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let other = b.account("Other", AccountType::Brokerage).unwrap();
    b.invest(&buy(brk, vti, "2026-02-01", "10", "1000.00"))
        .unwrap();
    let mut removed = InvInput::new(brk, InvAction::SharesRemoved, date("2026-02-15"));
    removed.security = Some(vti);
    removed.quantity = Some(q("1"));
    removed.price = Some(p("110"));
    b.invest(&removed).unwrap();
    let mut moved = InvInput::new(brk, InvAction::TransferShares, date("2026-03-01"));
    moved.security = Some(vti);
    moved.quantity = Some(q("4"));
    moved.to_account = Some(other);
    b.invest(&moved).unwrap();

    let ytd = DateRange {
        preset: DatePreset::YearToDate,
        from: None,
        to: None,
    };
    let text = |a| {
        invest::register_csv(b.conn(), a, &ytd, date("2026-06-30"))
            .unwrap()
            .text
    };
    let from = text(brk);
    assert!(from.contains("\"Buy\",\"Total Stock Market\",\"VTI\",10,"));
    assert!(from.contains("\"Shares removed\",\"Total Stock Market\",\"VTI\",-1,"));
    assert!(from.contains("\"Transfer out\",\"Total Stock Market\",\"VTI\",-4,"));
    assert!(text(other).contains("\"Transfer in\",\"Total Stock Market\",\"VTI\",4,"));
}

/// INV-085 (#56): the holdings file lists each account's open shares
/// today with their latest price, future-dated buys, sold-out holdings,
/// and securities never held left out; the account's cash as shares at 1.
///
/// covers: INV-085
#[test]
fn holdings_file_for_a_linked_spreadsheet() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let bnd = b.security("Bond Fund", "BND", SecurityType::Etf).unwrap();
    let idx = b.security("An Index", "IDX", SecurityType::Etf).unwrap();
    let ira = b
        .account("Ira, \"Long\"", AccountType::TraditionalIra)
        .unwrap();
    let mut fields = accounts::get(b.conn(), ira).unwrap().fields;
    fields.account_number = "x123".into();
    b.write(|tx| accounts::update(tx, ira, &fields)).unwrap();
    b.invest(&buy(brk, vti, "2026-02-01", "10.5", "2000.00"))
        .unwrap();
    b.invest(&buy(brk, bnd, "2026-02-02", "4", "400.00"))
        .unwrap();
    let mut sell = InvInput::new(brk, InvAction::Sell, date("2026-03-01"));
    sell.security = Some(bnd);
    sell.quantity = Some(q("4"));
    sell.amount = Some(m("410.00"));
    b.invest(&sell).unwrap();
    // Dated after today: not held yet.
    b.invest(&buy(brk, vti, "2026-07-15", "1", "200.00"))
        .unwrap();
    let mut add = InvInput::new(ira, InvAction::SharesAdded, date("2026-03-01"));
    add.security = Some(vti);
    add.quantity = Some(q("2"));
    add.amount = Some(m("300.00"));
    b.invest(&add).unwrap();
    b.price(vti, date("2026-06-29"), p("210.25")).unwrap();
    // A price after today is not the latest yet.
    b.price(vti, date("2026-07-01"), p("220")).unwrap();
    // Priced, never held: not listed.
    b.price(idx, date("2026-06-26"), p("5000")).unwrap();

    let holdings = invest::holdings_csv(b.conn(), date("2026-06-30")).unwrap();
    assert_eq!(
        holdings,
        "\"Account\",\"Account number\",\"Ticker\",\"Security\",\"Asset class\",\
         \"Shares\",\"Price\",\"Price date\"\r\n\
         \"Brokerage\",,\"VTI\",\"Total Stock Market\",\"US equity\",10.5,210.25,2026-06-29\r\n\
         \"Brokerage\",,,\"Cash\",\"Cash\",8010.00,1,\r\n\
         \"Ira, \"\"Long\"\"\",\"x123\",\"VTI\",\"Total Stock Market\",\"US equity\",2,210.25,2026-06-29\r\n"
    );
}

/// INV-085: the file is rewritten only when its text changed (shares or
/// a price); a missing folder is refused.
#[test]
fn holdings_file_is_rewritten_only_when_it_changes() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(invest::HOLDINGS_FILE);
    let today = date("2026-06-30");
    let write = |b: &Book| invest::write_holdings(b.conn(), dir.path(), today).unwrap();
    assert_eq!(write(&b), Some(path.clone()));
    assert_eq!(write(&b), None, "nothing changed");
    b.invest(&buy(brk, vti, "2026-02-01", "1", "100.00"))
        .unwrap();
    assert_eq!(write(&b), Some(path.clone()), "shares changed");
    b.price(vti, today, p("101")).unwrap();
    assert_eq!(write(&b), Some(path.clone()), "price changed");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains(",1,101,2026-06-30\r\n"));
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "one file"
    );

    let gone = dir.path().join("missing");
    assert!(invest::write_holdings(b.conn(), &gone, today).is_err());
}

fn of(
    brk: kansha_core::accounts::AccountId,
    action: InvAction,
    s: SecurityId,
    d: &str,
    amount: &str,
) -> InvInput {
    let mut i = InvInput::new(brk, action, date(d));
    i.security = Some(s);
    i.amount = Some(m(amount));
    i
}

/// 100 shares added at `basis` and a return of capital of 50.00 later.
fn shares_and_return(
    b: &mut Book,
    basis: &str,
) -> (
    kansha_core::accounts::AccountId,
    SecurityId,
    invest::InvTxn,
    invest::InvTxn,
) {
    let (brk, vti) = funded(b);
    let mut add = of(brk, InvAction::SharesAdded, vti, "2026-01-10", basis);
    add.quantity = Some(q("100"));
    let added = b.invest(&add).unwrap();
    let roc = b
        .invest(&of(
            brk,
            InvAction::ReturnOfCapital,
            vti,
            "2026-03-10",
            "50.00",
        ))
        .unwrap();
    (brk, vti, added, roc)
}

fn basis_and_gains(b: &Book, brk: kansha_core::accounts::AccountId) -> (Money, Money) {
    let basis = invest::open_lots(b.conn(), brk, None, date("2026-06-30"))
        .unwrap()
        .iter()
        .map(|l| l.open_basis)
        .sum();
    let gains = kansha_core::persistence::invest::category_amounts(b.conn(), Some(brk), None, None)
        .unwrap()
        .iter()
        .filter(|c| c.system_key.as_deref() == Some("realized_gain"))
        .map(|c| c.amount)
        .sum::<Money>();
    (basis, Money::from_cents(-gains.cents()))
}

/// LOT-130 (#148): a return of capital wholly above basis touches no
/// lot, but is an event of the holding all the same.
#[test]
fn a_return_of_capital_above_basis_follows_a_later_correction() {
    // The cost typed later.
    let mut b = book();
    let (brk, _, added, _) = shares_and_return(&mut b, "0.00");
    assert_eq!(basis_and_gains(&b, brk), (m("0.00"), m("50.00")));
    let mut fixed = added.to_input();
    fixed.amount = Some(m("1000.00"));
    b.write(|tx| invest::update(tx, added.txn.id, &fixed, false))
        .unwrap();
    assert_eq!(basis_and_gains(&b, brk), (m("950.00"), m("0.00")));
    assert!(integrity::check(b.conn()).unwrap().is_clean());

    // An earlier return of capital made smaller.
    let mut b = book();
    let (brk, vti, _, _) = shares_and_return(&mut b, "1000.00");
    let last = b
        .invest(&of(
            brk,
            InvAction::ReturnOfCapital,
            vti,
            "2026-04-10",
            "950.00",
        ))
        .unwrap();
    b.invest(&of(
        brk,
        InvAction::ReturnOfCapital,
        vti,
        "2026-05-10",
        "50.00",
    ))
    .unwrap();
    assert_eq!(basis_and_gains(&b, brk), (m("0.00"), m("50.00")));
    let mut less = last.to_input();
    less.amount = Some(m("100.00"));
    b.write(|tx| invest::update(tx, last.txn.id, &less, false))
        .unwrap();
    assert_eq!(basis_and_gains(&b, brk), (m("800.00"), m("0.00")));
}

#[test]
fn shares_a_return_of_capital_above_basis_was_paid_on_stay() {
    let mut b = book();
    let (brk, vti, added, _) = shares_and_return(&mut b, "0.00");
    let err = b
        .write(|tx| invest::delete(tx, added.txn.id, false))
        .unwrap_err();
    assert!(err.to_string().contains("cannot be put back"), "{err}");
    let err = b
        .invest(&buy(brk, vti, "2026-02-10", "1", "100.00"))
        .unwrap_err();
    assert!(err.to_string().contains("return of capital"), "{err}");
    assert_eq!(basis_and_gains(&b, brk), (m("0.00"), m("50.00")));
}

/// INT-030 (#148): books in which an earlier version left such a gain.
#[test]
fn integrity_check_finds_a_return_of_capital_gain_with_basis_left() {
    let mut b = book();
    let (_, vti, _, roc) = shares_and_return(&mut b, "0.00");
    // Bought later: not open then, so it says nothing about the gain.
    b.invest(&buy(roc.account, vti, "2026-04-10", "1", "100.00"))
        .unwrap();
    assert!(integrity::check(b.conn()).unwrap().is_clean());
    b.write(|tx| {
        tx.conn().execute(
            "UPDATE lot SET cost_basis = 100000 WHERE acquired_date = '2026-01-10'",
            [],
        )?;
        Ok(())
    })
    .unwrap();
    let got = integrity::check(b.conn()).unwrap().issues;
    assert!(
        got.iter()
            .any(|i| i.check == Check::ReturnOfCapitalGain && i.id == Some(roc.txn.id.0)),
        "{got:?}"
    );
}

/// LOT-100 (#148): same-day lots go in entry order, also when an entry
/// became a purchase only after a later one was entered.
#[test]
fn fifo_keeps_entry_order_when_an_action_is_changed() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-01-10", "10", "100.00"))
        .unwrap();
    let mut s = of(brk, InvAction::Sell, vti, "2026-02-10", "50.00");
    s.quantity = Some(q("5"));
    let second = b.invest(&s).unwrap();
    b.invest(&buy(brk, vti, "2026-02-10", "10", "300.00"))
        .unwrap();
    // Not a sale after all: 10 shares bought for 200.00.
    b.write(|tx| {
        invest::update(
            tx,
            second.txn.id,
            &buy(brk, vti, "2026-02-10", "10", "200.00"),
            false,
        )
    })
    .unwrap();
    let mut last = of(brk, InvAction::Sell, vti, "2026-03-10", "1000.00");
    last.quantity = Some(q("20"));
    let sold = b.invest(&last).unwrap();
    let basis: Money = sold.disposals.iter().map(|d| d.basis).sum();
    assert_eq!(basis, m("300.00"));
}

fn split(
    brk: kansha_core::accounts::AccountId,
    s: SecurityId,
    d: &str,
    new: i64,
    old: i64,
) -> InvInput {
    let mut i = InvInput::new(brk, InvAction::Split, date(d));
    i.security = Some(s);
    i.split = Some(invest::SplitRatio { new, old });
    i
}

/// PRC-050 (audit FA-13): a price from before a split values the shares
/// after it at the price divided by the split, everywhere.
#[test]
fn a_price_from_before_a_split_is_adjusted_after_it() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-05-01", "10", "900.00"))
        .unwrap();
    b.price(vti, date("2026-05-29"), p("100")).unwrap();
    b.invest(&split(brk, vti, "2026-06-01", 2, 1)).unwrap();

    let days = ["2026-05-31", "2026-06-01", "2026-06-02", "2026-06-10"].map(date);
    let check = |b: &Book, want: [(&str, &str); 4]| {
        let bulk = invest::account_values(b.conn(), brk, &days).unwrap();
        for ((d, (price, value)), total) in days.iter().zip(want).zip(bulk) {
            let pos = &invest::holdings(b.conn(), brk, *d, None).unwrap().positions[0];
            assert_eq!(pos.price, Some(p(price)), "price on {d}");
            assert_eq!(pos.market_value, Some(m(value)), "value on {d}");
            let lots = invest::open_lots(b.conn(), brk, Some(vti), *d).unwrap();
            assert_eq!(lots[0].market_value, Some(m(value)), "lot on {d}");
            // Cash is 9,100.00.
            assert_eq!(total, m(value).checked_add(m("9100.00")).unwrap(), "{d}");
            assert_eq!(invest::account_value(b.conn(), brk, *d).unwrap(), total);
        }
    };
    check(
        &b,
        [
            ("100", "1000.00"),
            ("50", "1000.00"),
            ("50", "1000.00"),
            ("50", "1000.00"),
        ],
    );
    // A price from the split's day on is a new price: taken as it is.
    b.price(vti, date("2026-06-02"), p("51")).unwrap();
    check(
        &b,
        [
            ("100", "1000.00"),
            ("50", "1000.00"),
            ("51", "1020.00"),
            ("51", "1020.00"),
        ],
    );
    let chart = kansha_core::reports::security_chart(
        b.conn(),
        vti,
        kansha_core::reports::SecurityChartKind::MarketValue,
        date("2026-06-01"),
        date("2026-06-01"),
        false,
    )
    .unwrap();
    assert_eq!(chart.series[0].values, [m("1000.00")]);
}

/// One split entered in two accounts, a day apart, is one split.
#[test]
fn a_split_entered_in_two_accounts_counts_once() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let two = b.account("Second", AccountType::Brokerage).unwrap();
    for a in [brk, two] {
        b.invest(&buy(a, vti, "2026-05-01", "10", "900.00"))
            .unwrap();
    }
    b.price(vti, date("2026-05-29"), p("100")).unwrap();
    b.invest(&split(brk, vti, "2026-06-01", 2, 1)).unwrap();
    b.invest(&split(two, vti, "2026-06-02", 2, 1)).unwrap();
    for a in [brk, two] {
        let h = invest::holdings(b.conn(), a, date("2026-06-10"), None).unwrap();
        assert_eq!(h.positions[0].market_value, Some(m("1000.00")));
    }
    // A real second split in the same account counts too.
    b.invest(&split(brk, vti, "2026-06-05", 2, 1)).unwrap();
    let h = invest::holdings(b.conn(), brk, date("2026-06-10"), None).unwrap();
    assert_eq!(h.positions[0].price, Some(p("25")));
    assert_eq!(h.positions[0].market_value, Some(m("1000.00")));
}

/// PRC-040 (audit FA-13): a provider's closes are already divided by
/// later splits, so one from before a split is multiplied back.
#[test]
fn a_downloaded_price_from_before_a_split_is_put_back() {
    use kansha_core::securities::download::{self, Fetched, Quote, Target};
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-05-01", "10", "900.00"))
        .unwrap();
    b.invest(&split(brk, vti, "2026-06-01", 10, 1)).unwrap();
    // A split still to come has not touched the provider's prices.
    b.invest(&split(brk, vti, "2026-07-15", 2, 1)).unwrap();
    let mut fetch = |d: &str, price: &str| {
        let f = [Fetched {
            target: Target {
                security: vti,
                ticker: "VTI".into(),
            },
            result: Ok(Quote {
                price: p(price),
                date: date(d),
            }),
        }];
        b.write(|tx| download::store(tx, &f, date("2026-06-30")))
            .unwrap();
        securities::find_price(b.conn(), vti, date(d))
            .unwrap()
            .unwrap()
            .price
    };
    assert_eq!(fetch("2026-05-29", "120.888"), p("1208.88"));
    assert_eq!(fetch("2026-06-01", "121.5"), p("121.5"));
    let h = invest::holdings(b.conn(), brk, date("2026-05-31"), None).unwrap();
    assert_eq!(h.positions[0].market_value, Some(m("12088.80")));
}

/// POS-040 (audit FA-69): the day gain on the day of a split, a
/// purchase, and a sale.
#[test]
fn day_gain_on_the_day_of_a_split_a_purchase_and_a_sale() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    b.invest(&buy(brk, vti, "2026-05-01", "10", "900.00"))
        .unwrap();
    for (d, price) in [
        ("2026-05-29", "100"),
        ("2026-06-01", "50.20"),
        ("2026-06-02", "51.20"),
        ("2026-06-03", "52.20"),
    ] {
        b.price(vti, date(d), p(price)).unwrap();
    }
    b.invest(&split(brk, vti, "2026-06-01", 2, 1)).unwrap();
    b.invest(&buy(brk, vti, "2026-06-02", "10", "515.00"))
        .unwrap();
    let mut sale = InvInput::new(brk, InvAction::Sell, date("2026-06-03"));
    sale.security = Some(vti);
    sale.quantity = Some(q("20"));
    sale.amount = Some(m("1000.00"));
    sale.lot_method = Some(LotMethod::Fifo);
    b.invest(&sale).unwrap();

    let day = |d: &str| {
        let pf = invest::portfolio(b.conn(), &[brk], None, date(d), false).unwrap();
        let pos = &pf.accounts[0].positions[0];
        assert_eq!(pf.total.day_gain, pos.day_gain);
        (
            pos.day_gain,
            pos.day_percent.clone(),
            pos.lots.iter().map(|l| l.day_gain).collect::<Vec<_>>(),
            pf.total.day_percent.clone(),
        )
    };
    let gain = |s: &str| Some(m(s));
    let pct = |s: &str| Some(s.to_string());
    // Split: 20 shares, 50.00 to 50.20.
    assert_eq!(
        day("2026-06-01"),
        (gain("4.00"), pct("0.40"), vec![gain("4.00")], pct("0.40"))
    );
    // Purchase: 20 held gained 1.00 each; 10 bought at 51.50 lost 0.30
    // each. Before: 1,004.00 held and 515.00 paid.
    assert_eq!(
        day("2026-06-02"),
        (
            gain("17.00"),
            pct("1.99"),
            vec![gain("20.00"), gain("-3.00")],
            pct("1.12")
        )
    );
    // Sale: only the 10 shares still held count.
    assert_eq!(
        day("2026-06-03"),
        (gain("10.00"), pct("1.95"), vec![gain("10.00")], pct("1.95"))
    );
}

/// PRC-070: a trade of a security with no ticker adds its price per share
/// to the price history when its date has none; a price already there,
/// a security with a ticker, and a trade without a price are left alone.
#[test]
fn trades_of_a_security_with_no_ticker_fill_in_its_price_history() {
    let mut b = book();
    let (brk, vti) = funded(&mut b);
    let plan = b
        .security("529 Index Portfolio", "", SecurityType::MutualFund)
        .unwrap();
    let trade = |action, s, d: &str, price: Option<&str>| {
        let mut i = InvInput::new(brk, action, date(d));
        i.security = Some(s);
        i.quantity = Some(q("10"));
        i.price = price.map(p);
        i.amount = Some(m("500.00"));
        i
    };
    let history = |b: &Book, s| -> Vec<(String, Price)> {
        securities::prices(b.conn(), s)
            .unwrap()
            .into_iter()
            .map(|x| (x.date.to_string(), x.price))
            .collect()
    };
    b.price(plan, date("2026-02-03"), p("50.5")).unwrap();
    for (action, d, price) in [
        (InvAction::Buy, "2026-02-02", Some("50")),
        // The price entered by hand stays.
        (InvAction::Buy, "2026-02-03", Some("50")),
        (InvAction::ReinvestDividend, "2026-02-04", Some("50.1")),
        (InvAction::Sell, "2026-02-05", Some("50.2")),
        (InvAction::Buy, "2026-02-06", None),
    ] {
        b.invest(&trade(action, plan, d, price)).unwrap();
    }
    assert_eq!(
        history(&b, plan),
        [
            ("2026-02-05".to_string(), p("50.2")),
            ("2026-02-04".to_string(), p("50.1")),
            ("2026-02-03".to_string(), p("50.5")),
            ("2026-02-02".to_string(), p("50")),
        ]
    );
    let added = securities::find_price(b.conn(), plan, date("2026-02-05")).unwrap();
    assert_eq!(added.unwrap().source, PriceSource::Manual);

    b.invest(&trade(InvAction::Buy, vti, "2026-02-02", Some("50")))
        .unwrap();
    assert!(history(&b, vti).is_empty());
}

/// PRC-070: correcting a trade's price corrects the price it added; a
/// different price on that date stays. A new date gets the price and the
/// old date keeps its own. A change to the memo alone, or deleting the
/// trade, leaves the history as it is.
#[test]
fn changing_a_trade_with_no_ticker_corrects_the_price_it_added() {
    let mut b = book();
    let (brk, _) = funded(&mut b);
    let plan = b
        .security("529 Index Portfolio", "", SecurityType::MutualFund)
        .unwrap();
    let mut i = buy(brk, plan, "2026-02-02", "10", "500.00");
    i.price = Some(p("55"));
    let id = b.invest(&i).unwrap().txn.id;
    let at = |b: &Book, d: &str| {
        securities::find_price(b.conn(), plan, date(d))
            .unwrap()
            .map(|x| x.price)
    };
    assert_eq!(at(&b, "2026-02-02"), Some(p("55")));

    i.price = Some(p("50"));
    b.write(|tx| invest::update(tx, id, &i, false)).unwrap();
    assert_eq!(at(&b, "2026-02-02"), Some(p("50")));

    b.price(plan, date("2026-02-02"), p("50.25")).unwrap();
    i.price = Some(p("50.01"));
    b.write(|tx| invest::update(tx, id, &i, false)).unwrap();
    assert_eq!(at(&b, "2026-02-02"), Some(p("50.25")));

    i.date = date("2026-02-03");
    b.write(|tx| invest::update(tx, id, &i, false)).unwrap();
    assert_eq!(at(&b, "2026-02-02"), Some(p("50.25")));
    assert_eq!(at(&b, "2026-02-03"), Some(p("50.01")));

    b.write(|tx| securities::delete_price(tx, plan, date("2026-02-03")))
        .unwrap();
    i.memo = "birthday".into();
    b.write(|tx| invest::update(tx, id, &i, false)).unwrap();
    assert_eq!(at(&b, "2026-02-03"), None);

    b.write(|tx| invest::delete(tx, id, false)).unwrap();
    assert_eq!(at(&b, "2026-02-02"), Some(p("50.25")));
}
