//! Register queries, account balances, payee QuickFill, audit view, and
//! the NFR-040 timing check (REG-010, REG-020, REG-040, REG-050, REG-060,
//! REG-070, PAY-020, AUD-020, NFR-040).

use std::time::Instant;

use kansha_core::accounts::AccountId;
use kansha_core::audit;
use kansha_core::categories::{CategoryKind, PayeeFields};
use kansha_core::invest::{InvAction, InvInput};
use kansha_core::ledger::{
    self, Cleared, Counterpart, RegisterQuery, RegisterSort, SearchQuery, Target,
};
use kansha_core::persistence::audit::AuditEntity;
use kansha_core::persistence::payees;
use kansha_core::sample::{SampleSpec, generate};
use kansha_core::testkit::Book;
use kansha_core::{Db, FixedClock, Money, Origin};

use crate::fixture::date;

fn m(s: &str) -> Money {
    s.parse().unwrap()
}

/// Checking with a few transactions:
///   01-01 opening 1000.00
///   01-05 Costco  -100.00  Food:Groceries  #1001  tag Trip
///   01-10 Cafe     -12.00  Food:Dining     memo "team lunch"
///   02-01 Costco  -250.00  split Food:Groceries -200 / Household -50, line memo "towels"
///   02-15 -300.00 transfer to Savings, cleared
///   07-04 Cafe     -20.00  Food:Dining (future; today is 06-30)
struct Fixture {
    book: Book,
    chk: AccountId,
    sav: AccountId,
}

fn fixture() -> Fixture {
    let mut book = Book::new(date("2026-06-30")).unwrap();
    let chk = book
        .account("Checking", kansha_core::accounts::AccountType::Checking)
        .unwrap();
    let sav = book
        .account("Savings", kansha_core::accounts::AccountType::Savings)
        .unwrap();
    book.opening_balance(chk, date("2026-01-01"), m("1000.00"))
        .unwrap();
    let groceries = book
        .category("Food:Groceries", CategoryKind::Expense)
        .unwrap();
    let dining = book.category("Food:Dining", CategoryKind::Expense).unwrap();
    let household = book.category("Household", CategoryKind::Expense).unwrap();
    let trip = book.tag("Trip").unwrap();
    book.entry(chk, date("2026-01-05"))
        .payee("Costco")
        .check_num("1001")
        .amount(m("-100.00"))
        .tag(trip)
        .category(groceries)
        .save()
        .unwrap();
    book.entry(chk, date("2026-01-10"))
        .payee("Cafe")
        .memo("team lunch")
        .amount(m("-12.00"))
        .category(dining)
        .save()
        .unwrap();
    let mut towels = kansha_core::ledger::EntryLine::new(Target::Category(household), m("-50.00"));
    towels.memo = "towels".into();
    book.entry(chk, date("2026-02-01"))
        .payee("Costco")
        .amount(m("-250.00"))
        .split(Target::Category(groceries), m("-200.00"))
        .line(towels)
        .save()
        .unwrap();
    book.entry(chk, date("2026-02-15"))
        .amount(m("-300.00"))
        .cleared(Cleared::Cleared)
        .transfer(sav)
        .save()
        .unwrap();
    book.entry(chk, date("2026-07-04"))
        .payee("Cafe")
        .amount(m("-20.00"))
        .category(dining)
        .save()
        .unwrap();
    Fixture { book, chk, sav }
}

fn query(f: &Fixture, edit: impl FnOnce(&mut RegisterQuery)) -> kansha_core::ledger::RegisterPage {
    let mut q = RegisterQuery::new(f.chk);
    edit(&mut q);
    ledger::register_query(f.book.conn(), &q, date("2026-06-30")).unwrap()
}

fn dates(p: &kansha_core::ledger::RegisterPage) -> Vec<String> {
    p.rows.iter().map(|r| r.date.to_string()).collect()
}

#[test]
fn rows_carry_names_categories_and_future_marks() {
    let f = fixture();
    let p = query(&f, |_| {});
    assert_eq!(p.total, 6);
    assert_eq!(p.today, date("2026-06-30"));
    let cats: Vec<&str> = p.rows.iter().map(|r| r.category.as_str()).collect();
    assert_eq!(
        cats,
        vec![
            "Opening Balance",
            "Food:Groceries",
            "Food:Dining",
            "--Split--",
            "[Savings]",
            "Food:Dining"
        ]
    );
    assert_eq!(p.rows[1].payee_name, "Costco");
    assert_eq!(p.rows[1].check_num, "1001");
    assert_eq!(p.rows[4].payee_name, "");
    assert_eq!(p.rows[4].counterpart, Counterpart::Transfer(f.sav));
    assert_eq!(p.rows[3].counterpart, Counterpart::Split);
    let future: Vec<bool> = p.rows.iter().map(|r| r.future).collect();
    assert_eq!(future, vec![false, false, false, false, false, true]);
    assert_eq!(p.rows.last().unwrap().balance, m("318.00"));
}

#[test]
fn filters_narrow_rows_but_not_the_running_balance() {
    let f = fixture();
    let all = query(&f, |_| {});
    let balance_on = |d: &str| all.rows.iter().find(|r| r.date == date(d)).unwrap().balance;

    let p = query(&f, |q| {
        q.date_from = Some(date("2026-01-10"));
        q.date_to = Some(date("2026-02-01"));
    });
    assert_eq!(dates(&p), vec!["2026-01-10", "2026-02-01"]);
    assert_eq!(p.total, 2);
    assert_eq!(p.rows[0].balance, balance_on("2026-01-10"));
    assert_eq!(p.rows[0].balance, m("888.00"));

    let cafe = payees::find_by_name(f.book.conn(), "Cafe")
        .unwrap()
        .unwrap()
        .id;
    let p = query(&f, |q| q.payee = Some(cafe));
    assert_eq!(dates(&p), vec!["2026-01-10", "2026-07-04"]);

    // Category filter includes subcategories and any split line.
    let food = f.book.find_category("Food").unwrap().unwrap();
    let p = query(&f, |q| q.category = Some(food));
    assert_eq!(p.total, 4);
    let household = f.book.find_category("Household").unwrap().unwrap();
    let p = query(&f, |q| q.category = Some(household));
    assert_eq!(dates(&p), vec!["2026-02-01"]);

    let trip = f.book.clone_tag("Trip");
    let p = query(&f, |q| q.tag = Some(trip));
    assert_eq!(dates(&p), vec!["2026-01-05"]);
    // The Tag column shows the tag names; untagged rows are empty.
    assert_eq!(p.rows[0].tags, "Trip");
    let all = query(&f, |_| {});
    assert_eq!(
        all.rows.iter().filter(|r| r.tags.is_empty()).count(),
        all.total as usize - 1
    );

    let p = query(&f, |q| q.cleared = Some(Cleared::Cleared));
    assert_eq!(dates(&p), vec!["2026-02-15"]);
    assert_eq!(p.rows[0].balance, m("338.00"));
}

