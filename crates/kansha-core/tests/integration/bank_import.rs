//! Card downloads into the review list (MIG-207, CLI-040; a bank's are
//! in `bank_statements`): rows become
//! pending entries with no category, the card account found by its
//! number's last digits or as chosen before, rows received before
//! skipped, approval cleared and signed as CLI-040, and rollback taking
//! entries and approved transactions back out.

use kansha_core::accounts::{AccountFields, AccountId, AccountType};
use kansha_core::categories::{CategoryId, CategoryKind};
use kansha_core::entries::review::{self, EntryEdit, SplitEdit};
use kansha_core::import::bank::{BankFile, BankMatch, BankOptions};
use kansha_core::import::rollback;
use kansha_core::ledger::{Cleared, Target};
use kansha_core::payee_rules::{self, PayeeRuleFields, RuleMatch};
use kansha_core::persistence::entries::{self as repo, PendingStatus};
use kansha_core::persistence::imports;
use kansha_core::persistence::payee_rules as payee_rules_repo;
use kansha_core::reconcile::{self, StartInput};
use kansha_core::testkit::Book;
use kansha_core::{Error, Money};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

/// A card statement shaped like a card company's QFX: two charges and a
/// payment, account id ending 5063.
fn card_qfx(extra: &str) -> String {
    format!(
        "OFXHEADER:100\r\nDATA:OFXSGML\r\nVERSION:102\r\nCHARSET:1252\r\n\r\n\
<OFX><SIGNONMSGSRSV1><SONRS><STATUS><CODE>0<SEVERITY>INFO</STATUS>\
<FI><ORG>B1<FID>10898</FI><INTU.BID>10898</SONRS></SIGNONMSGSRSV1>\
<CREDITCARDMSGSRSV1><CCSTMTTRNRS><TRNUID>1<CCSTMTRS><CURDEF>USD\
<CCACCTFROM><ACCTID>123456789-5063</CCACCTFROM><BANKTRANLIST>\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261102120000[0:GMT]<TRNAMT>-42.17\
<FITID>F1<NAME>CORNER GROCERY</STMTTRN>\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261103120000[0:GMT]<TRNAMT>-9.99\
<FITID>F2<NAME>STREAMING</STMTTRN>\
<STMTTRN><TRNTYPE>CREDIT<DTPOSTED>20261104120000[0:GMT]<TRNAMT>250.00\
<FITID>F3<NAME>Payment Thank You</STMTTRN>{extra}\
</BANKTRANLIST><LEDGERBAL><BALAMT>-1234.56<DTASOF>20261106</LEDGERBAL>\
</CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>"
    )
}

/// A credit line sent as a bank statement, masked id ending 5652.
const CREDITLINE: &str = "<OFX><BANKMSGSRSV1><STMTTRNRS><STMTRS><CURDEF>USD<BANKACCTFROM>\
<BANKID>12345678<ACCTID>XXXXXXXXXXXX5652<ACCTTYPE>CREDITLINE</BANKACCTFROM><BANKTRANLIST>\
<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261019090000<TRNAMT>-5.00<FITID>20261019123456\
<NAME>PARKING </STMTTRN></BANKTRANLIST></STMTRS></STMTTRNRS></BANKMSGSRSV1></OFX>";

struct Fx {
    book: Book,
    chk: AccountId,
    card: AccountId,
    groceries: CategoryId,
}

fn fx() -> Fx {
    let mut book = Book::new(date("2026-11-10")).unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    let mut fields = AccountFields::new("Sapphire", AccountType::CreditCard);
    fields.account_number = "4111 0000 0000 5063".into();
    let card = book.account_with(&fields).unwrap();
    let mut other = AccountFields::new("Store Card", AccountType::CreditCard);
    other.account_number = "9999".into();
    book.account_with(&other).unwrap();
    let groceries = book.category("Groceries", CategoryKind::Expense).unwrap();
    book.category("Streaming", CategoryKind::Expense).unwrap();
    Fx {
        book,
        chk,
        card,
        groceries,
    }
}

fn file(text: &str) -> BankFile {
    BankFile::new("Activity.QFX", text.as_bytes().to_vec()).unwrap()
}

fn import(f: &mut Fx, text: &str, options: &BankOptions) -> kansha_core::Result<i64> {
    let clock = *f.book.clock();
    let r = file(text).run(f.book.db_mut(), &clock, options, None)?;
    Ok(r.added)
}

fn pending(f: &Fx) -> Vec<review::PendingView> {
    review::pending(f.book.conn()).unwrap()
}

fn set_category(f: &mut Fx, v: &review::PendingView, category: &str) {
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
}

fn clean(book: &Book) {
    let r = kansha_core::integrity::check(book.conn()).unwrap();
    assert!(r.is_clean(), "{r:?}");
}

#[test]
fn rows_arrive_for_review_with_no_category_and_the_card_found_by_number() {
    let mut f = fx();
    let p = file(&card_qfx(""))
        .preview(f.book.conn(), &BankOptions::default())
        .unwrap();
    let s = &p.statements[0];
    assert_eq!(s.found, BankMatch::Number);
    assert_eq!(s.account, Some(f.card));
    assert_eq!((s.rows, s.new, s.seen), (3, 3, 0));
    assert_eq!(s.balance, Some(m("-1234.56")));
    assert!(p.ready);

    assert_eq!(
        import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap(),
        3
    );
    let v = pending(&f);
    assert_eq!(v.len(), 3);
    assert_eq!(v[0].payee, "CORNER GROCERY");
    // Spending is positive (CLI-040); the payment is a negative amount.
    assert_eq!(v[0].amount, m("42.17"));
    assert_eq!(v[2].amount, m("-250.00"));
    assert_eq!(v[0].account.resolved.as_deref(), Some("Sapphire"));
    assert_eq!(v[0].sender, "Activity.QFX");
    assert_eq!(v[0].fitid.as_deref(), Some("F1"));
    let c = v[0].category.as_ref().unwrap();
    assert_eq!(c.given, "");
    assert!(c.resolved.is_none());
    assert!(!v[0].ready);
    // Nothing in the ledger yet.
    assert_eq!(f.book.balance(f.card).unwrap(), Money::ZERO);
    clean(&f.book);
}

#[test]
fn a_blank_category_blocks_approval() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let id = pending(&f)[0].id;
    let err = f.book.write(|tx| review::approve(tx, &[id])).unwrap_err();
    assert!(err.to_string().contains("no category"), "{err}");
}

#[test]
fn approval_is_cleared_and_signed_as_cli_040_and_a_payment_is_a_transfer() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    set_category(&mut f, &v[0], "groceries");
    set_category(&mut f, &v[2], "[checking]");
    let v = pending(&f);
    assert!(v[0].ready && v[2].ready && !v[1].ready);
    assert_eq!(
        v[2].category.as_ref().unwrap().resolved.as_deref(),
        Some("[Checking]")
    );
    let (done, _) = f
        .book
        .write(|tx| review::approve(tx, &[v[0].id, v[2].id]))
        .unwrap();

    let charge = f.book.txn(done.txns[0]).unwrap();
    let card = charge.posting_for(f.card).unwrap();
    assert_eq!(card.amount, m("-42.17"));
    assert_eq!(card.cleared, Cleared::Cleared);
    assert!(
        charge
            .postings
            .iter()
            .any(|p| p.target == Target::Category(f.groceries) && p.amount == m("42.17"))
    );
    let payment = f.book.txn(done.txns[1]).unwrap();
    assert_eq!(payment.posting_for(f.card).unwrap().amount, m("250.00"));
    assert_eq!(payment.posting_for(f.chk).unwrap().amount, m("-250.00"));
    assert_eq!(f.book.balance(f.card).unwrap(), m("207.83"));
    clean(&f.book);
}

#[test]
fn a_transfer_to_the_same_account_is_refused() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    set_category(&mut f, &v[2], "[Sapphire]");
    let err = f
        .book
        .write(|tx| review::approve(tx, &[v[2].id]))
        .unwrap_err();
    assert!(err.to_string().contains("to itself"), "{err}");
}

