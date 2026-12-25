//! Checking and savings downloads (MIG-207, #131), from made-up files:
//! read as SGML and XML, money in and out, check numbers, the same file
//! twice, and a transfer that is in two accounts' downloads entered once,
//! through undo and rollback too. Card downloads are in `bank_import`.

use kansha_core::accounts::{AccountFields, AccountId, AccountType};
use kansha_core::categories::{CategoryId, CategoryKind};
use kansha_core::entries::review::{self, Approved, EntryEdit, PendingView};
use kansha_core::import::bank::{
    BankFile, BankMatch, BankOptions, BankPreview, RowChoice, RowFate,
};
use kansha_core::import::rollback;
use kansha_core::ledger::{Cleared, Target, TxnId};
use kansha_core::persistence::{entries as repo, imports};
use kansha_core::testkit::Book;
use kansha_core::undo::{self, Undo};
use kansha_core::{Error, Money};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

/// `TRNTYPE`, day of November 2026, amount, name, check number.
type Row<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

/// A bank's statement of these rows as SGML, its values left unclosed.
fn sgml(id: &str, kind: &str, rows: &[Row<'_>], balance: &str) -> String {
    let rows: String = rows
        .iter()
        .enumerate()
        .map(|(i, (t, day, amount, name, check))| {
            let check = if check.is_empty() {
                String::new()
            } else {
                format!("<CHECKNUM>{check}")
            };
            format!(
                "<STMTTRN><TRNTYPE>{t}<DTPOSTED>202611{day}120000<TRNAMT>{amount}\
<FITID>{kind}{i}{check}<NAME>{name}</STMTTRN>"
            )
        })
        .collect();
    format!(
        "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\n\r\n<OFX><BANKMSGSRSV1><STMTTRNRS>\
<STMTRS><CURDEF>USD<BANKACCTFROM><BANKID>1234<ACCTID>{id}<ACCTTYPE>{kind}</BANKACCTFROM>\
<BANKTRANLIST>{rows}</BANKTRANLIST><LEDGERBAL><BALAMT>{balance}<DTASOF>20261109</LEDGERBAL>\
</STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>"
    )
}

/// The same as XML, every value closed.
fn xml(id: &str, kind: &str, rows: &[Row<'_>], balance: &str) -> String {
    let rows: String = rows
        .iter()
        .enumerate()
        .map(|(i, (t, day, amount, name, check))| {
            let check = if check.is_empty() {
                String::new()
            } else {
                format!("<CHECKNUM>{check}</CHECKNUM>")
            };
            format!(
                "<STMTTRN><TRNTYPE>{t}</TRNTYPE><DTPOSTED>202611{day}120000</DTPOSTED>\
<TRNAMT>{amount}</TRNAMT><FITID>{kind}{i}</FITID>{check}<NAME>{name}</NAME></STMTTRN>\n"
            )
        })
        .collect();
    format!(
        "<?xml version=\"1.0\"?><?OFX OFXHEADER=\"200\" VERSION=\"211\"?>\n<OFX><BANKMSGSRSV1>\
<STMTTRNRS><STMTRS><CURDEF>USD</CURDEF><BANKACCTFROM><BANKID>1234</BANKID><ACCTID>{id}</ACCTID>\
<ACCTTYPE>{kind}</ACCTTYPE></BANKACCTFROM><BANKTRANLIST>\n{rows}</BANKTRANLIST><LEDGERBAL>\
<BALAMT>{balance}</BALAMT><DTASOF>20261109</DTASOF></LEDGERBAL></STMTRS></STMTTRNRS>\
</BANKMSGSRSV1></OFX>"
    )
}

/// A card's statement of these rows.
fn card(rows: &[Row<'_>]) -> String {
    sgml("290421826-5063", "CREDITLINE", rows, "-100.00")
}

const CHK: &str = "000123451111";
const SAV: &str = "000123452222";

struct Fx {
    book: Book,
    chk: AccountId,
    sav: AccountId,
    card: AccountId,
    groceries: CategoryId,
}

fn fx() -> Fx {
    let mut book = Book::new(date("2026-11-10")).unwrap();
    let mut account = |name: &str, kind, number: &str| {
        let mut f = AccountFields::new(name, kind);
        f.account_number = number.into();
        book.account_with(&f).unwrap()
    };
    let chk = account("Checking", AccountType::Checking, "1111");
    let sav = account("Savings", AccountType::Savings, "2222");
    let card = account("Visa", AccountType::CreditCard, "5063");
    let groceries = book
        .category("Food:Groceries", CategoryKind::Expense)
        .unwrap();
    book.category("Salary", CategoryKind::Income).unwrap();
    book.category("Loan:Interest", CategoryKind::Expense)
        .unwrap();
    Fx {
        book,
        chk,
        sav,
        card,
        groceries,
    }
}

fn preview(f: &Fx, text: &str, o: &BankOptions) -> BankPreview {
    BankFile::new("d.ofx", text.as_bytes().to_vec())
        .unwrap()
        .preview(f.book.conn(), o)
        .unwrap()
}

/// Added, matched, skipped.
fn import_with(f: &mut Fx, text: &str, o: &BankOptions) -> (i64, i64, i64) {
    let clock = *f.book.clock();
    let r = BankFile::new("d.ofx", text.as_bytes().to_vec())
        .unwrap()
        .run(f.book.db_mut(), &clock, o, None)
        .unwrap();
    (r.added, r.matched, r.skipped)
}

fn import(f: &mut Fx, text: &str) -> (i64, i64, i64) {
    import_with(f, text, &BankOptions::default())
}

fn pending(f: &Fx) -> Vec<PendingView> {
    review::pending(f.book.conn()).unwrap()
}

/// Give the waiting row called `payee` its category; its id.
fn set(f: &mut Fx, payee: &str, category: &str) -> i64 {
    let v = pending(f).into_iter().find(|v| v.payee == payee).unwrap();
    let edit = EntryEdit {
        date: v.date,
        payee: v.payee.clone(),
        amount: v.amount,
        account: v.account.given.clone(),
        category: Some(category.into()),
        memo: v.memo.clone(),
        splits: Vec::new(),
    };
    f.book.write(|tx| review::edit(tx, v.id, &edit)).unwrap();
    v.id
}

fn approve(f: &mut Fx, ids: &[i64]) -> (Approved, Undo) {
    let (a, u) = f.book.write(|tx| review::approve(tx, ids)).unwrap();
    (a, u.expect("approving can be undone"))
}

fn cleared(f: &Fx, id: TxnId, account: AccountId) -> Cleared {
    let t = f.book.txn(id).unwrap();
    t.posting_for(account).unwrap().cleared
}

fn balances(f: &Fx) -> [Money; 3] {
    [f.chk, f.sav, f.card].map(|a| f.book.balance(a).unwrap())
}

/// The newest import, rolled back.
fn roll_back(f: &mut Fx) -> kansha_core::import::RollbackResult {
    let clock = *f.book.clock();
    let id = imports::list(f.book.conn())
        .unwrap()
        .into_iter()
        .find(|b| b.can_roll_back)
        .unwrap()
        .id;
    rollback(f.book.db_mut(), &clock, id).unwrap()
}

fn clean(f: &Fx) {
    let r = kansha_core::integrity::check(f.book.conn()).unwrap();
    assert!(r.is_clean(), "{r:?}");
}

const PAY: Row<'static> = ("DEBIT", "05", "-250.00", "VISA PAYMENT", "");
const PAID: Row<'static> = ("CREDIT", "07", "250.00", "Payment Thank You", "");

#[test]
fn checking_and_savings_files_import_as_sgml_and_as_xml() {
    for write in [sgml, xml] {
        let mut f = fx();
        let checking = write(
            CHK,
            "CHECKING",
            &[
                ("DEBIT", "02", "-42.17", "CORNER GROCERY", ""),
                ("DEP", "03", "1500.00", "PAYROLL", ""),
            ],
            "2400.10",
        );
        let p = preview(&f, &checking, &BankOptions::default());
        let s = &p.statements[0];
        assert_eq!((s.found, s.account), (BankMatch::Number, Some(f.chk)));
        assert!(!s.card && p.ready);
        assert_eq!((s.rows, s.new), (2, 2));
        assert_eq!(s.balance, Some(m("2400.10")));
        assert_eq!(import(&mut f, &checking), (2, 0, 0));

        let savings = write(
            SAV,
            "SAVINGS",
            &[("INT", "04", "1.23", "INTEREST PAID", "")],
            "501.23",
        );
        assert_eq!(import(&mut f, &savings), (1, 0, 0));

        // Money in is an amount below zero in review, as a card's
        // payment is, and takes an income category.
        assert_eq!(
            pending(&f).iter().map(|v| v.amount).collect::<Vec<_>>(),
            [m("42.17"), m("-1500.00"), m("-1.23")]
        );
        let ids = [
            set(&mut f, "CORNER GROCERY", "Groceries"),
            set(&mut f, "PAYROLL", "salary"),
            // The income category by its whole name, not Loan:Interest.
            set(&mut f, "INTEREST PAID", "Interest"),
        ];
        let (a, _) = approve(&mut f, &ids);
        assert_eq!((a.txns.len(), a.joined), (3, 0));
        assert_eq!(balances(&f), [m("1457.83"), m("1.23"), m("0.00")]);
        assert_eq!(cleared(&f, a.txns[1], f.chk), Cleared::Cleared);
        let interest = f.book.find_category("Interest").unwrap().unwrap();
        assert!(
            f.book
                .txn(a.txns[2])
                .unwrap()
                .postings
                .iter()
                .any(|p| p.target == Target::Category(interest) && p.amount == m("-1.23"))
        );

        // The same files again add nothing, approved or waiting.
        assert_eq!(import(&mut f, &checking), (0, 0, 2));
        assert_eq!(import(&mut f, &savings), (0, 0, 1));
        clean(&f);
    }
}

#[test]
fn review_offers_income_categories_for_a_downloads_rows() {
    let f = fx();
    let list = review::pending_list(f.book.conn()).unwrap();
    for n in ["Salary", "Interest", "Dividends"] {
        assert!(list.income.iter().any(|c| c == n), "{n}");
        assert!(!list.categories.iter().any(|c| c == n), "{n}");
    }
    assert!(list.categories.iter().any(|c| c == "[Checking]"));
}

#[test]
fn a_statement_only_goes_to_an_account_of_its_kind() {
    let f = fx();
    let text = sgml("9995063", "CHECKING", &[PAY], "1.00");
    // The card's number ends the same, but this is a bank statement.
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(p.statements[0].found, BankMatch::None);
    assert!(!p.ready);
    let kinds: Vec<(&str, bool)> = p
        .accounts
        .iter()
        .map(|a| (a.name.as_str(), a.card))
        .collect();
    assert_eq!(
        kinds,
        [("Checking", false), ("Savings", false), ("Visa", true)]
    );

    let mut o = BankOptions::default();
    o.accounts.insert(p.statements[0].key.clone(), Some(f.card));
    let e = BankFile::new("d.ofx", text.into_bytes())
        .unwrap()
        .preview(f.book.conn(), &o)
        .unwrap_err();
    assert!(matches!(&e, Error::Invalid(s) if s.contains("checking, savings or money market")));
}

#[test]
fn a_money_market_statement_imports_and_its_transfer_joins() {
    let mut f = fx();
    let mut a = AccountFields::new("Reserve", AccountType::MoneyMarket);
    a.account_number = "2222".into(); // As the savings account's.
    let mm = f.book.account_with(&a).unwrap();
    let text = sgml(
        "882222",
        "MONEYMRKT",
        &[
            ("CREDIT", "05", "300.00", "FROM CHECKING", ""),
            ("INT", "06", "4.10", "INTEREST PAID", ""),
        ],
        "304.10",
    );
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(p.statements[0].account, Some(mm));
    assert_eq!(import(&mut f, &text), (2, 0, 0));
    let out = sgml(
        CHK,
        "CHECKING",
        &[("DEBIT", "05", "-300.00", "TO RESERVE", "")],
        "1.00",
    );
    assert_eq!(import(&mut f, &out), (1, 0, 0));
    assert_eq!(
        review::pending_list(f.book.conn()).unwrap().money_market,
        ["Reserve"]
    );
    let ids = [
        set(&mut f, "FROM CHECKING", "[Checking]"),
        set(&mut f, "TO RESERVE", "[Reserve]"),
        set(&mut f, "INTEREST PAID", "Salary"),
    ];
    let (done, _) = approve(&mut f, &ids);
    assert_eq!(done.joined, 1);
    assert_eq!(f.book.balance(mm).unwrap(), m("304.10"));
    assert_eq!(f.book.balance(f.chk).unwrap(), m("-300.00"));
    assert_eq!(import(&mut f, &text), (0, 0, 2));
    clean(&f);
}

#[test]
fn one_number_for_checking_and_savings_is_told_apart_by_type() {
    let mut f = fx();
    let mut account = |name: &str, kind| {
        let mut a = AccountFields::new(name, kind);
        a.account_number = "3333".into();
        f.book.account_with(&a).unwrap()
    };
    let (c, s) = (
        account("CU Checking", AccountType::Checking),
        account("CU Savings", AccountType::Savings),
    );
    let row: Row<'_> = ("DEBIT", "05", "-10.00", "FEE", "");
    for (kind, id) in [("CHECKING", c), ("SAVINGS", s)] {
        let text = sgml("773333", kind, &[row], "1.00");
        let p = preview(&f, &text, &BankOptions::default());
        assert_eq!(p.statements[0].account, Some(id));
        // The other account's equal row is not this one's.
        assert_eq!(import(&mut f, &text), (1, 0, 0));
    }
}

#[test]
fn a_card_payment_in_both_downloads_is_one_transfer() {
    // Either download may come first.
    for bank_first in [true, false] {
        let mut f = fx();
        let bank = sgml(CHK, "CHECKING", &[PAY], "0.00");
        let (first, second, payee, other) = if bank_first {
            (bank, card(&[PAID]), "VISA PAYMENT", "[Visa]")
        } else {
            (card(&[PAID]), bank, "Payment Thank You", "[Checking]")
        };
        assert_eq!(import(&mut f, &first), (1, 0, 0));
        let id = set(&mut f, payee, other);
        let (a, _) = approve(&mut f, &[id]);
        let txn = a.txns[0];
        assert_eq!(balances(&f), [m("-250.00"), m("0.00"), m("250.00")]);

        // The other side's download finds it.
        assert_eq!(import(&mut f, &second), (0, 1, 0));
        assert_eq!(cleared(&f, txn, f.chk), Cleared::Cleared);
        assert_eq!(cleared(&f, txn, f.card), Cleared::Cleared);
        assert_eq!(balances(&f), [m("-250.00"), m("0.00"), m("250.00")]);
        // Both files again: nothing.
        assert_eq!(import(&mut f, &first), (0, 0, 1));
        assert_eq!(import(&mut f, &second), (0, 0, 1));

        // The newer one rolled back leaves the first one's.
        roll_back(&mut f);
        assert_eq!(balances(&f), [m("-250.00"), m("0.00"), m("250.00")]);
        roll_back(&mut f);
        assert_eq!(balances(&f), [Money::ZERO; 3]);
        clean(&f);
    }
}

/// Both downloads in review, the checking side approved as the transfer.
fn both_waiting(f: &mut Fx) -> (TxnId, i64) {
    assert_eq!(import(f, &sgml(CHK, "CHECKING", &[PAY], "0.00")), (1, 0, 0));
    assert_eq!(import(f, &card(&[PAID])), (1, 0, 0));
    let a = set(f, "VISA PAYMENT", "[Visa]");
    let b = set(f, "Payment Thank You", "[Checking]");
    let (r, _) = approve(f, &[a]);
    (r.txns[0], b)
}

#[test]
fn a_transfer_approved_from_both_sides_is_entered_once_and_undone_whole() {
    let mut f = fx();
    let (txn, b) = both_waiting(&mut f);
    assert_eq!(cleared(&f, txn, f.card), Cleared::Unmarked);
    let (r, u) = approve(&mut f, &[b]);
    assert_eq!((r.txns.len(), r.joined, r.account), (0, 1, Some(f.card)));
    assert_eq!(cleared(&f, txn, f.card), Cleared::Cleared);
    assert_eq!(balances(&f), [m("-250.00"), m("0.00"), m("250.00")]);
    clean(&f);

    // Undo: the row waits again, the transfer stays.
    f.book.write(|tx| undo::apply(tx, &u, false)).unwrap();
    assert_eq!(pending(&f).len(), 1);
    assert_eq!(cleared(&f, txn, f.card), Cleared::Unmarked);
    assert_eq!(balances(&f), [m("-250.00"), m("0.00"), m("250.00")]);
    let e = repo::get(f.book.conn(), b).unwrap();
    assert!(e.matched.is_none() && e.bank_account.is_none());
    clean(&f);
}

#[test]
fn both_sides_approved_together_are_one_transfer() {
    let mut f = fx();
    // One file holding both accounts' statements.
    let move_out: Row<'_> = ("XFER", "05", "-75.00", "TO SAVINGS", "");
    let move_in: Row<'_> = ("XFER", "05", "75.00", "FROM CHECKING", "");
    let part = |t: String| {
        let t = t.split_once("<STMTTRNRS>").unwrap().1.to_string();
        t.split_once("</BANKMSGSRSV1>").unwrap().0.to_string()
    };
    let text = format!(
        "<OFX><BANKMSGSRSV1><STMTTRNRS>{}<STMTTRNRS>{}</BANKMSGSRSV1></OFX>",
        part(sgml(CHK, "CHECKING", &[move_out], "0.00")),
        part(sgml(SAV, "SAVINGS", &[move_in], "0.00"))
    );
    assert_eq!(import(&mut f, &text), (2, 0, 0));
    let ids = [
        set(&mut f, "TO SAVINGS", "[Savings]"),
        set(&mut f, "FROM CHECKING", "[Checking]"),
    ];
    let (r, u) = approve(&mut f, &ids);
    assert_eq!((r.txns.len(), r.joined), (1, 1));
    assert_eq!(balances(&f), [m("-75.00"), m("75.00"), m("0.00")]);
    f.book.write(|tx| undo::apply(tx, &u, false)).unwrap();
    assert_eq!(balances(&f), [Money::ZERO; 3]);
    assert_eq!(pending(&f).len(), 2);

    approve(&mut f, &ids);
    let r = roll_back(&mut f);
    assert_eq!((r.transactions, r.entries, r.matched), (1, 2, 0));
    assert_eq!(balances(&f), [Money::ZERO; 3]);
    assert!(pending(&f).is_empty());
    clean(&f);
}

#[test]
fn two_equal_transfers_stay_two() {
    let mut f = fx();
    let later: Row<'_> = ("DEBIT", "08", "-250.00", "VISA PAYMENT 2", "");
    import(&mut f, &sgml(CHK, "CHECKING", &[PAY, later], "0.00"));
    let ids = [
        set(&mut f, "VISA PAYMENT", "[Visa]"),
        set(&mut f, "VISA PAYMENT 2", "[Visa]"),
    ];
    let (r, _) = approve(&mut f, &ids);
    assert_eq!((r.txns.len(), r.joined), (2, 0));
    let paid2: Row<'_> = ("CREDIT", "09", "250.00", "Payment Thank You", "");
    assert_eq!(import(&mut f, &card(&[PAID, paid2])), (0, 2, 0));
    assert_eq!(balances(&f), [m("-500.00"), m("0.00"), m("500.00")]);
}

#[test]
fn a_transfer_both_downloads_hold_survives_the_newer_ones_rollback() {
    let mut f = fx();
    // Checking first, the card second; the card's row is approved first,
    // so the newer import made the transfer the older one's row joined.
    import(&mut f, &sgml(CHK, "CHECKING", &[PAY], "0.00"));
    import(&mut f, &card(&[PAID]));
    let a = set(&mut f, "VISA PAYMENT", "[Visa]");
    let b = set(&mut f, "Payment Thank You", "[Checking]");
    let (made, _) = approve(&mut f, &[b]);
    assert_eq!(approve(&mut f, &[a]).0.joined, 1);
    let txn = made.txns[0];

    let r = roll_back(&mut f);
    assert_eq!((r.transactions, r.entries), (0, 1));
    assert_eq!(cleared(&f, txn, f.chk), Cleared::Cleared);
    assert_eq!(cleared(&f, txn, f.card), Cleared::Unmarked);
    assert_eq!(balances(&f), [m("-250.00"), m("0.00"), m("250.00")]);
    clean(&f);
    // The older one's own now: it goes with it.
    assert_eq!(roll_back(&mut f).transactions, 1);
    assert_eq!(balances(&f), [Money::ZERO; 3]);
    clean(&f);
}

#[test]
fn a_transfer_typed_already_is_matched_not_added_again() {
    let mut f = fx();
    let id = f
        .book
        .entry(f.chk, date("2026-11-04"))
        .payee("Card payment")
        .amount(m("-250.00"))
        .transfer(f.card)
        .save()
        .unwrap()
        .id;
    assert_eq!(
        import(&mut f, &sgml(CHK, "CHECKING", &[PAY], "0.00")),
        (0, 1, 0)
    );
    assert_eq!(cleared(&f, id, f.card), Cleared::Unmarked);
    assert_eq!(import(&mut f, &card(&[PAID])), (0, 1, 0));
    assert_eq!(cleared(&f, id, f.card), Cleared::Cleared);
    // Both only matched: rolled back, it is as typed.
    roll_back(&mut f);
    roll_back(&mut f);
    assert_eq!(cleared(&f, id, f.chk), Cleared::Unmarked);
    assert_eq!(cleared(&f, id, f.card), Cleared::Unmarked);
    clean(&f);
}

fn check(f: &mut Fx, day: &str, num: &str, amount: &str) -> TxnId {
    f.book
        .entry(f.chk, date(day))
        .payee("Landlord")
        .check_num(num)
        .amount(m(amount))
        .category(f.groceries)
        .save()
        .unwrap()
        .id
}

#[test]
fn a_check_is_matched_by_its_number() {
    let mut f = fx();
    // Two checks of one amount: the date alone would take the wrong one.
    let old = check(&mut f, "2026-08-01", "1041", "-100.00");
    let new = check(&mut f, "2026-11-04", "1042", "-100.00");
    let row: Row<'_> = ("CHECK", "05", "-100.00", "CHECK PAID", "0001041");
    let p = preview(
        &f,
        &sgml(CHK, "CHECKING", &[row], "0.00"),
        &BankOptions::default(),
    );
    let l = &p.statements[0].lines[0];
    assert_eq!((l.fate, l.check_num.as_str()), (RowFate::Matched, "1041"));
    let t = l.txn.as_ref().unwrap();
    assert_eq!((t.txn, t.check_num.as_str()), (old, "1041"));
    assert!(!l.several);
    assert_eq!(
        l.candidates.len(),
        1,
        "another check's number is another check"
    );
    import(&mut f, &sgml(CHK, "CHECKING", &[row], "0.00"));
    assert_eq!(cleared(&f, old, f.chk), Cleared::Cleared);
    assert_eq!(cleared(&f, new, f.chk), Cleared::Unmarked);
}

#[test]
fn a_check_matches_an_entry_with_no_number_which_stays_without_one() {
    let mut f = fx();
    let id = check(&mut f, "2026-11-04", "", "-100.00");
    let row: Row<'_> = ("CHECK", "05", "-100.00", "CHECK PAID", "1041");
    assert_eq!(
        import(&mut f, &sgml(CHK, "CHECKING", &[row], "0.00")),
        (0, 1, 0)
    );
    assert_eq!(f.book.txn(id).unwrap().check_num, "");
}

#[test]
fn a_check_with_the_right_number_and_another_amount_is_a_near_match() {
    let mut f = fx();
    let id = check(&mut f, "2026-11-05", "1041", "-10.00");
    let row: Row<'_> = ("CHECK", "05", "-100.00", "CHECK PAID", "1041");
    let text = sgml(CHK, "CHECKING", &[row], "0.00");
    let p = preview(&f, &text, &BankOptions::default());
    let l = &p.statements[0].lines[0];
    assert_eq!((l.fate, l.near[0].txn), (RowFate::Review, id));
    let mut o = BankOptions::default();
    o.rows
        .entry(p.statements[0].key.clone())
        .or_default()
        .insert(l.fitid.clone(), RowChoice::Update(id));
    assert_eq!(import_with(&mut f, &text, &o), (0, 1, 0));
    assert_eq!(balances(&f)[0], m("-100.00"));
}

#[test]
fn a_new_check_keeps_its_number_and_a_banks_reference_is_none() {
    let mut f = fx();
    let rows: [Row<'_>; 4] = [
        ("CHECK", "05", "-100.00", "A CHECK", "001041"),
        ("DEBIT", "05", "-7.00", "A REFERENCE", "20261105000123"),
        ("DEP", "05", "9.00", "A DEPOSIT", "77"),
        ("DEBIT", "05", "-8.00", "NOT DIGITS", "ATM12"),
    ];
    import(&mut f, &sgml(CHK, "CHECKING", &rows, "0.00"));
    let nums: Vec<String> = pending(&f).into_iter().map(|v| v.check_num).collect();
    assert_eq!(nums, ["1041", "", "", ""]);
    let id = set(&mut f, "A CHECK", "Groceries");
    let (r, _) = approve(&mut f, &[id]);
    assert_eq!(f.book.txn(r.txns[0]).unwrap().check_num, "1041");
}

#[test]
fn the_reconcile_offer_has_a_bank_accounts_balance_as_it_is() {
    let mut f = fx();
    let clock = *f.book.clock();
    let text = sgml(CHK, "CHECKING", &[PAY], "2400.10");
    let r = BankFile::new("d.ofx", text.into_bytes())
        .unwrap()
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!(r.reconcile[0].account, f.chk);
    assert_eq!(r.reconcile[0].statement_balance, m("2400.10"));
}