#[test]
fn text_search_covers_payee_memo_check_line_memo_and_category() {
    let f = fixture();
    let found = |text: &str| dates(&query(&f, |q| q.text = Some(text.into())));
    assert_eq!(found("COSTCO"), vec!["2026-01-05", "2026-02-01"]);
    assert_eq!(found("team"), vec!["2026-01-10"]);
    assert_eq!(found("1001"), vec!["2026-01-05"]);
    assert_eq!(found("towels"), vec!["2026-02-01"]);
    assert_eq!(found("household"), vec!["2026-02-01"]); // a split line's category
    assert_eq!(found("savings"), vec!["2026-02-15"]); // transfer target
    assert_eq!(found("dining"), vec!["2026-01-10", "2026-07-04"]);
    assert_eq!(found("100%_"), Vec::<String>::new()); // no wildcard meaning
    assert_eq!(found("  ").len(), 6); // blank means no filter
}

fn search(f: &Fixture, text: &str, account: Option<AccountId>) -> kansha_core::ledger::SearchPage {
    let q = SearchQuery {
        text: text.into(),
        account,
        limit: 100,
    };
    ledger::search(f.book.conn(), &q).unwrap()
}

#[test]
fn search_finds_text_and_amounts_across_accounts_newest_first() {
    let f = fixture();

    // Payee, in any account: both Cafe entries, newest first.
    let p = search(&f, "cafe", None);
    assert_eq!(p.total, 2);
    assert_eq!(
        p.rows
            .iter()
            .map(|r| r.date.to_string())
            .collect::<Vec<_>>(),
        ["2026-07-04", "2026-01-10"]
    );
    assert!(
        p.rows
            .iter()
            .all(|r| r.account == f.chk && r.payee_name == "Cafe")
    );
    assert_eq!(p.rows[1].category, "Food:Dining");

    // Memo, line memo, check number, and category.
    assert_eq!(search(&f, "team lunch", None).total, 1);
    assert_eq!(search(&f, "towels", None).total, 1);
    assert_eq!(search(&f, "1001", None).total, 1); // check number (not an amount here)
    assert_eq!(search(&f, "groceries", None).total, 2); // the plain and the split one
    assert_eq!(search(&f, "  COSTCO ", None).total, 2);

    // An amount, with or without commas, dollar sign, or sign, matches any
    // line of the transaction and either direction.
    assert_eq!(
        search(&f, "250.00", None).rows[0].date.to_string(),
        "2026-02-01"
    );
    assert_eq!(search(&f, "$250", None).total, 1);
    assert_eq!(search(&f, "-250.00", None).total, 1);
    assert_eq!(search(&f, "200", None).total, 1); // a split line's amount
    assert_eq!(search(&f, "1,000", None).total, 1); // the opening balance

    // A transfer matches once in each account it touches, with that
    // account's own posting.
    let p = search(&f, "300.00", None);
    assert_eq!(p.total, 2);
    let mut got: Vec<(AccountId, String)> = p
        .rows
        .iter()
        .map(|r| (r.account, r.amount.to_string()))
        .collect();
    got.sort();
    let mut want = vec![
        (f.chk, "-300.00".to_string()),
        (f.sav, "300.00".to_string()),
    ];
    want.sort();
    assert_eq!(got, want);
    // ... and is found by the other account's name.
    assert!(
        search(&f, "savings", None)
            .rows
            .iter()
            .any(|r| r.account == f.chk)
    );

    // Limited to one account.
    let p = search(&f, "300.00", Some(f.sav));
    assert_eq!(p.total, 1);
    assert_eq!(p.rows[0].account, f.sav);
    assert_eq!(search(&f, "cafe", Some(f.sav)).total, 0);
}

/// A split's matching lines come with its hit, as the split panel shows
/// them: index, category, memo, and the line's amount (#82).
#[test]
fn search_lists_the_split_lines_that_match() {
    let f = fixture();
    let lines = |text: &str| {
        search(&f, text, None)
            .rows
            .into_iter()
            .map(|r| {
                let l: Vec<_> = r
                    .lines
                    .iter()
                    .map(|l| {
                        (
                            l.index,
                            l.category.clone(),
                            l.memo.clone(),
                            l.amount.to_string(),
                        )
                    })
                    .collect();
                (r.date.to_string(), l)
            })
            .collect::<Vec<_>>()
    };
    let towels = (
        1,
        "Household".to_string(),
        "towels".to_string(),
        "-50.00".to_string(),
    );
    // Line memo, line category, line amount.
    assert_eq!(
        lines("TOWELS"),
        vec![("2026-02-01".into(), vec![towels.clone()])]
    );
    assert_eq!(
        lines("househ"),
        vec![("2026-02-01".into(), vec![towels.clone()])]
    );
    assert_eq!(
        lines("200"),
        vec![(
            "2026-02-01".into(),
            vec![(0, "Food:Groceries".into(), String::new(), "-200.00".into())]
        )]
    );
    // A match on the transaction itself lists no line; nor does a
    // transaction that isn't split.
    let costco = lines("costco");
    assert_eq!(costco.len(), 2);
    assert!(costco.iter().all(|(_, l)| l.is_empty()));
    let groceries = lines("groceries");
    assert_eq!(groceries[0].1.len(), 1);
    assert_eq!(groceries[1], ("2026-01-05".into(), vec![]));
}

/// What the search matches besides the above: notes, part of a category
/// path, `[Account]` and `--Split--` as the Category column shows them,
/// and an amount in a scoped search; the total past the limit.
#[test]
fn search_matches_notes_paths_brackets_and_split() {
    let mut f = fixture();
    let food = f.book.find_category("Food:Dining").unwrap().unwrap();
    let mut entry = f
        .book
        .entry(f.sav, date("2026-03-01"))
        .payee("Bakery")
        .amount(m("-7.25"))
        .category(food)
        .build()
        .unwrap();
    entry.notes = "zz-birthday".into();
    f.book.write(|tx| ledger::create_entry(tx, &entry)).unwrap();

    assert_eq!(search(&f, "BIRTHDAY", None).total, 1);
    assert_eq!(search(&f, "od:din", None).total, 3); // inside the path
    assert_eq!(search(&f, "[savings]", None).total, 1); // chk's transfer row
    assert_eq!(search(&f, "[checking", None).total, 1); // sav's transfer row
    assert_eq!(search(&f, "--split--", None).total, 1);
    assert_eq!(search(&f, "split", None).total, 1);
    assert_eq!(search(&f, "it-", None).total, 1); // part of --Split--
    assert_eq!(search(&f, "$7.25", Some(f.sav)).total, 1);
    assert_eq!(search(&f, "7.25", Some(f.chk)).total, 0);
    assert_eq!(search(&f, "zz-nothing", None).total, 0);
    let q = SearchQuery {
        text: "food".into(),
        account: None,
        limit: 2,
    };
    let p = ledger::search(f.book.conn(), &q).unwrap();
    assert_eq!((p.rows.len(), p.total), (2, 5));
}