#[test]
fn decided_rows_are_skipped_and_rows_still_in_review_are_not_added_twice() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    f.book.write(|tx| review::reject(tx, &[v[1].id])).unwrap();
    // The next download overlaps and brings one new row. F2 was
    // rejected: skipped. F1 and F3 still wait in review: left there.
    let more =
        "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261105<TRNAMT>-3.50<FITID>F4<NAME>COFFEE</STMTTRN>";
    let p = file(&card_qfx(more))
        .preview(f.book.conn(), &BankOptions::default())
        .unwrap();
    assert_eq!((p.new, p.in_review, p.seen), (1, 2, 1));
    assert_eq!(p.statements[0].lines[0].fate, RowFate::InReview);
    assert_eq!(p.statements[0].lines[1].fate, RowFate::Seen);
    assert_eq!(
        import(&mut f, &card_qfx(more), &BankOptions::default()).unwrap(),
        1
    );
    assert_eq!(pending(&f).len(), 3);
    // Again: nothing new, no import recorded.
    let clock = *f.book.clock();
    let r = file(&card_qfx(more))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!((r.batch, r.added, r.in_review, r.skipped), (None, 0, 3, 1));
    assert_eq!(imports::list(f.book.conn()).unwrap().len(), 2);
}

#[test]
fn a_row_waiting_in_review_matches_an_entry_typed_since() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    // Typed after the first download; the same file comes in again.
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!((p.matched, p.in_review, p.seen), (1, 2, 0));
    assert!(p.imported_before.is_some());
    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!((r.added, r.matched, r.in_review), (0, 1, 2));
    assert_eq!(cleared(&f, id), Cleared::Cleared);
    // Its entry left review; the other two still wait there.
    let v = pending(&f);
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|e| e.fitid.as_deref() != Some("F1")));
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!((p.matched, p.in_review, p.seen), (0, 2, 1));
    clean(&f.book);
}

#[test]
fn an_unmatched_card_is_chosen_once_and_remembered() {
    let mut f = fx();
    let p = file(CREDITLINE)
        .preview(f.book.conn(), &BankOptions::default())
        .unwrap();
    assert_eq!(p.statements[0].found, BankMatch::None);
    assert!(!p.ready);
    assert_eq!(p.accounts.iter().filter(|a| a.card).count(), 2);
    let err = import(&mut f, CREDITLINE, &BankOptions::default()).unwrap_err();
    assert!(matches!(err, Error::Invalid(_)), "{err}");

    let key = p.statements[0].key.clone();
    let mut chosen = BankOptions::default();
    chosen.accounts.insert(key, Some(f.card));
    assert_eq!(import(&mut f, CREDITLINE, &chosen).unwrap(), 1);
    assert_eq!(pending(&f)[0].payee, "PARKING");

    let again = CREDITLINE.replace("20261019123456", "20261020123456");
    let p = file(&again)
        .preview(f.book.conn(), &BankOptions::default())
        .unwrap();
    assert_eq!(p.statements[0].found, BankMatch::Remembered);
    assert_eq!(p.statements[0].account, Some(f.card));
}

#[test]
fn rollback_removes_entries_and_approved_transactions() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    set_category(&mut f, &v[0], "Groceries");
    f.book.write(|tx| review::approve(tx, &[v[0].id])).unwrap();
    f.book.write(|tx| review::reject(tx, &[v[1].id])).unwrap();
    let batch = imports::list(f.book.conn()).unwrap()[0].clone();
    assert_eq!((batch.txns, batch.in_review), (1, 1));
    assert!(batch.can_roll_back);

    let clock = *f.book.clock();
    let r = rollback(f.book.db_mut(), &clock, batch.id).unwrap();
    assert_eq!((r.transactions, r.entries), (1, 3));
    assert!(pending(&f).is_empty());
    assert_eq!(f.book.balance(f.card).unwrap(), Money::ZERO);
    assert!(repo::of_batch(f.book.conn(), batch.id).unwrap().is_empty());
    // Its rows can come in again.
    assert_eq!(
        import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap(),
        3
    );
    clean(&f.book);
}

#[test]
fn rollback_is_refused_while_an_approved_transaction_is_reconciled() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    set_category(&mut f, &v[0], "Groceries");
    let (done, _) = f.book.write(|tx| review::approve(tx, &[v[0].id])).unwrap();
    let input = StartInput {
        account: f.card,
        statement_date: date("2026-11-30"),
        statement_balance: m("42.17"),
        interest: None,
        service_charge: None,
    };
    let rec = f.book.write(|tx| reconcile::start(tx, &input)).unwrap();
    f.book
        .write(|tx| reconcile::set_checked(tx, rec.id, &done.txns, true))
        .unwrap();
    f.book.write(|tx| reconcile::finish(tx, rec.id)).unwrap();

    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let clock = *f.book.clock();
    let err = rollback(f.book.db_mut(), &clock, batch).unwrap_err();
    assert!(err.to_string().contains("reconciled"), "{err}");
    assert_eq!(
        repo::get(f.book.conn(), v[0].id).unwrap().status,
        PendingStatus::Approved
    );
}

// ---------------------------------------------------------------------------
// Matching rows to entries typed by hand (#107)
// ---------------------------------------------------------------------------

use kansha_core::import::bank::{RowChoice, RowFate};
use kansha_core::ledger::TxnId;

/// A charge typed in the card register: `amount` is what was spent.
fn typed(f: &mut Fx, day: &str, payee: &str, amount: &str) -> TxnId {
    let spent = m(amount);
    f.book
        .entry(f.card, date(day))
        .payee(payee)
        .amount(-spent)
        .category(f.groceries)
        .save()
        .unwrap()
        .id
}

fn cleared(f: &Fx, id: TxnId) -> Cleared {
    f.book.txn(id).unwrap().posting_for(f.card).unwrap().cleared
}

fn preview(f: &Fx, text: &str, options: &BankOptions) -> kansha_core::import::bank::BankPreview {
    file(text).preview(f.book.conn(), options).unwrap()
}

#[test]
fn a_typed_charge_matches_its_row_which_is_cleared_and_not_sent_for_review() {
    let mut f = fx();
    // Entered from a file two days before the bank posted it.
    let id = typed(&mut f, "2026-10-31", "Corner Grocery", "42.17");
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    let s = &p.statements[0];
    assert_eq!((s.matched, s.new, s.seen), (1, 2, 0));
    assert_eq!((p.matched, p.new), (1, 2));
    let row = &s.lines[0];
    assert_eq!(row.fitid, "F1");
    assert_eq!(row.fate, RowFate::Matched);
    assert_eq!(row.txn.as_ref().map(|t| t.txn), Some(id));
    assert_eq!(row.amount, m("-42.17"));

    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!((r.added, r.matched, r.skipped), (2, 1, 0));
    assert_eq!(cleared(&f, id), Cleared::Cleared);
    // The amount typed stays; only two rows wait for review.
    assert_eq!(f.book.balance(f.card).unwrap(), m("-42.17"));
    let v = pending(&f);
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|e| e.fitid.as_deref() != Some("F1")));
    let b = imports::list(f.book.conn()).unwrap()[0].clone();
    assert_eq!((b.txns, b.in_review, b.matched), (0, 2, 1));

    // Downloaded again: the matched row is received before; the two
    // still waiting in review are left there, not added again.
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!((p.matched, p.new, p.in_review, p.seen), (0, 0, 2, 1));
    clean(&f.book);
}

#[test]
fn a_split_entry_matches_by_its_total() {
    let mut f = fx();
    let streaming = f.book.find_category("Streaming").unwrap().unwrap();
    let id = f
        .book
        .entry(f.card, date("2026-11-02"))
        .payee("Corner Grocery")
        .amount(m("-42.17"))
        .split(Target::Category(streaming), m("-10.00"))
        .category(f.groceries)
        .save()
        .unwrap()
        .id;
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!(
        p.statements[0].lines[0].txn.as_ref().map(|t| t.txn),
        Some(id)
    );
}

#[test]
fn the_window_is_ten_days_by_default_and_the_closest_date_wins() {
    let mut f = fx();
    // Row F1 is dated 2026-11-02.
    let far = typed(&mut f, "2026-10-22", "Corner Grocery", "42.17");
    let near = typed(&mut f, "2026-11-04", "Corner Grocery", "42.17");
    let closest = typed(&mut f, "2026-11-01", "Corner Grocery", "42.17");
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    let row = &p.statements[0].lines[0];
    assert_eq!(row.txn.as_ref().map(|t| t.txn), Some(closest));
    let listed: Vec<TxnId> = row.candidates.iter().map(|t| t.txn).collect();
    assert_eq!(listed, vec![closest, near]);
    assert!(!listed.contains(&far));
    assert!(row.several);
    assert_eq!(p.statements[0].several, 1);
    assert_eq!(p.days, 10);
}

#[test]
fn the_window_can_be_set_and_is_remembered_once_imported() {
    let mut f = fx();
    // Six days before row F1 (2026-11-02), as Chase posts some.
    let six = typed(&mut f, "2026-10-27", "Corner Grocery", "42.17");
    let narrow = BankOptions {
        days: Some(5),
        ..BankOptions::default()
    };
    let p = preview(&f, &card_qfx(""), &narrow);
    assert_eq!((p.days, p.matched), (5, 0));
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!((p.days, p.matched), (10, 1));
    // Beyond 30 days is refused.
    let wide = BankOptions {
        days: Some(31),
        ..BankOptions::default()
    };
    assert!(file(&card_qfx("")).preview(f.book.conn(), &wide).is_err());
    // Imported with 5: the next file starts with 5.
    import(&mut f, &card_qfx(""), &narrow).unwrap();
    assert_eq!(cleared(&f, six), Cleared::Unmarked);
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!(p.days, 5);
}

#[test]
fn a_match_chosen_outside_a_narrowed_window_is_dropped() {
    let mut f = fx();
    let six = typed(&mut f, "2026-10-27", "Corner Grocery", "42.17");
    let key = preview(&f, &card_qfx(""), &BankOptions::default()).statements[0]
        .key
        .clone();
    let mut o = BankOptions::default();
    o.rows
        .entry(key)
        .or_default()
        .insert("F1".into(), RowChoice::Match(six));
    let p = preview(&f, &card_qfx(""), &o);
    assert!(p.statements[0].lines[0].chosen);
    o.days = Some(3);
    let p = preview(&f, &card_qfx(""), &o);
    let row = &p.statements[0].lines[0];
    assert_eq!((row.fate, row.chosen), (RowFate::Review, false));
}

#[test]
fn two_rows_of_one_amount_take_two_entries() {
    let mut f = fx();
    let more = "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261105<TRNAMT>-42.17<FITID>F4<NAME>CORNER GROCERY</STMTTRN>";
    let a = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let b = typed(&mut f, "2026-11-05", "Corner Grocery", "42.17");
    let p = preview(&f, &card_qfx(more), &BankOptions::default());
    let s = &p.statements[0];
    assert_eq!(s.lines[0].txn.as_ref().map(|t| t.txn), Some(a));
    assert_eq!(s.lines[3].txn.as_ref().map(|t| t.txn), Some(b));
    assert_eq!(s.matched, 2);
}

#[test]
fn a_slip_in_the_amount_is_a_near_match_never_taken_unasked() {
    let mut f = fx();
    // Typed 42.71 for 42.17, on the day the bank posted it.
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.71");
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    let s = &p.statements[0];
    let row = &s.lines[0];
    assert_eq!(row.fate, RowFate::Review);
    assert!(row.txn.is_none());
    assert_eq!(row.near.iter().map(|t| t.txn).collect::<Vec<_>>(), vec![id]);
    assert_eq!((s.matched, s.near, s.new), (0, 1, 3));

    // Matched as chosen: cleared, the amount typed left alone.
    let mut o = BankOptions::default();
    o.rows
        .entry(s.key.clone())
        .or_default()
        .insert("F1".into(), RowChoice::Match(id));
    let p = preview(&f, &card_qfx(""), &o);
    assert_eq!(p.statements[0].lines[0].fate, RowFate::Matched);
    assert!(p.statements[0].lines[0].chosen);
    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &o, None)
        .unwrap();
    assert_eq!((r.added, r.matched), (2, 1));
    assert_eq!(cleared(&f, id), Cleared::Cleared);
    assert_eq!(f.book.balance(f.card).unwrap(), m("-42.71"));
}

#[test]
fn a_match_can_be_turned_down_and_the_row_sent_for_review() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let key = preview(&f, &card_qfx(""), &BankOptions::default()).statements[0]
        .key
        .clone();
    let mut o = BankOptions::default();
    o.rows
        .entry(key.clone())
        .or_default()
        .insert("F1".into(), RowChoice::Review);
    let p = preview(&f, &card_qfx(""), &o);
    assert_eq!(p.statements[0].lines[0].fate, RowFate::Review);
    assert_eq!((p.matched, p.new), (0, 3));

    // An entry it cannot match is never taken: the choice is dropped.
    let other = typed(&mut f, "2026-11-20", "Elsewhere", "1.00");
    o.rows
        .entry(key)
        .or_default()
        .insert("F1".into(), RowChoice::Match(other));
    let p = preview(&f, &card_qfx(""), &o);
    let row = &p.statements[0].lines[0];
    assert_eq!(row.txn.as_ref().map(|t| t.txn), Some(id));
    assert!(!row.chosen);
    assert_eq!(cleared(&f, other), Cleared::Unmarked);
}

#[test]
fn a_reconciled_entry_matches_and_stays_reconciled() {
    // Entered and reconciled through mid-December; the download starts
    // on the 1st. The row matches and does not go for review.
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    reconcile_it(&mut f, id);
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!((p.matched, p.new), (1, 2));
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    assert_eq!(cleared(&f, id), Cleared::Reconciled);
    assert_eq!(pending(&f).len(), 2);
    // Rolling back leaves it reconciled, and is not refused for it.
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let clock = *f.book.clock();
    let r = rollback(f.book.db_mut(), &clock, batch).unwrap();
    assert_eq!((r.matched, r.entries), (1, 2));
    assert_eq!(cleared(&f, id), Cleared::Reconciled);
    clean(&f.book);
}

#[test]
fn an_entry_reconciled_after_its_match_stays_so_on_rollback() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    reconcile_it(&mut f, id);
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let clock = *f.book.clock();
    rollback(f.book.db_mut(), &clock, batch).unwrap();
    assert_eq!(cleared(&f, id), Cleared::Reconciled);
}

fn reconcile_it(f: &mut Fx, id: TxnId) {
    let input = StartInput {
        account: f.card,
        statement_date: date("2026-11-30"),
        // Owed, as the statement shows it.
        statement_balance: m("42.17"),
        interest: None,
        service_charge: None,
    };
    let rec = f.book.write(|tx| reconcile::start(tx, &input)).unwrap();
    f.book
        .write(|tx| reconcile::set_checked(tx, rec.id, &[id], true))
        .unwrap();
    f.book.write(|tx| reconcile::finish(tx, rec.id)).unwrap();
}

#[test]
fn an_entry_already_matched_is_not_a_candidate() {
    // A second row of the same amount, in a later download, does not
    // take an entry an earlier row matched.
    let mut g = fx();
    let a = typed(&mut g, "2026-11-02", "Corner Grocery", "42.17");
    import(&mut g, &card_qfx(""), &BankOptions::default()).unwrap();
    assert_eq!(cleared(&g, a), Cleared::Cleared);
    let more = "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261103<TRNAMT>-42.17<FITID>F4<NAME>CORNER GROCERY</STMTTRN>";
    let p = preview(&g, &card_qfx(more), &BankOptions::default());
    assert_eq!((p.matched, p.new, p.in_review, p.seen), (0, 1, 2, 1));
}

#[test]
fn rollback_puts_a_matched_entry_back_as_it_was() {
    let mut f = fx();
    let unmarked = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let was_cleared = f
        .book
        .entry(f.card, date("2026-11-03"))
        .payee("Streaming")
        .amount(m("-9.99"))
        .category(f.groceries)
        .cleared(Cleared::Cleared)
        .save()
        .unwrap()
        .id;
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    assert_eq!(cleared(&f, unmarked), Cleared::Cleared);
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let clock = *f.book.clock();
    let r = rollback(f.book.db_mut(), &clock, batch).unwrap();
    assert_eq!((r.transactions, r.entries, r.matched), (0, 1, 2));
    assert_eq!(cleared(&f, unmarked), Cleared::Unmarked);
    assert_eq!(cleared(&f, was_cleared), Cleared::Cleared);
    assert_eq!(f.book.balance(f.card).unwrap(), m("-52.16"));
    // Its rows match again.
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!(p.matched, 2);
    clean(&f.book);
}

// ---------------------------------------------------------------------------
// Reconcile from the file, the bank's amount, entries with no row (#107)
// ---------------------------------------------------------------------------