#[test]
fn search_blank_finds_nothing_and_limit_caps_rows_not_the_count() {
    let f = fixture();
    assert_eq!(search(&f, "", None).total, 0);
    assert_eq!(search(&f, "   ", None).rows.len(), 0);
    let q = SearchQuery {
        text: "cafe".into(),
        account: None,
        limit: 1,
    };
    let p = ledger::search(f.book.conn(), &q).unwrap();
    assert_eq!(p.rows.len(), 1);
    assert_eq!(p.total, 2);
    assert_eq!(p.rows[0].date.to_string(), "2026-07-04");
    // Text that is not a number never matches an amount, and vice versa.
    assert_eq!(search(&f, "12.5x", None).total, 0);
}

#[test]
fn search_finds_an_investment_transaction_once_per_account() {
    let mut book = Book::new(date("2026-06-30")).unwrap();
    let brk = book
        .account("Brokerage", kansha_core::accounts::AccountType::Brokerage)
        .unwrap();
    let vti = book
        .security("Total", "VTI", kansha_core::securities::SecurityType::Etf)
        .unwrap();
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(brk, InvAction::CashIn, date("2026-01-02"));
    cash.amount = Some(m("1000.00"));
    cash.counterpart = Some(Target::Category(opening));
    book.invest(&cash).unwrap();
    // A buy has a cash posting and a holding posting in the same account.
    let mut buy = InvInput::new(brk, InvAction::Buy, date("2026-01-10"));
    buy.security = Some(vti);
    buy.quantity = Some("1".parse().unwrap());
    buy.amount = Some(m("123.45"));
    buy.memo = "zzbuy".into();
    book.invest(&buy).unwrap();
    // A reinvested dividend has only a holding posting.
    let mut reinvest = InvInput::new(brk, InvAction::ReinvestDividend, date("2026-03-31"));
    reinvest.security = Some(vti);
    reinvest.quantity = Some("0.1".parse().unwrap());
    reinvest.amount = Some(m("12.00"));
    reinvest.memo = "zzreinvest".into();
    book.invest(&reinvest).unwrap();

    let find = |text: &str| {
        ledger::search(
            book.conn(),
            &SearchQuery {
                text: text.into(),
                account: None,
                limit: 100,
            },
        )
        .unwrap()
    };
    // The buy shows its cash posting, once.
    let p = find("zzbuy");
    assert_eq!(p.total, 1);
    assert_eq!(p.rows.len(), 1);
    assert_eq!((p.rows[0].account, p.rows[0].amount), (brk, m("-123.45")));
    assert_eq!(find("123.45").total, 1);
    // With no cash posting, the holding's shows instead.
    let p = find("zzreinvest");
    assert_eq!(p.total, 1);
    assert_eq!((p.rows[0].account, p.rows[0].amount), (brk, m("12.00")));
}

#[test]
fn sorting_and_paging() {
    let f = fixture();
    let p = query(&f, |q| {
        q.sort = RegisterSort::Amount;
    });
    let amounts: Vec<String> = p.rows.iter().map(|r| r.amount.to_string()).collect();
    assert_eq!(
        amounts,
        vec![
            "-300.00", "-250.00", "-100.00", "-20.00", "-12.00", "1000.00"
        ]
    );

    let p = query(&f, |q| {
        q.sort = RegisterSort::Date;
        q.descending = true;
    });
    assert_eq!(p.rows[0].date, date("2026-07-04"));
    assert_eq!(p.rows[5].date, date("2026-01-01"));

    let p = query(&f, |q| {
        q.sort = RegisterSort::Payee;
    });
    let payees_in_order: Vec<&str> = p.rows.iter().map(|r| r.payee_name.as_str()).collect();
    assert_eq!(
        payees_in_order,
        vec!["", "", "Cafe", "Cafe", "Costco", "Costco"]
    );

    let p = query(&f, |q| {
        q.sort = RegisterSort::Category;
        q.descending = true;
    });
    assert_eq!(p.rows[0].category, "Opening Balance");

    let p = query(&f, |q| {
        q.limit = Some(2);
        q.offset = 3;
    });
    assert_eq!(p.total, 6);
    assert_eq!(dates(&p), vec!["2026-02-01", "2026-02-15"]);
    let p = query(&f, |q| {
        q.limit = Some(10);
        q.offset = 5;
    });
    assert_eq!(p.rows.len(), 1);
    let p = query(&f, |q| q.offset = 99);
    assert!(p.rows.is_empty());
    assert_eq!(p.total, 6);
    // The total counts the filtered rows, paged or not, past the end too.
    let p = query(&f, |q| q.text = Some("costco".into()));
    assert_eq!((p.rows.len(), p.total), (2, 2));
    let p = query(&f, |q| {
        q.text = Some("costco".into());
        q.limit = Some(1);
        q.offset = 1;
    });
    assert_eq!((p.rows.len(), p.total), (1, 2));
    let p = query(&f, |q| {
        q.text = Some("costco".into());
        q.limit = Some(1);
        q.offset = 5;
    });
    assert_eq!((p.rows.len(), p.total), (0, 2));
    let p = query(&f, |q| q.limit = Some(0));
    assert_eq!((p.rows.len(), p.total), (0, 6));

    // The balance column stays the true running balance when sorted.
    let p = query(&f, |q| {
        q.sort = RegisterSort::Balance;
        q.descending = true;
    });
    assert_eq!(p.rows[0].balance, m("1000.00"));
}

#[test]
fn account_balances_current_and_ending() {
    let f = fixture();
    let b = ledger::account_balances(f.book.conn(), date("2026-06-30")).unwrap();
    let chk = b.iter().find(|x| x.account == f.chk).unwrap();
    assert_eq!((chk.current, chk.ending), (m("338.00"), m("318.00")));
    let sav = b.iter().find(|x| x.account == f.sav).unwrap();
    assert_eq!((sav.current, sav.ending), (m("300.00"), m("300.00")));

    let mut book = Book::new(date("2026-06-30")).unwrap();
    let empty = book
        .account("Empty", kansha_core::accounts::AccountType::Cash)
        .unwrap();
    let b = ledger::account_balances(book.conn(), date("2026-06-30")).unwrap();
    assert_eq!(b.len(), 1);
    assert_eq!((b[0].account, b[0].current), (empty, Money::ZERO));
}