use kansha_core::import::bank::ReconcileOffer;

#[test]
fn the_import_offers_to_reconcile_with_the_files_balance_as_printed() {
    let mut f = fx();
    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    // LEDGERBAL −1234.56 owed: the statement shows 1234.56.
    assert_eq!(
        r.reconcile,
        vec![ReconcileOffer {
            account: f.card,
            statement_date: date("2026-11-06"),
            statement_balance: m("1234.56"),
            in_review: 3,
        }]
    );
    // Downloaded again, nothing new: still offered, its rows still in
    // review (#108).
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!(r.batch, None);
    assert_eq!(r.reconcile.len(), 1);
    assert_eq!(r.reconcile[0].in_review, 3);
}

#[test]
fn the_reconcile_offer_counts_rows_still_in_review_not_matched_ones() {
    let mut f = fx();
    typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!(r.reconcile[0].in_review, 2);
}

#[test]
fn a_file_with_no_balance_offers_no_reconcile() {
    let mut f = fx();
    let text = card_qfx("").replace(
        "<LEDGERBAL><BALAMT>-1234.56<DTASOF>20261106</LEDGERBAL>",
        "",
    );
    let clock = *f.book.clock();
    let r = file(&text)
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert!(r.reconcile.is_empty());
}

fn choose(f: &Fx, fitid: &str, choice: RowChoice) -> BankOptions {
    let key = preview(f, &card_qfx(""), &BankOptions::default()).statements[0]
        .key
        .clone();
    let mut o = BankOptions::default();
    o.rows.entry(key).or_default().insert(fitid.into(), choice);
    o
}

#[test]
fn a_near_match_can_take_the_banks_amount_and_rollback_puts_it_back() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.71");
    let o = choose(&f, "F1", RowChoice::Update(id));
    let p = preview(&f, &card_qfx(""), &o);
    let row = &p.statements[0].lines[0];
    assert_eq!(row.fate, RowFate::Matched);
    assert!(row.update);
    assert!(row.chosen);

    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &o, None)
        .unwrap();
    assert_eq!((r.added, r.matched, r.updated), (2, 1, 1));
    assert_eq!(cleared(&f, id), Cleared::Cleared);
    assert_eq!(f.book.balance(f.card).unwrap(), m("-42.17"));
    let t = f.book.txn(id).unwrap();
    assert_eq!(t.postings.len(), 2);
    assert!(
        t.postings
            .iter()
            .any(|p| p.target == Target::Category(f.groceries) && p.amount == m("42.17"))
    );
    clean(&f.book);

    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let r = rollback(f.book.db_mut(), &clock, batch).unwrap();
    assert_eq!(r.matched, 1);
    assert_eq!(f.book.balance(f.card).unwrap(), m("-42.71"));
    assert_eq!(cleared(&f, id), Cleared::Unmarked);
    clean(&f.book);
}

#[test]
fn an_amount_changed_again_since_is_left_on_rollback() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.71");
    let o = choose(&f, "F1", RowChoice::Update(id));
    let clock = *f.book.clock();
    file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &o, None)
        .unwrap();
    // Typed over by hand after the import.
    let mut e = kansha_core::ledger::Entry::from_txn(&f.book.txn(id).unwrap(), f.card).unwrap();
    e.amount = m("-50.00");
    e.lines[0].amount = m("-50.00");
    f.book
        .write(|tx| kansha_core::ledger::update_entry(tx, id, &e, false))
        .unwrap();
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    rollback(f.book.db_mut(), &clock, batch).unwrap();
    assert_eq!(f.book.balance(f.card).unwrap(), m("-50.00"));
}

#[test]
fn a_split_entry_never_takes_the_banks_amount() {
    let mut f = fx();
    let streaming = f.book.find_category("Streaming").unwrap().unwrap();
    let id = f
        .book
        .entry(f.card, date("2026-11-02"))
        .payee("Corner Grocery")
        .amount(m("-42.71"))
        .split(Target::Category(streaming), m("-10.00"))
        .category(f.groceries)
        .save()
        .unwrap()
        .id;
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    let near = &p.statements[0].lines[0].near;
    assert_eq!(near.len(), 1);
    assert!(near[0].split);
    let o = choose(&f, "F1", RowChoice::Update(id));
    let e = file(&card_qfx("")).preview(f.book.conn(), &o).unwrap_err();
    assert!(
        matches!(e, Error::Invalid(ref s) if s.contains("split")),
        "{e:?}"
    );
}

#[test]
fn entries_with_no_row_in_the_download_are_listed() {
    let mut f = fx();
    // Rows run 2026-11-02 to 2026-11-04.
    let matched = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let missing = typed(&mut f, "2026-11-03", "Gas Station", "30.00");
    let _later = typed(&mut f, "2026-11-20", "Bookshop", "12.00");
    let _done = f
        .book
        .entry(f.card, date("2026-11-04"))
        .payee("Cleared Before")
        .amount(m("-5.00"))
        .category(f.groceries)
        .cleared(Cleared::Cleared)
        .save()
        .unwrap()
        .id;
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    let s = &p.statements[0];
    assert_eq!(s.lines[0].txn.as_ref().map(|t| t.txn), Some(matched));
    let ids: Vec<TxnId> = s.unmatched.iter().map(|t| t.txn).collect();
    assert_eq!(ids, vec![missing]);
    assert_eq!(s.unmatched[0].amount, m("-30.00"));
}

// --- Payee renaming rules (#110) ---

fn add_rule(f: &mut Fx, kind: RuleMatch, pattern: &str, payee: &str) -> i64 {
    let payee = f.book.payee(payee).unwrap();
    f.book
        .write(|tx| {
            payee_rules_repo::insert(
                tx,
                &PayeeRuleFields {
                    kind,
                    pattern: pattern.into(),
                    payee,
                },
            )
        })
        .unwrap()
        .id
}

fn payees_of(f: &Fx) -> Vec<(String, Option<String>)> {
    let mut v: Vec<_> = pending(f)
        .into_iter()
        .map(|v| (v.payee, v.bank_name))
        .collect();
    v.sort();
    v
}

#[test]
fn a_rule_renames_a_row_as_it_arrives_and_the_banks_name_is_kept() {
    let mut f = fx();
    add_rule(&mut f, RuleMatch::Contains, "grocery", "Corner Grocery");
    add_rule(&mut f, RuleMatch::StartsWith, "STREAM", "Streamio");
    // An older rule wins over a later one that also matches.
    add_rule(&mut f, RuleMatch::Contains, "CORNER", "Not this one");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let s = |x: &str| x.to_string();
    assert_eq!(
        payees_of(&f),
        vec![
            (s("Corner Grocery"), Some(s("CORNER GROCERY"))),
            (s("Payment Thank You"), Some(s("Payment Thank You"))),
            (s("Streamio"), Some(s("STREAMING"))),
        ]
    );
    // The category stays blank: nothing is approved or suggested.
    assert!(pending(&f).iter().all(|v| !v.ready));
    assert!(
        pending(&f)
            .iter()
            .all(|v| v.category.as_ref().is_some_and(|c| c.given.is_empty()))
    );
    clean(&f.book);
}

#[test]
fn a_new_rule_leaves_rows_already_in_review_as_they_are() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    add_rule(&mut f, RuleMatch::Contains, "GROCERY", "Corner Grocery");
    // The same download again: its rows still wait, untouched.
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    assert!(payees_of(&f).iter().any(|(p, _)| p == "CORNER GROCERY"));
    // A new row is renamed.
    let extra = "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261105120000[0:GMT]<TRNAMT>-3.50\
<FITID>F4<NAME>CORNER GROCERY #22</STMTTRN>";
    import(&mut f, &card_qfx(extra), &BankOptions::default()).unwrap();
    let got = payees_of(&f);
    assert!(got.contains(&("Corner Grocery".into(), Some("CORNER GROCERY #22".into()))));
    assert!(got.contains(&("CORNER GROCERY".into(), Some("CORNER GROCERY".into()))));
}

#[test]
fn a_matched_row_is_not_renamed() {
    let mut f = fx();
    add_rule(&mut f, RuleMatch::Contains, "GROCERY", "Corner Grocery");
    typed(&mut f, "2026-11-02", "Grocer", "42.17");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    assert_eq!(pending(&f).len(), 2);
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let row = repo::of_batch(f.book.conn(), batch)
        .unwrap()
        .into_iter()
        .find(|e| e.bank_row.as_ref().is_some_and(|b| b.fitid == "F1"))
        .unwrap();
    assert_eq!(row.status, PendingStatus::Approved);
    assert_eq!(row.payee, "CORNER GROCERY");
}

#[test]
fn a_rule_is_offered_after_a_payee_edit_unless_one_already_gives_it() {
    let mut f = fx();
    let offer =
        |f: &Fx, bank: &str, payee: &str| payee_rules::offer(f.book.conn(), bank, payee).unwrap();
    let o = offer(&f, "COSTCO WHSE #1234", "Costco").unwrap();
    assert_eq!(
        (o.rule, o.kind, o.pattern.as_str()),
        (None, RuleMatch::Contains, "COSTCO WHSE")
    );
    // Unchanged (in any case), or empty: nothing to remember.
    assert_eq!(offer(&f, "COSTCO WHSE #1234", " costco whse #1234 "), None);
    assert_eq!(offer(&f, "COSTCO WHSE #1234", " "), None);
    let id = add_rule(&mut f, RuleMatch::Contains, "COSTCO", "Costco");
    assert_eq!(offer(&f, "COSTCO WHSE #0567", "costco"), None);
    // Another payee for a name a rule gives: change that rule.
    let o = offer(&f, "COSTCO GAS #0567", "Costco Gas").unwrap();
    assert_eq!(
        (o.rule, o.pattern.as_str(), o.payee.as_str()),
        (Some(id), "COSTCO", "Costco Gas")
    );
}

#[test]
fn a_payee_with_a_rule_is_in_use_and_a_merge_moves_the_rule() {
    use kansha_core::persistence::payees;
    let mut f = fx();
    let id = add_rule(&mut f, RuleMatch::Contains, "COSTCO", "Costco Wholesale");
    let src = f.book.payee("Costco Wholesale").unwrap();
    assert!(
        payees::unused(f.book.conn())
            .unwrap()
            .iter()
            .all(|p| p.id != src)
    );
    assert!(f.book.write(|tx| payees::delete(tx, src)).is_err());
    let dst = f.book.payee("Costco").unwrap();
    f.book.write(|tx| payees::merge(tx, src, dst)).unwrap();
    let r = payee_rules_repo::get(f.book.conn(), id).unwrap();
    assert_eq!(r.fields.payee, dst);
    // Same text and kind twice is refused, in any case; other kind is fine.
    let again = f.book.write(|tx| {
        payee_rules_repo::insert(
            tx,
            &PayeeRuleFields {
                kind: RuleMatch::Contains,
                pattern: " costco ".into(),
                payee: dst,
            },
        )
    });
    assert!(matches!(again, Err(Error::Invalid(_))), "{again:?}");
    add_rule(&mut f, RuleMatch::StartsWith, "COSTCO", "Costco");
    f.book.write(|tx| payee_rules_repo::delete(tx, id)).unwrap();
    assert!(payee_rules_repo::get(f.book.conn(), id).is_err());
    clean(&f.book);
}

// ---------------------------------------------------------------------------
// Rollback order and the rollback question (MIG-080, #113, #114)
// ---------------------------------------------------------------------------

#[test]
fn of_two_downloads_of_one_card_only_the_newer_can_be_rolled_back() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let extra = "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261105120000[0:GMT]<TRNAMT>-3.00\
                 <FITID>F4<NAME>KIOSK</STMTTRN>";
    import(&mut f, &card_qfx(extra), &BankOptions::default()).unwrap();
    let list = imports::list(f.book.conn()).unwrap();
    let (newer, older) = (list[0].clone(), list[1].clone());
    assert!(newer.can_roll_back);
    assert!(!older.can_roll_back);
    let n = older.blocked_by.unwrap();
    assert_eq!(
        (n.batch, n.account.as_deref()),
        (newer.id, Some("Sapphire"))
    );
    let clock = *f.book.clock();
    let err = rollback(f.book.db_mut(), &clock, older.id).unwrap_err();
    assert!(
        err.to_string().contains(
            "Roll back Activity.QFX (2026-11-10) first: it imported into Sapphire after this one."
        ),
        "{err}"
    );
    rollback(f.book.db_mut(), &clock, newer.id).unwrap();
    rollback(f.book.db_mut(), &clock, older.id).unwrap();
    assert!(pending(&f).is_empty());
}

#[test]
fn the_rollback_check_counts_approved_entries_changed_by_hand() {
    use kansha_core::import::rollback_check;
    use kansha_core::ledger::{self, PostingInput, TxnInput};
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    set_category(&mut f, &v[0], "Groceries");
    set_category(&mut f, &v[1], "Streaming");
    let (done, _) = f
        .book
        .write(|tx| review::approve(tx, &[v[0].id, v[1].id]))
        .unwrap();
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    assert_eq!(rollback_check(f.book.conn(), batch).unwrap().edited, 0);

    let card = f.card;
    // A cleared mark changed by hand is not an edit.
    f.book
        .write(|tx| ledger::set_cleared(tx, done.txns[1], card, Cleared::Unmarked, true))
        .unwrap();
    assert_eq!(rollback_check(f.book.conn(), batch).unwrap().edited, 0);
    // A split typed in the register is.
    let t = f.book.txn(done.txns[0]).unwrap();
    let streaming = f.book.find_category("Streaming").unwrap().unwrap();
    let input = TxnInput {
        date: t.date,
        payee: t.payee,
        check_num: t.check_num.clone(),
        memo: t.memo.clone(),
        notes: t.notes.clone(),
        postings: vec![
            PostingInput::new(Target::Account(card), m("-42.17")),
            PostingInput::new(Target::Category(f.groceries), m("40.00")),
            PostingInput::new(Target::Category(streaming), m("2.17")),
        ],
    };
    f.book
        .write(|tx| ledger::update(tx, done.txns[0], &input, true))
        .unwrap();
    let c = rollback_check(f.book.conn(), batch).unwrap();
    assert_eq!(c.edited, 1);
    assert_eq!(c.examples[0].txn, done.txns[0]);
    assert_eq!(c.examples[0].date, date("2026-11-02"));
    assert_eq!(c.examples[0].account, "Sapphire");
    assert!(!c.examples[0].payee.is_empty());
}

// ---------------------------------------------------------------------------
// A row rejected or deleted by mistake (#116)
// ---------------------------------------------------------------------------

#[test]
fn undo_after_reject_puts_the_entry_back_as_waiting() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    let (_, u) = f.book.write(|tx| review::reject(tx, &[v[1].id])).unwrap();
    let u = u.expect("reject offers undo");
    assert_eq!(u.label(), "Reject");
    assert_eq!(pending(&f).len(), 2);
    f.book
        .write(|tx| kansha_core::undo::apply(tx, &u, false))
        .unwrap();
    assert_eq!(pending(&f).len(), 3);
    assert_eq!(
        repo::get(f.book.conn(), v[1].id).unwrap().status,
        PendingStatus::Pending
    );
    // The next download treats it as waiting, not decided.
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    assert_eq!((p.new, p.in_review, p.seen), (0, 3, 0));
}

#[test]
fn a_row_whose_transaction_was_deleted_is_skipped_unless_added_again() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v = pending(&f);
    set_category(&mut f, &v[0], "groceries");
    let (done, _) = f.book.write(|tx| review::approve(tx, &[v[0].id])).unwrap();
    f.book
        .write(|tx| kansha_core::ledger::delete(tx, done.txns[0], true))
        .unwrap();
    // Skipped by default, and said why.
    let p = preview(&f, &card_qfx(""), &BankOptions::default());
    let row = &p.statements[0].lines[0];
    assert_eq!(row.fitid, "F1");
    assert_eq!(row.fate, RowFate::Deleted);
    assert_eq!((p.new, p.in_review, p.seen), (0, 2, 1));
    // Chosen: added to Review entries again, once.
    let again = choose(&f, "F1", RowChoice::Review);
    let p = preview(&f, &card_qfx(""), &again);
    let row = &p.statements[0].lines[0];
    assert_eq!(row.fate, RowFate::Review);
    assert!(row.deleted && row.chosen);
    assert_eq!(import(&mut f, &card_qfx(""), &again).unwrap(), 1);
    assert_eq!(pending(&f).len(), 3);
    // Not twice: it now waits in review.
    let p = preview(&f, &card_qfx(""), &again);
    assert_eq!((p.new, p.in_review, p.seen), (0, 3, 0));
    assert_eq!(import(&mut f, &card_qfx(""), &again).unwrap(), 0);
    assert_eq!(pending(&f).len(), 3);
    clean(&f.book);
}