#[test]
fn payee_search_by_prefix_ignoring_case() {
    let f = fixture();
    let conn = f.book.conn();
    let names = |prefix: &str| -> Vec<String> {
        payees::search(conn, prefix, 10, None)
            .unwrap()
            .into_iter()
            .map(|p| p.fields.name)
            .collect()
    };
    assert_eq!(names("c"), vec!["Cafe", "Costco"]);
    assert_eq!(names("CO"), vec!["Costco"]);
    assert_eq!(names("x"), Vec::<String>::new());
    assert_eq!(names("").len(), 2);
    assert_eq!(payees::search(conn, "c", 1, None).unwrap().len(), 1);
    assert_eq!(names("100%"), Vec::<String>::new()); // no wildcard meaning
}

/// REG-120 (#77): completion offers payees used or added since the
/// cutoff, and any payee with a schedule however old.
#[test]
fn payee_search_offers_only_recent_or_scheduled_payees() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    f.book
        .entry(f.chk, date("2027-03-01"))
        .payee("Aldi")
        .amount(m("-55.00"))
        .category(groceries)
        .save()
        .unwrap();
    let names = |f: &Fixture, since: Option<&str>| -> Vec<String> {
        payees::search(f.book.conn(), "", 10, since.map(date))
            .unwrap()
            .into_iter()
            .map(|p| p.fields.name)
            .collect()
    };
    assert_eq!(names(&f, None), vec!["Aldi", "Cafe", "Costco"]);
    // The fixture's payees were added 2026-06-30 and last used before.
    assert_eq!(
        names(&f, Some("2026-06-30")),
        vec!["Aldi", "Cafe", "Costco"]
    );
    assert_eq!(names(&f, Some("2027-01-01")), vec!["Aldi"]);
    assert_eq!(names(&f, Some("2027-03-02")), Vec::<String>::new());

    let months = |m: i64| kansha_core::settings::suggest_since(m, date("2027-03-31"));
    assert_eq!(months(0), None);
    assert_eq!(months(1), Some(date("2027-02-28")));
}

/// PAY-020: a payee no transaction, schedule, or loan uses is not
/// offered, such as a misspelling Find/Replace moved every transaction
/// off of; it stays in Tools > Payees.
#[test]
fn payee_search_skips_payees_nothing_uses() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    f.book
        .entry(f.chk, date("2027-03-01"))
        .payee("Walmart")
        .amount(m("-20.00"))
        .category(groceries)
        .save()
        .unwrap();
    f.book
        .write(|tx| payees::insert(tx, &PayeeFields::new("Walmrt")))
        .unwrap();
    for since in [None, Some(date("2027-01-01"))] {
        let names: Vec<String> = payees::search(f.book.conn(), "walm", 10, since)
            .unwrap()
            .into_iter()
            .map(|p| p.fields.name)
            .collect();
        assert_eq!(names, vec!["Walmart"]);
    }
    assert!(
        payees::find_by_name(f.book.conn(), "Walmrt")
            .unwrap()
            .is_some()
    );
}

/// PAY-035 (#78): Data Cleanup lists the payees nothing uses, hidden
/// ones too, and deletes them all in one write, each audited.
#[test]
fn unused_payees_are_listed_and_deleted() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    f.book
        .entry(f.chk, date("2027-03-01"))
        .payee("Walmart")
        .amount(m("-20.00"))
        .category(groceries)
        .save()
        .unwrap();
    let (walm, walmrt) = f
        .book
        .write(|tx| {
            let walm = payees::insert(tx, &PayeeFields::new("Walm"))?;
            let mut hidden = PayeeFields::new("Walmrt");
            hidden.hidden = true;
            Ok((walm.id, payees::insert(tx, &hidden)?.id))
        })
        .unwrap();
    let names = |f: &Fixture| -> Vec<String> {
        payees::unused(f.book.conn())
            .unwrap()
            .into_iter()
            .map(|p| p.fields.name)
            .collect()
    };
    assert_eq!(names(&f), vec!["Walm", "Walmrt"]);

    let gone = f.book.write(payees::delete_unused).unwrap();
    assert_eq!(gone, 2);
    assert!(names(&f).is_empty());
    assert!(
        payees::find_by_name(f.book.conn(), "Walm")
            .unwrap()
            .is_none()
    );
    assert!(
        payees::find_by_name(f.book.conn(), "Walmart")
            .unwrap()
            .is_some()
    );
    for id in [walm, walmrt] {
        let hist = audit::history(f.book.conn(), AuditEntity::Payee, id.0).unwrap();
        assert_eq!(hist.len(), 2, "create and delete: {hist:?}");
    }
    // Nothing left: nothing to do.
    assert_eq!(f.book.write(payees::delete_unused).unwrap(), 0);
}

#[test]
fn memorized_payee_shows_its_last_use() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let dining = f.book.find_category("Food:Dining").unwrap().unwrap();
    let household = f.book.find_category("Household").unwrap().unwrap();
    let e = f
        .book
        .entry(f.chk, date("2026-03-01"))
        .payee("Aldi")
        .memo("weekly")
        .amount(m("-55.00"))
        .category(groceries)
        .build()
        .unwrap();
    f.book
        .write(|tx| {
            ledger::create_entry(tx, &e)?;
            let mut aldi = payees::find_by_name(tx.conn(), "Aldi")?.unwrap();
            aldi.fields.default_category = Some(groceries);
            aldi.fields.default_memo = "weekly".into();
            aldi.fields.default_amount = Some(m("-55.00"));
            payees::update(tx, aldi.id, &aldi.fields)
        })
        .unwrap();
    let shown = |book: &Book| {
        let p = payees::list(book.conn())
            .unwrap()
            .into_iter()
            .find(|p| p.fields.name == "Aldi")
            .unwrap();
        (
            p.fields.default_category,
            p.fields.default_memo,
            p.fields.default_amount,
        )
    };
    assert_eq!(
        shown(&f.book),
        (Some(groceries), "weekly".into(), Some(m("-55.00")))
    );

    // A later use replaces what the list shows; the stored defaults stay.
    f.book
        .entry(f.chk, date("2026-04-01"))
        .payee("Aldi")
        .memo("party")
        .amount(m("-80.00"))
        .category(dining)
        .save()
        .unwrap();
    assert_eq!(
        shown(&f.book),
        (Some(dining), "party".into(), Some(m("-80.00")))
    );
    let stored = payees::find_by_name(f.book.conn(), "Aldi")
        .unwrap()
        .unwrap();
    assert_eq!(stored.fields.default_category, Some(groceries));

    // An older transaction entered afterwards is not the last use.
    f.book
        .entry(f.chk, date("2026-02-01"))
        .payee("Aldi")
        .memo("old")
        .amount(m("-5.00"))
        .category(household)
        .save()
        .unwrap();
    assert_eq!(shown(&f.book).1, "party");

    // Search sees the same values.
    let found = payees::search(f.book.conn(), "al", 5, None).unwrap();
    assert_eq!(found[0].fields.default_amount, Some(m("-80.00")));

    // A split has no single category.
    f.book
        .entry(f.chk, date("2026-05-01"))
        .payee("Aldi")
        .memo("mixed")
        .amount(m("-30.00"))
        .split(Target::Category(groceries), m("-20.00"))
        .split(Target::Category(household), m("-10.00"))
        .save()
        .unwrap();
    assert_eq!(shown(&f.book), (None, "mixed".into(), Some(m("-30.00"))));

    // A payee that was never memorized stays blank.
    let costco = payees::list(f.book.conn())
        .unwrap()
        .into_iter()
        .find(|p| p.fields.name == "Costco")
        .unwrap();
    assert_eq!(costco.fields.default_memo, "");
}