// --- Rows recognized by date, amount and name, not FITID (#118) --------

/// One charge: day of November 2026, amount as spent, id, name.
fn charge(day: &str, amount: &str, fitid: &str, name: &str) -> String {
    format!(
        "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>202611{day}<TRNAMT>-{amount}<FITID>{fitid}<NAME>{name}</STMTTRN>"
    )
}

/// A card statement of these rows; `bank` as the QFX names it, empty as
/// an OFX that does not.
fn card_file(bank: &str, rows: &[String]) -> String {
    format!(
        "<OFX><SIGNONMSGSRSV1><SONRS>{bank}</SONRS></SIGNONMSGSRSV1><CREDITCARDMSGSRSV1>\
<CCSTMTTRNRS><CCSTMTRS><CCACCTFROM><ACCTID>123456789-5063</CCACCTFROM><BANKTRANLIST>{}\
</BANKTRANLIST></CCSTMTRS></CCSTMTTRNRS></CREDITCARDMSGSRSV1></OFX>",
        rows.concat()
    )
}

const BANK: &str = "<FI><ORG>B1<FID>10898</FI><INTU.BID>10898";

/// (new, matched, in review, seen, repeats)
fn counts(p: &kansha_core::import::bank::BankPreview) -> (i64, i64, i64, i64, i64) {
    (p.new, p.matched, p.in_review, p.seen, p.repeats)
}

#[test]
fn the_same_charges_with_other_ids_are_not_new() {
    let mut f = fx();
    typed(&mut f, "2026-11-04", "Grocer", "10.00");
    let short = card_file(
        BANK,
        &[
            charge("04", "10.00", "20261104000001", "GROCER"),
            charge("05", "20.00", "20261105000002", "BOOKS"),
            charge("06", "30.00", "20261106000003", "SHOES"),
        ],
    );
    assert_eq!(import(&mut f, &short, &BankOptions::default()).unwrap(), 2);
    let shoes = pending(&f)[1].id;
    f.book.write(|tx| review::reject(tx, &[shoes])).unwrap();
    // A longer download: every id moves on by one.
    let long = card_file(
        BANK,
        &[
            charge("02", "5.00", "20261102000001", "COFFEE"),
            charge("04", "10.00", "20261104000002", "GROCER"),
            charge("05", "20.00", "20261105000003", "BOOKS"),
            charge("06", "30.00", "20261106000004", "SHOES"),
        ],
    );
    let p = preview(&f, &long, &BankOptions::default());
    assert_eq!(counts(&p), (1, 0, 1, 2, 0));
    assert_eq!(import(&mut f, &long, &BankOptions::default()).unwrap(), 1);
    let p = preview(&f, &short, &BankOptions::default());
    assert_eq!(counts(&p), (0, 0, 1, 2, 0));
    clean(&f.book);
}

#[test]
fn an_ofx_is_the_same_card_as_the_qfx_however_each_names_the_bank() {
    let rows = [charge("05", "20.00", "A1", "BOOKS")];
    for (first, then) in [("", BANK), (BANK, "")] {
        let mut f = fx();
        import(&mut f, &card_file(first, &rows), &BankOptions::default()).unwrap();
        let p = preview(&f, &card_file(then, &rows), &BankOptions::default());
        assert_eq!(counts(&p), (0, 0, 1, 0, 0));
    }
    // A credit line sent as a bank statement: the OFX is known by its
    // BANKID, the QFX by its FID.
    let mut f = fx();
    let qfx = CREDITLINE.replace(
        "<OFX>",
        &format!("<OFX><SIGNONMSGSRSV1><SONRS>{BANK}</SONRS></SIGNONMSGSRSV1>"),
    );
    let mut o = BankOptions::default();
    for text in [CREDITLINE, qfx.as_str()] {
        let key = preview(&f, text, &o).statements[0].key.clone();
        o.accounts.insert(key, Some(f.card));
    }
    assert_eq!(o.accounts.len(), 2);
    assert_eq!(import(&mut f, CREDITLINE, &o).unwrap(), 1);
    assert_eq!(counts(&preview(&f, &qfx, &o)), (0, 0, 1, 0, 0));
}

#[test]
fn equal_charges_are_counted_one_handled_before_leaves_one_new() {
    let mut f = fx();
    let one = [charge("05", "2.50", "A1", "BUS FARE")];
    import(&mut f, &card_file(BANK, &one), &BankOptions::default()).unwrap();
    let id = pending(&f)[0].id;
    f.book.write(|tx| review::reject(tx, &[id])).unwrap();
    let two = [
        charge("05", "2.50", "B1", "BUS FARE"),
        charge("05", "2.50", "B2", "BUS FARE"),
    ];
    let text = card_file(BANK, &two);
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(counts(&p), (1, 0, 0, 1, 0));
    import(&mut f, &text, &BankOptions::default()).unwrap();
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(counts(&p), (0, 0, 1, 1, 0));
}

#[test]
fn an_id_used_before_does_not_hide_a_new_charge() {
    let mut f = fx();
    let a = [charge("05", "20.00", "20261105000001", "BOOKS")];
    import(&mut f, &card_file(BANK, &a), &BankOptions::default()).unwrap();
    let id = pending(&f)[0].id;
    f.book.write(|tx| review::reject(tx, &[id])).unwrap();
    let b = [
        charge("05", "7.00", "20261105000001", "KIOSK"),
        charge("05", "20.00", "20261105000002", "BOOKS"),
    ];
    let text = card_file(BANK, &b);
    assert_eq!(import(&mut f, &text, &BankOptions::default()).unwrap(), 1);
    assert_eq!(pending(&f)[0].payee, "KIOSK");
    // One id on two charges of one file: both arrive, told apart.
    let c = [
        charge("07", "1.00", "SAME", "ONE"),
        charge("07", "2.00", "SAME", "TWO"),
    ];
    let p = preview(&f, &card_file(BANK, &c), &BankOptions::default());
    assert_eq!(p.new, 2);
    let l = &p.statements[0].lines;
    assert_ne!(l[0].fitid, l[1].fitid);
}

#[test]
fn of_two_payees_with_one_date_and_amount_the_one_not_seen_is_new() {
    let mut f = fx();
    let a = [charge("05", "20.00", "A1", "BOOKS")];
    import(&mut f, &card_file(BANK, &a), &BankOptions::default()).unwrap();
    let id = pending(&f)[0].id;
    f.book.write(|tx| review::reject(tx, &[id])).unwrap();
    let both = [
        charge("05", "20.00", "B1", "SHOES"),
        charge("05", "20.00", "B2", "BOOKS"),
    ];
    let p = preview(&f, &card_file(BANK, &both), &BankOptions::default());
    let fates: Vec<RowFate> = p.statements[0].lines.iter().map(|l| l.fate).collect();
    assert_eq!(fates, [RowFate::Review, RowFate::Seen]);
    // Without the first, as when a bank leaves one out: still new.
    let p = preview(&f, &card_file(BANK, &both[..1]), &BankOptions::default());
    assert_eq!(counts(&p), (1, 0, 0, 0, 0));
}

#[test]
fn a_row_edited_in_review_is_still_recognized() {
    let mut f = fx();
    let text = card_file(BANK, &[charge("05", "20.00", "A1", "BOOKS")]);
    import(&mut f, &text, &BankOptions::default()).unwrap();
    let v = pending(&f)[0].clone();
    let edit = EntryEdit {
        date: date("2026-11-03"),
        payee: "Corner Books".into(),
        amount: m("21.00"),
        account: v.account.given.clone(),
        category: Some("Groceries".into()),
        memo: String::new(),
        splits: Vec::new(),
    };
    f.book.write(|tx| review::edit(tx, v.id, &edit)).unwrap();
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(counts(&p), (0, 0, 1, 0, 0));
}