#[test]
fn audit_view_lists_changed_fields() {
    let mut f = fixture();
    let reg = ledger::register(f.book.conn(), f.chk).unwrap();
    let id = reg[1].txn_id;
    let txn = f.book.txn(id).unwrap();
    let mut e = ledger::Entry::from_txn(&txn, f.chk).unwrap();
    e.memo = "corrected".into();
    e.amount = m("-110.00");
    e.lines[0].amount = m("-110.00");
    f.book
        .write(|tx| ledger::update_entry(tx, id, &e, false))
        .unwrap();

    let h = audit::history(f.book.conn(), AuditEntity::Txn, id.0).unwrap();
    assert_eq!(h.len(), 2);
    assert!(h[0].changes.iter().all(|c| c.before.is_none()));
    let changed: Vec<(&str, Option<&str>, Option<&str>)> = h[1]
        .changes
        .iter()
        .map(|c| (c.path.as_str(), c.before.as_deref(), c.after.as_deref()))
        .collect();
    assert!(
        changed.contains(&("Memo", None, Some("corrected"))),
        "{changed:?}"
    );
    assert!(
        changed.contains(&("Amount", Some("-100.00"), Some("-110.00"))),
        "{changed:?}"
    );
    assert!(
        changed.contains(&("Amount, line 1", Some("100.00"), Some("110.00"))),
        "{changed:?}"
    );
    assert!(changed.iter().all(|(p, ..)| *p != "Date"));

    // A move, a payee, and a category are named, not numbered; one since
    // deleted keeps its number (FA-63).
    let groceries = e.lines[0].target;
    let household = f.book.find_category("Household").unwrap().unwrap();
    let gone = f.book.payee("Short-lived").unwrap();
    e.payee = Some(gone);
    e.lines[0].target = Target::Category(household);
    assert_ne!(groceries, e.lines[0].target);
    f.book
        .write(|tx| ledger::update_entry(tx, id, &e, false))
        .unwrap();
    e.payee = None;
    f.book
        .write(|tx| ledger::update_entry(tx, id, &e, false))
        .unwrap();
    f.book.write(|tx| payees::delete(tx, gone)).unwrap();
    f.book
        .write(|tx| ledger::move_txn(tx, id, f.chk, f.sav, false))
        .unwrap();
    let h = audit::history(f.book.conn(), AuditEntity::Txn, id.0).unwrap();
    let last = |n: usize| -> Vec<(String, String, String)> {
        h[h.len() - n]
            .changes
            .iter()
            .map(|c| {
                let text = |v: &Option<String>| v.clone().unwrap_or_default();
                (c.path.clone(), text(&c.before), text(&c.after))
            })
            .collect()
    };
    let row = |a: &str, b: &str, c: &str| (a.to_string(), b.to_string(), c.to_string());
    assert_eq!(last(1), [row("Account", "Checking", "Savings")]);
    let named = last(3);
    assert!(named.contains(&row(
        "Payee",
        "Costco",
        &format!("payee {} (deleted)", gone.0)
    )));
    assert!(
        named.contains(&row("Category, line 1", "Food:Groceries", "Household")),
        "{named:?}"
    );
    // Nothing shown is one of the program's own numbers or field names.
    for c in h.iter().flat_map(|e| &e.changes) {
        assert!(!c.path.contains(['[', '.', '_']), "{c:?}");
    }
}

// ---------------------------------------------------------------------------
// NFR-040: a register with 10,000 transactions opens in under a second.
// ---------------------------------------------------------------------------

#[test]
fn register_with_10000_rows_opens_under_a_second() {
    let today = date("2026-06-30");
    let clock = FixedClock::new(today);
    let mut db = Db::open_in_memory(&clock).unwrap();
    let mut spec = SampleSpec::new(42, date("2016-07-01"), today);
    spec.density = 450;
    db.write(&clock, Origin::System, |tx| generate(tx, &spec))
        .unwrap();

    // The busiest account.
    let (account, rows): (i64, i64) = db
        .conn()
        .query_row(
            "SELECT account_id, count(*) FROM posting WHERE account_id IS NOT NULL
             GROUP BY account_id ORDER BY count(*) DESC LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert!(rows >= 10_000, "only {rows} rows; raise the density");

    let q = RegisterQuery::new(AccountId(account));
    let t = Instant::now();
    let page = ledger::register_query(db.conn(), &q, today).unwrap();
    let all = t.elapsed();
    assert_eq!(page.rows.len() as i64, rows);

    // The UI opens on the most recent page, newest first.
    let mut q = RegisterQuery::new(AccountId(account));
    q.descending = true;
    q.limit = Some(100);
    let t = Instant::now();
    let page = ledger::register_query(db.conn(), &q, today).unwrap();
    let first_page = t.elapsed();
    assert_eq!(page.rows.len(), 100);
    assert_eq!(page.total, rows);

    // Filtered.
    let mut q = RegisterQuery::new(AccountId(account));
    q.text = Some("safeway".into());
    let t = Instant::now();
    ledger::register_query(db.conn(), &q, today).unwrap();
    let filtered = t.elapsed();

    eprintln!("{rows} rows: all {all:?}, first page {first_page:?}, text filter {filtered:?}");
    for (what, took) in [
        ("all rows", all),
        ("first page", first_page),
        ("filtered", filtered),
    ] {
        assert!(
            took.as_millis() < 1000,
            "NFR-040: {what} took {took:?} for {rows} rows"
        );
    }
}

#[test]
fn a_split_row_shows_only_its_own_tag_but_the_tag_filter_finds_its_lines() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let household = f.book.find_category("Household").unwrap().unwrap();
    let gift = f.book.tag("Gift").unwrap();
    let home = f.book.tag("Home").unwrap();
    let mut a = kansha_core::ledger::EntryLine::new(Target::Category(groceries), m("-30.00"));
    a.tags = vec![gift];
    let mut b = kansha_core::ledger::EntryLine::new(Target::Category(household), m("-20.00"));
    b.tags = vec![home];
    f.book
        .entry(f.chk, date("2026-03-01"))
        .payee("Target")
        .amount(m("-50.00"))
        .line(a.clone())
        .line(b.clone())
        .save()
        .unwrap();
    // A split with its own tag too: only that one shows.
    let trip = f.book.clone_tag("Trip");
    f.book
        .entry(f.chk, date("2026-03-02"))
        .payee("Target")
        .amount(m("-50.00"))
        .tag(trip)
        .line(a)
        .line(b)
        .save()
        .unwrap();

    let p = query(&f, |q| {
        q.date_from = Some(date("2026-03-01"));
        q.date_to = Some(date("2026-03-02"));
    });
    let tags: Vec<&str> = p.rows.iter().map(|r| r.tags.as_str()).collect();
    assert_eq!(tags, ["", "Trip"]);
    // A one-line entry still shows its tag (fixture: 01-05 Trip).
    let jan = query(&f, |q| q.date_to = Some(date("2026-01-05")));
    assert_eq!(jan.rows.last().unwrap().tags, "Trip");
    // Filtering by a line's tag still finds both splits.
    let p = query(&f, |q| q.tag = Some(home));
    assert_eq!(dates(&p), vec!["2026-03-01", "2026-03-02"]);
}

fn set_settings(f: &mut Fixture, edit: impl FnOnce(&mut kansha_core::settings::Settings)) {
    f.book
        .write(|tx| {
            let mut s = kansha_core::settings::load(tx.conn())?;
            edit(&mut s);
            kansha_core::settings::save(tx, &s)
        })
        .unwrap();
}

#[test]
fn entry_sound_is_off_by_default_and_saves() {
    let mut f = fixture();
    let load = |f: &Fixture| kansha_core::settings::load(f.book.conn()).unwrap();
    assert!(!load(&f).entry_sound);
    set_settings(&mut f, |s| s.entry_sound = true);
    assert!(load(&f).entry_sound);
    set_settings(&mut f, |s| s.entry_sound = false);
    assert!(!load(&f).entry_sound);
}

#[test]
fn warnings_flag_old_far_future_and_reused_check_numbers() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let build = |f: &mut Fixture, day: &str, num: &str| {
        let mut e = f
            .book
            .entry(f.chk, date(day))
            .amount(m("-5.00"))
            .category(groceries)
            .build()
            .unwrap();
        e.check_num = num.into();
        e
    };
    let today = date("2026-06-30");
    let warn = |f: &Fixture, e: &ledger::Entry, txn| {
        ledger::entry_warnings(f.book.conn(), today, e, txn).unwrap()
    };
    let first = build(&mut f, "2026-06-30", "9901");
    assert_eq!(warn(&f, &first, None), vec![]);
    let id = f
        .book
        .write(|tx| ledger::create_entry(tx, &first))
        .unwrap()
        .id;

    // Same number again: reuse. Editing the original is not.
    assert_eq!(
        warn(&f, &first, None),
        vec![ledger::EntryWarning::CheckReused]
    );
    assert_eq!(warn(&f, &first, Some(id)), vec![]);
    // 30 days either way is fine, a day more is not.
    let back = build(&mut f, "2026-05-31", "");
    let past = build(&mut f, "2026-05-30", "");
    let month = build(&mut f, "2026-07-30", "");
    let beyond = build(&mut f, "2026-07-31", "");
    assert_eq!(warn(&f, &back, None), vec![]);
    assert_eq!(warn(&f, &past, None), vec![ledger::EntryWarning::OutOfDate]);
    assert_eq!(warn(&f, &month, None), vec![]);
    assert_eq!(
        warn(&f, &beyond, None),
        vec![ledger::EntryWarning::OutOfDate]
    );

    set_settings(&mut f, |s| {
        s.warn_out_of_date = false;
        s.warn_check_reuse = false;
    });
    assert_eq!(warn(&f, &first, None), vec![]);
    let old = build(&mut f, "2020-01-01", "9901");
    assert_eq!(warn(&f, &old, None), vec![]);
}

#[test]
fn atm_and_dep_are_not_check_numbers() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let today = date("2026-06-30");
    for num in ["ATM", "DEP", "EFT", "1234"] {
        let mut e = f
            .book
            .entry(f.chk, today)
            .amount(m("-5.00"))
            .category(groceries)
            .build()
            .unwrap();
        e.check_num = num.into();
        f.book.write(|tx| ledger::create_entry(tx, &e)).unwrap();
    }
    let warn = |f: &mut Fixture, num: &str| {
        let mut e = f
            .book
            .entry(f.chk, today)
            .amount(m("-5.00"))
            .category(groceries)
            .build()
            .unwrap();
        e.check_num = num.into();
        ledger::entry_warnings(f.book.conn(), today, &e, None).unwrap()
    };
    for word in ["ATM", "atm", "Atm", " ATM ", "DEP", "dep"] {
        assert_eq!(warn(&mut f, word), vec![], "{word}");
    }
    for repeat in ["EFT", "1234"] {
        assert_eq!(
            warn(&mut f, repeat),
            vec![ledger::EntryWarning::CheckReused],
            "{repeat}"
        );
    }
}

#[test]
fn next_check_number_is_the_highest_number_plus_one() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let next = |f: &Fixture, a| ledger::next_check_number(f.book.conn(), a).unwrap();
    // The fixture's only number is 1001; savings has none.
    assert_eq!(next(&f, f.chk).as_deref(), Some("1002"));
    assert_eq!(next(&f, f.sav), None);
    let add = |f: &mut Fixture, num: &str| {
        f.book
            .entry(f.chk, date("2026-03-01"))
            .check_num(num)
            .amount(m("-5.00"))
            .category(groceries)
            .save()
            .unwrap()
            .id
    };
    // Text is skipped, however large it looks.
    for word in ["ATM", "DEP", "EFT", "9999X", "n"] {
        add(&mut f, word);
    }
    assert_eq!(next(&f, f.chk).as_deref(), Some("1002"));
    // A void check counts; a deleted one does not.
    let void = add(&mut f, "1010");
    f.book.write(|tx| ledger::void(tx, void, true)).unwrap();
    assert_eq!(next(&f, f.chk).as_deref(), Some("1011"));
    let gone = add(&mut f, "1500");
    assert_eq!(next(&f, f.chk).as_deref(), Some("1501"));
    f.book.write(|tx| ledger::delete(tx, gone, true)).unwrap();
    assert_eq!(next(&f, f.chk).as_deref(), Some("1011"));
    // Compared by value, so 999 is below 1010; leading zeros keep their
    // width, and carrying past it widens the number.
    add(&mut f, "0999");
    assert_eq!(next(&f, f.chk).as_deref(), Some("1011"));
    add(&mut f, "00009999");
    assert_eq!(next(&f, f.chk).as_deref(), Some("00010000"));
    add(&mut f, "99999999");
    assert_eq!(next(&f, f.chk).as_deref(), Some("100000000"));
    // Other accounts are not looked at.
    assert_eq!(next(&f, f.sav), None);
}