#[test]
fn a_row_split_in_review_is_still_recognized() {
    let mut f = fx();
    let text = card_file(BANK, &[charge("05", "20.00", "A1", "BOOKS")]);
    import(&mut f, &text, &BankOptions::default()).unwrap();
    let v = pending(&f)[0].clone();
    let line = |amount: &str, category: &str| SplitEdit {
        amount: m(amount),
        category: category.into(),
        memo: String::new(),
    };
    let edit = EntryEdit {
        date: v.date,
        payee: v.payee.clone(),
        amount: v.amount,
        account: v.account.given.clone(),
        category: None,
        memo: String::new(),
        splits: vec![line("5.00", "Streaming"), line("15.00", "Groceries")],
    };
    let after = f.book.write(|tx| review::edit(tx, v.id, &edit)).unwrap();
    assert!(after.ready);
    // The same file again: the row still waits, once.
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(counts(&p), (0, 0, 1, 0, 0));

    let (done, _) = f.book.write(|tx| review::approve(tx, &[v.id])).unwrap();
    let t = f.book.txn(done.txns[0]).unwrap();
    assert_eq!(t.postings.len(), 3);
    let card = t.posting_for(f.card).unwrap();
    assert_eq!((card.amount, card.cleared), (m("-20.00"), Cleared::Cleared));
    clean(&f.book);
}

/// Put an entry in review as the old rule did: the row at `line` of
/// `from`'s file once more, under an id of its own.
fn repeat_in_review(f: &mut Fx, sha: char, day: &str, amount: i64, name: &str) {
    let clock = *f.book.clock();
    let new = imports::NewBatch {
        source_file: "again.QFX".into(),
        format: imports::ImportFormat::Qfx,
        sha256: Some(sha.to_string().repeat(64)),
        archive_path: None,
    };
    f.book
        .db_mut()
        .write_import(&clock, &new, |tx, batch| {
            let file = repo::insert_file(
                tx,
                &repo::NewEntryFile {
                    file_name: "again.QFX".into(),
                    sha256: sha.to_string().repeat(64),
                    sender: "again.QFX".into(),
                    source: repo::EntrySource::Ofx,
                    archive_path: None,
                    entry_count: 1,
                    import_batch_id: Some(batch),
                },
            )?;
            repo::insert(
                tx,
                file,
                &repo::NewPending {
                    line_no: 1,
                    uid: kansha_core::entries::format::new_id()?,
                    date: date(day),
                    payee: name.into(),
                    amount: Money::from_cents(amount),
                    account_name: "Sapphire".into(),
                    category_name: Some(String::new()),
                    memo: String::new(),
                    splits: Vec::new(),
                    check_num: String::new(),
                    bank_row: Some(repo::BankRow {
                        key: "10898|123456789-5063".into(),
                        fitid: format!("again-{sha}"),
                        name: Some(name.into()),
                    }),
                },
            )?;
            imports::commit(tx, batch)
        })
        .unwrap();
}

#[test]
fn repeats_left_waiting_by_the_old_rule_are_listed_and_removed() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-05", "Books", "20.00");
    let rows = [
        charge("03", "5.00", "A1", "COFFEE"),
        charge("05", "20.00", "A2", "BOOKS"),
    ];
    let text = card_file(BANK, &rows);
    import(&mut f, &text, &BankOptions::default()).unwrap();
    assert_eq!(cleared(&f, id), Cleared::Cleared);
    repeat_in_review(&mut f, 'a', "2026-11-05", 2000, "BOOKS");
    repeat_in_review(&mut f, 'b', "2026-11-03", 500, "COFFEE");
    assert_eq!(pending(&f).len(), 3);

    // The file's first day may be incomplete: nothing of it is removed.
    let p = preview(&f, &text, &BankOptions::default());
    assert_eq!(counts(&p), (0, 0, 1, 1, 1));
    let r = &p.statements[0].repeats[0];
    assert_eq!((r.payee.as_str(), r.amount), ("BOOKS", m("-20.00")));

    let clock = *f.book.clock();
    let r = file(&text)
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!((r.added, r.matched, r.removed), (0, 0, 1));
    let names: Vec<String> = pending(&f).into_iter().map(|e| e.payee).collect();
    assert_eq!(names, ["COFFEE", "COFFEE"]);
    // A file reaching back further takes the other.
    let long = card_file(
        BANK,
        &[&[charge("01", "9.00", "Z", "FUEL")], &rows[..]].concat(),
    );
    let p = preview(&f, &long, &BankOptions::default());
    assert_eq!(counts(&p), (1, 0, 1, 1, 1));
    import(&mut f, &long, &BankOptions::default()).unwrap();
    assert_eq!(pending(&f).len(), 2);
    assert_eq!(cleared(&f, id), Cleared::Cleared);
    clean(&f.book);
}

#[test]
fn two_real_equal_charges_of_one_file_are_not_repeats() {
    let mut f = fx();
    let two = [
        charge("01", "9.00", "Z", "FUEL"),
        charge("05", "2.50", "A1", "BUS FARE"),
        charge("05", "2.50", "A2", "BUS FARE"),
    ];
    import(&mut f, &card_file(BANK, &two), &BankOptions::default()).unwrap();
    // A later file gives only one of them: both stay.
    let p = preview(&f, &card_file(BANK, &two[..2]), &BankOptions::default());
    assert_eq!(counts(&p), (0, 0, 2, 0, 0));
}

#[test]
fn an_ofx_and_a_qfx_of_one_card_roll_back_newer_first() {
    let mut f = fx();
    let a = [charge("05", "20.00", "A1", "BOOKS")];
    import(&mut f, &card_file("", &a), &BankOptions::default()).unwrap();
    let b = [charge("06", "7.00", "A2", "KIOSK")];
    import(&mut f, &card_file(BANK, &b), &BankOptions::default()).unwrap();
    let list = imports::list(f.book.conn()).unwrap();
    assert!(list[0].can_roll_back && !list[1].can_roll_back);
}

// The download beside the register in Reconcile (RCN-090).

fn begin(f: &mut Fx, day: &str) -> reconcile::Session {
    let input = StartInput {
        account: f.card,
        statement_date: date(day),
        statement_balance: m("0.00"),
        interest: None,
        service_charge: None,
    };
    let rec = f.book.write(|tx| reconcile::start(tx, &input)).unwrap();
    reconcile::session(f.book.conn(), rec.id).unwrap()
}

/// (bank date and amount, whether an item is there, state) per line.
fn lines(s: &reconcile::Session) -> Vec<(String, bool, &'static str)> {
    s.download
        .as_ref()
        .unwrap()
        .rows
        .iter()
        .map(|r| {
            let bank = r
                .bank
                .as_ref()
                .map_or(String::new(), |b| format!("{} {}", b.date, b.amount));
            (bank, r.txn_id.is_some(), r.state.as_str())
        })
        .collect()
}

fn checked(s: &reconcile::Session) -> Vec<TxnId> {
    let mut v: Vec<TxnId> = s
        .payments
        .iter()
        .chain(&s.deposits)
        .filter(|i| i.checked)
        .map(|i| i.txn_id)
        .collect();
    v.sort_unstable();
    v
}

fn set_cleared(f: &mut Fx, id: TxnId, to: Cleared) {
    let card = f.card;
    f.book
        .write(|tx| kansha_core::ledger::set_cleared(tx, id, card, to, true))
        .unwrap();
}

#[test]
fn with_no_download_reconcile_has_no_comparison() {
    let mut f = fx();
    typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    assert_eq!(begin(&mut f, "2026-11-30").download, None);
}

/// covers: RCN-090
#[test]
fn a_session_pairs_the_download_with_the_register() {
    let mut f = fx();
    let grocer = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    // STREAMING waits in review, the payment is rejected, and two typed
    // entries are not the bank's: one just before its first row.
    let v = pending(&f);
    f.book.write(|tx| review::reject(tx, &[v[1].id])).unwrap();
    let early = typed(&mut f, "2026-10-30", "Mistyped", "12.34");
    let late = typed(&mut f, "2026-11-20", "Bakery", "3.00");
    // Its mark was lost: starting checks it again.
    set_cleared(&mut f, grocer, Cleared::Unmarked);

    let s = begin(&mut f, "2026-11-30");
    let row = |bank: &str, item, state| (bank.to_string(), item, state);
    assert_eq!(
        lines(&s),
        [
            row("", true, "not_in_download"),
            // Statement sign: a card's charge is positive.
            row("2026-11-02 42.17", true, "matched"),
            row("2026-11-03 9.99", false, "in_review"),
            row("2026-11-04 -250.00", false, "rejected"),
            row("", true, "not_covered"),
        ]
    );
    let d = s.download.as_ref().unwrap();
    assert_eq!(d.rows[0].txn_id, Some(early));
    assert_eq!(d.rows[4].txn_id, Some(late));
    assert_eq!(d.rows[1].bank.as_ref().unwrap().name, "CORNER GROCERY");
    assert_eq!((d.first, d.last), (date("2026-11-02"), date("2026-11-04")));
    assert!(d.ends_early);
    assert_eq!(checked(&s), [grocer]);
    clean(&f.book);
}