#[test]
fn suggest_months_and_first_split_category_save() {
    let mut f = fixture();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let load = |f: &Fixture| kansha_core::settings::load(f.book.conn()).unwrap();
    assert_eq!(load(&f).suggest_payees_months, 0);
    assert_eq!(load(&f).first_split_category, None);
    set_settings(&mut f, |s| {
        s.suggest_payees_months = 6;
        s.first_split_category = Some(groceries);
    });
    assert_eq!(load(&f).suggest_payees_months, 6);
    assert_eq!(load(&f).first_split_category, Some(groceries));
    set_settings(&mut f, |s| s.first_split_category = None);
    assert_eq!(load(&f).first_split_category, None);
}

#[test]
fn capitalize_words_keeps_the_rest_of_each_word() {
    use kansha_core::settings::capitalize_words;
    assert_eq!(capitalize_words("trader joe's"), "Trader Joe's");
    assert_eq!(capitalize_words("food:eating out"), "Food:Eating Out");
    assert_eq!(capitalize_words("IBM mcDonald"), "IBM McDonald");
}

#[test]
fn account_panel_width_is_stored_and_range_checked() {
    use kansha_core::settings;
    let mut f = fixture();
    assert_eq!(
        settings::load(f.book.conn()).unwrap().account_panel_width,
        0
    );
    set_settings(&mut f, |s| s.account_panel_width = 300);
    assert_eq!(
        settings::load(f.book.conn()).unwrap().account_panel_width,
        300
    );
    let bad = f.book.write(|tx| {
        let mut s = settings::load(tx.conn())?;
        s.account_panel_width = 100;
        settings::save(tx, &s)
    });
    assert!(bad.is_err());
}

#[test]
fn section_totals_add_up_the_balances_by_section() {
    let f = fixture();
    let today = date("2026-06-30");
    let balances = ledger::account_balances(f.book.conn(), today).unwrap();
    let totals = ledger::section_totals(f.book.conn(), today).unwrap();
    let names: Vec<&str> = totals.iter().map(|t| t.section.as_str()).collect();
    assert_eq!(
        names,
        [
            "banking",
            "credit",
            "investments",
            "retirement",
            "assets_debt",
            "other"
        ]
    );
    // Every account is counted once, so the sections add up to the whole.
    let all: Money = balances.iter().map(|b| b.current).sum_money();
    let parts: Money = totals.iter().map(|t| t.total).sum_money();
    assert_eq!(parts, all);
    // The fixture's checking and savings are the banking section.
    let banking = totals
        .iter()
        .find(|t| t.section == "banking")
        .unwrap()
        .total;
    let bank: Money = balances
        .iter()
        .filter(|b| b.account == f.chk || b.account == f.sav)
        .map(|b| b.current)
        .sum_money();
    assert_eq!(banking, bank);
}

trait SumMoney {
    fn sum_money(self) -> Money;
}
impl<I: Iterator<Item = Money>> SumMoney for I {
    fn sum_money(self) -> Money {
        self.fold(Money::ZERO, |a, b| a.checked_add(b).unwrap())
    }
}

/// ACCT-240, SET-080: the account bar without cents.
#[test]
fn account_bar_figures_drop_cents_when_the_setting_is_off() {
    let today = date("2026-06-30");
    let mut book = Book::new(today).unwrap();
    let chk = book
        .account("Checking", kansha_core::accounts::AccountType::Checking)
        .unwrap();
    let sav = book
        .account("Savings", kansha_core::accounts::AccountType::Savings)
        .unwrap();
    // Checking 1,234.56; Savings 0.50 (half-even: rounds to 0).
    book.opening_balance(chk, date("2026-01-01"), m("1234.56"))
        .unwrap();
    book.opening_balance(sav, date("2026-01-01"), m("0.50"))
        .unwrap();
    let mut f = Fixture { book, chk, sav };
    let figures = |f: &Fixture| {
        let conn = f.book.conn();
        let bal = ledger::account_bar_balances(conn, today).unwrap();
        let get = |id| bal.iter().find(|b| b.account == id).unwrap().current;
        let banking = ledger::account_bar_section_totals(conn, today)
            .unwrap()
            .into_iter()
            .find(|t| t.section == "banking")
            .unwrap()
            .total;
        let nw = kansha_core::reports::account_bar_net_worth(conn, today).unwrap();
        (get(f.chk), get(f.sav), banking, nw)
    };
    // On by default: exact cents.
    assert_eq!(
        figures(&f),
        (m("1234.56"), m("0.50"), m("1235.06"), m("1235.06"))
    );
    set_settings(&mut f, |s| s.account_bar_cents = false);
    // Each figure rounded on its own from exact cents.
    assert_eq!(
        figures(&f),
        (m("1235.00"), m("0.00"), m("1235.00"), m("1235.00"))
    );
    // The ledger's own balances keep their cents.
    let exact = ledger::account_balances(f.book.conn(), today).unwrap();
    assert!(exact.iter().any(|b| b.current == m("1234.56")));
}

/// ACCT-230, ACCT-240: the account bar's figures from one pass equal
/// the three separate ones, with a liability, a credit card, priced and
/// unpriced holdings, a future-dated posting, and a closed account.
#[test]
fn account_bar_in_one_pass_matches_the_separate_figures() {
    use kansha_core::accounts::AccountType;
    use kansha_core::securities::SecurityType;
    let today = date("2026-06-30");
    let mut book = Book::new(today).unwrap();
    let chk = book.account("Checking", AccountType::Checking).unwrap();
    let card = book.account("Visa", AccountType::CreditCard).unwrap();
    let loan = book.account("Car loan", AccountType::Loan).unwrap();
    let old = book.account("Old savings", AccountType::Savings).unwrap();
    let brk = book.account("Brokerage", AccountType::Brokerage).unwrap();
    let food = book.category("Food", CategoryKind::Expense).unwrap();
    book.opening_balance(chk, date("2026-01-01"), m("5000.25"))
        .unwrap();
    book.opening_balance(loan, date("2026-01-01"), m("-12000.40"))
        .unwrap();
    book.opening_balance(old, date("2026-01-01"), m("300.00"))
        .unwrap();
    book.entry(card, date("2026-02-01"))
        .amount(m("-450.13"))
        .category(food)
        .save()
        .unwrap();
    book.entry(chk, date("2026-07-15"))
        .amount(m("-80.00"))
        .category(food)
        .save()
        .unwrap();
    book.entry(old, date("2026-03-01"))
        .amount(m("-300.00"))
        .transfer(chk)
        .save()
        .unwrap();
    book.write(|tx| kansha_core::persistence::accounts::close(tx, old, date("2026-03-02")))
        .unwrap();
    let priced = book.security("Total", "VTI", SecurityType::Etf).unwrap();
    let unpriced = book.security("Odd", "ODD", SecurityType::Stock).unwrap();
    let opening = book.find_category("Opening Balance").unwrap().unwrap();
    let mut cash = InvInput::new(brk, InvAction::CashIn, date("2026-01-02"));
    cash.amount = Some(m("2000.00"));
    cash.counterpart = Some(Target::Category(opening));
    book.invest(&cash).unwrap();
    for (sec, qty, amount) in [(priced, "3", "600.00"), (unpriced, "7", "123.45")] {
        let mut buy = InvInput::new(brk, InvAction::Buy, date("2026-01-10"));
        buy.security = Some(sec);
        buy.quantity = Some(qty.parse().unwrap());
        buy.amount = Some(m(amount));
        book.invest(&buy).unwrap();
    }
    book.price(priced, date("2026-06-01"), "250.333".parse().unwrap())
        .unwrap();
    let mut f = Fixture {
        book,
        chk,
        sav: old,
    };

    for cents in [true, false] {
        set_settings(&mut f, |s| s.account_bar_cents = cents);
        let conn = f.book.conn();
        let bar = ledger::account_bar(conn, today).unwrap();
        assert_eq!(
            bar.balances,
            ledger::account_bar_balances(conn, today).unwrap()
        );
        assert_eq!(
            bar.section_totals,
            ledger::account_bar_section_totals(conn, today).unwrap()
        );
        assert_eq!(
            bar.net_worth,
            kansha_core::reports::account_bar_net_worth(conn, today).unwrap()
        );
    }
    // The investment account is at market value: the figures differ
    // from cost, so the comparison above means something.
    let exact = ledger::account_balances(f.book.conn(), today).unwrap();
    let brk_value = exact.iter().find(|b| b.account == brk).unwrap().current;
    assert_ne!(brk_value, m("2000.00"));
}

/// REG-160.
#[test]
fn warnings_flag_lines_in_uncategorized() {
    let mut f = fixture();
    let today = date("2026-06-30");
    let uncat = f
        .book
        .category("Uncategorized", CategoryKind::Expense)
        .unwrap();
    let sub = f
        .book
        .category("Food:Uncategorized", CategoryKind::Expense)
        .unwrap();
    let groceries = f.book.find_category("Food:Groceries").unwrap().unwrap();
    let warn = |f: &Fixture, e: &ledger::Entry| {
        ledger::entry_warnings(f.book.conn(), today, e, None).unwrap()
    };
    let simple = |f: &mut Fixture, c| {
        f.book
            .entry(f.chk, today)
            .amount(m("-5.00"))
            .category(c)
            .build()
            .unwrap()
    };
    let e = simple(&mut f, uncat);
    assert_eq!(warn(&f, &e), vec![ledger::EntryWarning::Uncategorized]);
    // Only the top-level Uncategorized counts.
    let e = simple(&mut f, sub);
    assert_eq!(warn(&f, &e), vec![]);
    // A split with one line in it.
    let split = f
        .book
        .entry(f.chk, today)
        .amount(m("-5.00"))
        .split(Target::Category(groceries), m("-3.00"))
        .split(Target::Category(uncat), m("-2.00"))
        .build()
        .unwrap();
    assert_eq!(warn(&f, &split), vec![ledger::EntryWarning::Uncategorized]);
    // A transfer is not uncategorized.
    let t = f
        .book
        .entry(f.chk, today)
        .amount(m("-5.00"))
        .transfer(f.sav)
        .build()
        .unwrap();
    assert_eq!(warn(&f, &t), vec![]);

    set_settings(&mut f, |s| s.warn_uncategorized = false);
    assert_eq!(warn(&f, &split), vec![]);
}

/// The payee list works each last use out once (NFR-050); it must give
/// what looking each value up by itself gives (PAY-020).
#[test]
fn the_payee_list_shows_each_last_use() {
    use kansha_core::persistence::payees;
    use kansha_core::sample::{SampleSpec, generate};
    let today = date("2026-06-30");
    let clock = kansha_core::FixedClock::new(today);
    let mut db = kansha_core::Db::open_in_memory(&clock).unwrap();
    let spec = SampleSpec::new(7, date("2024-01-01"), today);
    db.write(&clock, kansha_core::Origin::System, |tx| {
        generate(tx, &spec)
    })
    .unwrap();
    // Memorized payees: stored defaults, shown as their last use's.
    db.conn()
        .execute_batch(
            "UPDATE payee SET default_memo = 'stored' WHERE id % 2 = 0;
             UPDATE payee SET default_category_id = NULL, default_tag_id = NULL,
                 default_memo = '', default_amount = NULL WHERE id % 2 = 1;",
        )
        .unwrap();
    let listed = payees::list(db.conn()).unwrap();
    assert!(listed.len() > 20);
    let one = |sql: &str, id: i64| {
        db.conn()
            .query_row(sql, [id], |r| r.get::<_, Option<i64>>(0))
            .unwrap_or(None)
    };
    let mut seen = 0;
    for p in &listed {
        let last = one(
            "SELECT t.id FROM txn t WHERE t.payee_id = ?1 AND t.status = 'normal'
               AND NOT EXISTS (SELECT 1 FROM posting s
                               WHERE s.txn_id = t.id AND s.security_id IS NOT NULL)
             ORDER BY t.txn_date DESC, t.id DESC LIMIT 1",
            p.id.0,
        );
        let Some(last) = last.filter(|_| p.id.0 % 2 == 0) else {
            assert_eq!(p.fields.default_amount, None, "{p:?}");
            continue;
        };
        seen += 1;
        let amount = one(
            "SELECT amount FROM posting WHERE txn_id = ?1 AND account_id IS NOT NULL
             ORDER BY line_no LIMIT 1",
            last,
        );
        assert_eq!(p.fields.default_amount.map(|m| m.cents()), amount);
        let lines = one("SELECT count(*) FROM posting WHERE txn_id = ?1", last);
        let category = one(
            "SELECT category_id FROM posting WHERE txn_id = ?1 AND category_id IS NOT NULL",
            last,
        );
        assert_eq!(
            p.fields.default_category.map(|c| c.0),
            category.filter(|_| lines == Some(2))
        );
        assert_ne!(p.fields.default_memo, "stored");
    }
    assert!(seen > 10, "{seen}");
}