#[test]
fn a_row_whose_transaction_is_gone_or_void_is_only_the_banks() {
    let mut f = fx();
    let gone = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let void = typed(&mut f, "2026-11-03", "Streaming", "9.99");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    f.book
        .write(|tx| kansha_core::ledger::delete(tx, gone, true))
        .unwrap();
    f.book
        .write(|tx| kansha_core::ledger::void(tx, void, true))
        .unwrap();
    let s = begin(&mut f, "2026-11-03");
    // The payment of 11/04 is after the statement.
    let states: Vec<_> = lines(&s).into_iter().map(|l| (l.1, l.2)).collect();
    assert_eq!(states, [(false, "deleted"), (false, "voided")]);
    assert!(!s.download.unwrap().ends_early);
}

#[test]
fn differing_amounts_and_later_postings_are_not_checked_at_the_start() {
    let mut f = fx();
    let grocer = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let streaming = typed(&mut f, "2026-11-02", "Streaming", "9.99");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    // The amount is changed after the match.
    let (card, groceries) = (f.card, f.groceries);
    f.book
        .write(|tx| {
            let input = kansha_core::ledger::Entry::new(card, date("2026-11-02"), m("-40.00"))
                .line(Target::Category(groceries), m("-40.00"))
                .to_input()?;
            kansha_core::ledger::update(tx, grocer, &input, true)
        })
        .unwrap();
    for id in [grocer, streaming] {
        set_cleared(&mut f, id, Cleared::Unmarked);
    }
    let s = begin(&mut f, "2026-11-02");
    let states: Vec<_> = lines(&s).into_iter().map(|l| (l.1, l.2)).collect();
    assert_eq!(states, [(true, "amount_differs"), (true, "posted_after")]);
    assert_eq!(checked(&s), []);
}

#[test]
fn an_earlier_statements_rows_are_settled() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let v: Vec<_> = pending(&f).iter().map(|e| e.id).collect();
    f.book.write(|tx| review::reject(tx, &v)).unwrap();
    reconcile_it(&mut f, id);
    let later =
        "<STMTTRN><TRNTYPE>DEBIT<DTPOSTED>20261205<TRNAMT>-5.00<FITID>G1<NAME>KIOSK</STMTTRN>";
    import(
        &mut f,
        &card_file(BANK, &[later.to_string()]),
        &BankOptions::default(),
    )
    .unwrap();
    let s = begin(&mut f, "2026-12-05");
    assert_eq!(
        lines(&s),
        [("2026-12-05 5.00".to_string(), false, "in_review")]
    );
}

#[test]
fn a_gap_after_the_last_statement_is_told() {
    let mut f = fx();
    let id = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let input = StartInput {
        account: f.card,
        statement_date: date("2026-11-02"),
        statement_balance: m("42.17"),
        interest: None,
        service_charge: None,
    };
    let rec = f.book.write(|tx| reconcile::start(tx, &input)).unwrap();
    f.book
        .write(|tx| reconcile::set_checked(tx, rec.id, &[id], true))
        .unwrap();
    f.book.write(|tx| reconcile::finish(tx, rec.id)).unwrap();
    import(
        &mut f,
        &card_file(BANK, &[charge("06", "7.00", "A2", "KIOSK")]),
        &BankOptions::default(),
    )
    .unwrap();
    let d = begin(&mut f, "2026-11-06").download.unwrap();
    assert_eq!(d.starts_after, Some(date("2026-11-02")));
    assert!(!d.ends_early);
}

#[test]
fn importing_again_restores_a_lost_cleared_mark_only() {
    let mut f = fx();
    let lost = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    let done = typed(&mut f, "2026-11-03", "Streaming", "9.99");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    // One is reconciled, the other's mark taken off.
    let input = StartInput {
        account: f.card,
        statement_date: date("2026-11-03"),
        statement_balance: m("9.99"),
        interest: None,
        service_charge: None,
    };
    let rec = f.book.write(|tx| reconcile::start(tx, &input)).unwrap();
    f.book
        .write(|tx| reconcile::set_checked(tx, rec.id, &[lost], false))
        .unwrap();
    f.book.write(|tx| reconcile::finish(tx, rec.id)).unwrap();
    assert_eq!(cleared(&f, lost), Cleared::Unmarked);
    let clock = *f.book.clock();
    let r = file(&card_qfx(""))
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!((r.batch, r.restored), (None, 1));
    assert_eq!(cleared(&f, lost), Cleared::Cleared);
    assert_eq!(cleared(&f, done), Cleared::Reconciled);

    // Also when the file brings something new.
    set_cleared(&mut f, lost, Cleared::Unmarked);
    let more = card_qfx(&charge("05", "1.00", "F4", "KIOSK"));
    let r = file(&more)
        .run(f.book.db_mut(), &clock, &BankOptions::default(), None)
        .unwrap();
    assert_eq!((r.added, r.restored), (1, 1));
    assert_eq!(cleared(&f, lost), Cleared::Cleared);
}

#[test]
fn a_transaction_dated_later_or_moved_away_is_told() {
    let mut f = fx();
    let moved = typed(&mut f, "2026-11-02", "Corner Grocery", "42.17");
    typed(&mut f, "2026-11-05", "Streaming", "9.99");
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let (chk, groceries) = (f.chk, f.groceries);
    f.book
        .write(|tx| {
            let input = kansha_core::ledger::Entry::new(chk, date("2026-11-02"), m("-42.17"))
                .line(Target::Category(groceries), m("-42.17"))
                .to_input()?;
            kansha_core::ledger::update(tx, moved, &input, true)
        })
        .unwrap();
    let s = begin(&mut f, "2026-11-03");
    let states: Vec<_> = lines(&s).into_iter().map(|l| (l.1, l.2)).collect();
    assert_eq!(states, [(false, "moved"), (false, "dated_after")]);
}

#[test]
fn an_undone_delete_is_still_the_imports() {
    let mut f = fx();
    import(&mut f, &card_qfx(""), &BankOptions::default()).unwrap();
    let batch = imports::list(f.book.conn()).unwrap()[0].id;
    let v = pending(&f)[0].clone();
    set_category(&mut f, &v, "Groceries");
    f.book.write(|tx| review::approve(tx, &[v.id])).unwrap();
    let linked = |f: &Fx| -> Option<i64> {
        f.book
            .conn()
            .query_row(
                "SELECT txn_id FROM pending_entry WHERE id = ?1",
                [v.id],
                |r| r.get(0),
            )
            .unwrap()
    };
    let id = kansha_core::ledger::TxnId(linked(&f).unwrap());
    // An investment download's row is linked the same way.
    f.book
        .conn()
        .execute(
            "INSERT INTO import_fitid (ofx_key, fitid, import_batch_id, txn_id)
             VALUES ('B|1', 'X', ?1, ?2)",
            [batch, id.0],
        )
        .unwrap();
    let u = f
        .book
        .write(|tx| {
            let before = kansha_core::undo::before(tx.conn(), Some(id))?;
            kansha_core::ledger::delete(tx, id, false)?;
            kansha_core::undo::after(tx.conn(), id, before, "Delete")
        })
        .unwrap()
        .unwrap();
    assert_eq!(linked(&f), None);
    f.book
        .write(|tx| kansha_core::undo::apply(tx, &u, true))
        .unwrap();
    assert_eq!(linked(&f), Some(id.0));
    let fitid: Option<i64> = f
        .book
        .conn()
        .query_row(
            "SELECT txn_id FROM import_fitid WHERE fitid = 'X'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(fitid, Some(id.0));
    let clock = *f.book.clock();
    let out = kansha_core::import::rollback(f.book.db_mut(), &clock, batch).unwrap();
    assert_eq!(out.transactions, 1);
    clean(&f.book);
}
