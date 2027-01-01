//! NFR-040, NFR-050: a large book stays fast. 100,000+ transactions over
//! twelve accounts and twenty years. Ignored by `just check` (it takes
//! a while to build the book); run it with `just perf`.

use std::time::{Duration, Instant};

use kansha_core::accounts::AccountId;
use kansha_core::categories::CategoryKind;
use kansha_core::ledger::{self, RegisterQuery};
use kansha_core::persistence::{categories, payees};
use kansha_core::reports::{self, DatePreset, DateRange, ReportKind, ReportSettings};
use kansha_core::sample::{SampleSpec, generate};
use kansha_core::{Db, FixedClock, Origin, integrity};

use crate::fixture::date;

fn check(what: &str, took: Duration, limit_ms: u128, failures: &mut Vec<String>) {
    let mark = if took.as_millis() < limit_ms {
        "ok"
    } else {
        failures.push(format!("{what} took {took:?} (limit {limit_ms} ms)"));
        "SLOW"
    };
    eprintln!("  {what:<40} {took:>12.1?}  {mark}");
}

#[test]
#[ignore = "slow: builds a 100,000-transaction book; run with `just perf`"]
fn a_book_of_100000_transactions_over_12_accounts_stays_fast() {
    let today = date("2026-06-30");
    let clock = FixedClock::new(today);
    let mut db = Db::open_in_memory(&clock).unwrap();
    let mut spec = SampleSpec::new(42, date("2006-07-01"), today);
    spec.extra_accounts = 5;
    spec.density = 1400;

    let t = Instant::now();
    let summary = db
        .write(&clock, Origin::System, |tx| generate(tx, &spec))
        .unwrap();
    let load = t.elapsed();
    assert_eq!(summary.accounts, 12);
    assert!(
        summary.txns >= 100_000,
        "only {} transactions; raise the density",
        summary.txns
    );

    let mut per_account: Vec<(i64, String, i64)> = {
        let mut st = db
            .conn()
            .prepare(
                "SELECT a.id, a.name, count(*) FROM posting p JOIN account a ON a.id = p.account_id
                 GROUP BY a.id ORDER BY count(*) DESC",
            )
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    eprintln!(
        "\n{} transactions, {} accounts, built in {load:.1?}",
        summary.txns, summary.accounts
    );
    for (_, name, rows) in &per_account {
        eprintln!("  {name:<20} {rows:>7} register rows");
    }
    let (busiest, busiest_name, rows) = per_account.remove(0);
    let account = AccountId(busiest);
    let mut failures = Vec::new();
    eprintln!("\nTimings (limit: register 1 s, reports 2 s):");

    // Register (NFR-040): all rows, the first page the UI opens on, and a
    // text filter.
    let q = RegisterQuery::new(account);
    let t = Instant::now();
    let page = ledger::register_query(db.conn(), &q, today).unwrap();
    check(
        &format!("register {busiest_name}, all {rows} rows"),
        t.elapsed(),
        1000,
        &mut failures,
    );
    assert_eq!(page.rows.len() as i64, rows);

    let mut q = RegisterQuery::new(account);
    q.descending = true;
    q.limit = Some(100);
    let t = Instant::now();
    let page = ledger::register_query(db.conn(), &q, today).unwrap();
    check("register, first page", t.elapsed(), 1000, &mut failures);
    assert_eq!(page.rows.len(), 100);

    let mut q = RegisterQuery::new(account);
    q.text = Some("safeway".into());
    let t = Instant::now();
    ledger::register_query(db.conn(), &q, today).unwrap();
    check("register, text filter", t.elapsed(), 1000, &mut failures);

    // The account bar after a save (ACCT-230, ACCT-240): one call.
    let t = Instant::now();
    ledger::account_bar(db.conn(), today).unwrap();
    check("account bar", t.elapsed(), 1000, &mut failures);

    // A save, and what follows it: the payee list the UI reads again, and
    // the suggestions while a name is typed (NFR-050).
    let entry = {
        let mut e = ledger::Entry::new(account, today, "-12.34".parse().unwrap());
        e.lines.push(ledger::EntryLine::new(
            ledger::Target::Category(
                categories::list(db.conn())
                    .unwrap()
                    .iter()
                    .find(|c| c.fields.kind == CategoryKind::Expense)
                    .unwrap()
                    .id,
            ),
            "-12.34".parse().unwrap(),
        ));
        e
    };
    let t = Instant::now();
    db.write(&clock, Origin::Ui, |tx| {
        let payee = payees::find_or_make(tx, "Perf Test Store")?.unwrap();
        let mut entry = entry.clone();
        entry.payee = Some(payee.id);
        ledger::create_entry(tx, &entry)
    })
    .unwrap();
    check("save an entry", t.elapsed(), 200, &mut failures);
    let t = Instant::now();
    let names = payees::list(db.conn()).unwrap();
    check(
        &format!("payee list, {} payees", names.len()),
        t.elapsed(),
        500,
        &mut failures,
    );
    let t = Instant::now();
    payees::search(db.conn(), "s", 10, None).unwrap();
    check("payee suggestions", t.elapsed(), 200, &mut failures);

    // Navigation-bar search: a common payee and a word found nowhere.
    for text in ["safeway", "zzzz-nothing"] {
        let sq = ledger::SearchQuery {
            text: text.into(),
            account: None,
            limit: 200,
        };
        let t = Instant::now();
        let hits = ledger::search(db.conn(), &sq).unwrap();
        check(
            &format!("search \"{text}\", {} found", hits.total),
            t.elapsed(),
            1000,
            &mut failures,
        );
    }

    // Find/Replace (REG-170): reads every posting of the book.
    let fq = ledger::FindQuery {
        conditions: vec![ledger::FindCondition {
            field: ledger::FindField::Payee,
            comparison: ledger::FindComparison::Contains,
            value: "safeway".into(),
        }],
        join: ledger::FindJoin::And,
        within_splits: true,
        sort: ledger::FindSort::Date,
        descending: true,
    };
    let t = Instant::now();
    let found = ledger::find(db.conn(), &fq).unwrap();
    check(
        &format!("find payee, {} rows", found.rows.len()),
        t.elapsed(),
        1000,
        &mut failures,
    );

    // Investment register (NFR-040): an account with a few thousand
    // buys, sales, dividends, reinvestments, and interest.
    let (trading, inv_rows) = trading_account(&mut db, &clock, today);
    let t = Instant::now();
    let reg = kansha_core::invest::register(db.conn(), trading, today).unwrap();
    check(
        &format!("investment register, {inv_rows} rows"),
        t.elapsed(),
        1000,
        &mut failures,
    );
    assert_eq!(reg.rows.len(), inv_rows);

    // Export CSV… on that register, every date (INV-080).
    let all = DateRange {
        preset: DatePreset::AllDates,
        from: None,
        to: None,
    };
    let t = Instant::now();
    let csv = kansha_core::invest::register_csv(db.conn(), trading, &all, today).unwrap();
    check(
        &format!("investment export CSV, {inv_rows} rows"),
        t.elapsed(),
        1000,
        &mut failures,
    );
    assert!(csv.text.len() > inv_rows * 20);

    // Every transaction of the book, every date (RPT-055).
    let t = Instant::now();
    let csv = kansha_core::export::transactions_csv(db.conn(), &all, today).unwrap();
    check(
        &format!("export all transactions, {} rows", csv.rows),
        t.elapsed(),
        5000,
        &mut failures,
    );
    assert!(csv.rows > 100_000);

    // Reports (NFR-040).
    let custom = |from: &str, to: &str| DateRange {
        preset: DatePreset::Custom,
        from: Some(date(from)),
        to: Some(date(to)),
    };
    let cases = [
        (
            "net worth, 20 years by month",
            ReportKind::NetWorth,
            DateRange {
                preset: DatePreset::AllDates,
                from: None,
                to: None,
            },
        ),
        (
            "net worth, one year by month",
            ReportKind::NetWorth,
            custom("2025-07-01", "2026-06-30"),
        ),
        (
            "income/expense by category, one year",
            ReportKind::IncomeExpense,
            custom("2025-01-01", "2025-12-31"),
        ),
        (
            "itemized categories, one year",
            ReportKind::ItemizedCategories,
            custom("2025-01-01", "2025-12-31"),
        ),
        (
            "spending vs. average by category",
            ReportKind::CompareCategory,
            DateRange {
                preset: DatePreset::LastMonth,
                from: None,
                to: None,
            },
        ),
        (
            "spending vs. average by payee",
            ReportKind::ComparePayee,
            DateRange {
                preset: DatePreset::LastMonth,
                from: None,
                to: None,
            },
        ),
        (
            "investment performance, all dates",
            ReportKind::Performance,
            DateRange {
                preset: DatePreset::AllDates,
                from: None,
                to: None,
            },
        ),
    ];
    for (what, kind, range) in cases {
        let mut s = ReportSettings::defaults(kind);
        s.range = range;
        let t = Instant::now();
        reports::run(db.conn(), &s, today).unwrap();
        check(what, t.elapsed(), 2000, &mut failures);
    }

    let t = Instant::now();
    reports::card_data(db.conn(), today, 14).unwrap();
    check("insight cards", t.elapsed(), 2000, &mut failures);

    // With the integrity result kept, as the app does after the first.
    let t = Instant::now();
    let kept = kansha_core::integrity::IntegrityStatus {
        checked_at: kansha_core::Timestamp::start_of(today),
        issues: 0,
    };
    let now = kansha_core::Timestamp::start_of(today);
    let session = reports::Session {
        started: now,
        verifying: false,
    };
    let clock = kansha_core::FixedClock::with_now(today, now);
    reports::attention(db.conn(), &clock, session, kept).unwrap();
    check("needs attention card", t.elapsed(), 2000, &mut failures);

    let t = Instant::now();
    reports::net_worth_trend(db.conn(), today, 5, false).unwrap();
    check("net worth card, 5 years", t.elapsed(), 2000, &mut failures);

    // A spending card with every spending category chosen (CARD-060).
    let cats: Vec<_> = kansha_core::persistence::categories::list(db.conn())
        .unwrap()
        .into_iter()
        .map(|c| c.id)
        .collect();
    let card = db
        .write(&clock, Origin::System, |tx| {
            let c = kansha_core::persistence::spending::insert(tx, "Everything")?;
            kansha_core::persistence::spending::update(
                tx,
                c.id,
                &c.name,
                None,
                &cats,
                &[],
                kansha_core::spending::SpendingColumn::ALL,
                kansha_core::spending::SpendingRowsBy::Category,
            )
        })
        .unwrap();
    let t = Instant::now();
    let shown = reports::spending_card(db.conn(), today, &card).unwrap();
    assert!(!shown.rows.is_empty());
    check(
        "spending card, every category",
        t.elapsed(),
        2000,
        &mut failures,
    );

    // The Used column of Tools > Payees, Categories, Tags (#80).
    let t = Instant::now();
    let used = kansha_core::persistence::categories::usage(db.conn()).unwrap();
    assert!(!used.is_empty());
    kansha_core::persistence::payees::usage(db.conn()).unwrap();
    kansha_core::persistence::tags::usage(db.conn()).unwrap();
    check(
        "used counts, all three lists",
        t.elapsed(),
        500,
        &mut failures,
    );

    // The same card, a row per tag group (CARD-080).
    let card = db
        .write(&clock, Origin::System, |tx| {
            kansha_core::persistence::spending::update(
                tx,
                card.id,
                &card.name,
                None,
                &[],
                &[],
                kansha_core::spending::SpendingColumn::ALL,
                kansha_core::spending::SpendingRowsBy::Tag,
            )
        })
        .unwrap();
    let t = Instant::now();
    let shown = reports::spending_card(db.conn(), today, &card).unwrap();
    assert!(!shown.rows.is_empty());
    check(
        "spending card, rows by tag",
        t.elapsed(),
        2000,
        &mut failures,
    );

    // A budget (BUD-020): made from last year's actuals, then every
    // income and expense category budgeted, shown a year at a time and
    // year to date.
    let t = Instant::now();
    let budget = db
        .write(&clock, Origin::System, |tx| {
            kansha_core::budget::create(
                tx,
                today,
                "Everything",
                today.year(),
                kansha_core::budget::BudgetSource::Recent,
                &[],
            )
        })
        .unwrap();
    check("budget, create", t.elapsed(), 2000, &mut failures);
    let t = Instant::now();
    kansha_core::budget::choices(db.conn(), today, kansha_core::budget::BudgetSource::Recent)
        .unwrap();
    check(
        "budget, categories to create from",
        t.elapsed(),
        500,
        &mut failures,
    );
    let flows: Vec<_> = kansha_core::persistence::categories::list(db.conn())
        .unwrap()
        .into_iter()
        .filter(|c| c.fields.kind != kansha_core::categories::CategoryKind::Equity)
        .map(|c| c.id)
        .collect();
    db.write(&clock, Origin::System, |tx| {
        kansha_core::budget::set_categories(tx, budget.id, &flows)
    })
    .unwrap();
    let t = Instant::now();
    let annual = kansha_core::budget::annual(db.conn(), today, budget.id, today.year()).unwrap();
    assert!(!annual.groups[0].rows.is_empty());
    check("budget, annual view", t.elapsed(), 2000, &mut failures);
    let t = Instant::now();
    kansha_core::budget::card(
        db.conn(),
        today,
        &kansha_core::budget::CardOptions::default(),
    )
    .unwrap();
    check("budget, Insights card", t.elapsed(), 500, &mut failures);
    let t = Instant::now();
    let mut s = ReportSettings::defaults(ReportKind::BudgetActual);
    s.interval = kansha_core::reports::Interval::Month;
    kansha_core::reports::run(db.conn(), &s, today).unwrap();
    check(
        "budget vs. actual by month",
        t.elapsed(),
        2000,
        &mut failures,
    );
    let t = Instant::now();
    kansha_core::budget::graph(
        db.conn(),
        today,
        budget.id,
        kansha_core::budget::GraphPeriod::YearToDate,
        None,
    )
    .unwrap();
    check(
        "budget, graph year to date",
        t.elapsed(),
        2000,
        &mut failures,
    );

    // Integrity check (INT): timed, no limit.
    let t = Instant::now();
    let report = integrity::check(db.conn()).unwrap();
    eprintln!(
        "  {:<40} {:>12.1?}",
        "integrity check (no limit)",
        t.elapsed()
    );
    assert!(report.is_clean());

    // A backup (BAK-030 … BAK-080): the app holds the book's lock only
    // for the image; the rest runs without it.
    let (key_file, _) =
        kansha_core::security::KeyFile::create(&kansha_core::security::Passphrase::for_tests("p"))
            .unwrap();
    let out = tempfile::tempdir().unwrap();
    let t = Instant::now();
    let taken =
        kansha_core::backup::Taken::take(&mut db, Some(&key_file), Some(out.path())).unwrap();
    check(
        "backup image (under the lock)",
        t.elapsed(),
        1000,
        &mut failures,
    );
    let t = Instant::now();
    let done = taken
        .finish(
            "perf",
            kansha_core::backup::BackupKind::Timeout,
            "0.0.0",
            &clock,
        )
        .unwrap();
    check(
        "backup write (without the lock)",
        t.elapsed(),
        5000,
        &mut failures,
    );
    assert_eq!(done.written.integrity_issues, 0);

    // Year-End Copy (UI-085): ten years carried, ten kept. Last, as it
    // turns this book into the copy.
    let t = Instant::now();
    kansha_core::newbook::prepare_copy(
        &mut db,
        &clock,
        &kansha_core::newbook::CopyOptions {
            balances: kansha_core::newbook::CopyBalances::CarryKeep {
                as_of: date("2016-06-30"),
            },
            closed_accounts: true,
        },
    )
    .unwrap();
    check(
        "year-end copy, keep 10 years",
        t.elapsed(),
        5000,
        &mut failures,
    );

    assert!(
        failures.is_empty(),
        "NFR-040 misses:\n{}",
        failures.join("\n")
    );
}

/// A brokerage with a few thousand transactions over the six years to
/// `today`, every other day: buys of the sample's VTI, with dividends,
/// FIFO sales, reinvestments, and interest between. Returns the account
/// and its register row count.
fn trading_account(
    db: &mut Db,
    clock: &FixedClock,
    today: kansha_core::Date,
) -> (AccountId, usize) {
    use kansha_core::accounts::{AccountFields, AccountType};
    use kansha_core::invest::{self, InvAction, InvInput};
    use kansha_core::ledger::Target;
    use kansha_core::persistence::{accounts, categories, securities};
    use kansha_core::{Money, Price, Quantity};

    db.write(clock, Origin::System, |tx| {
        let account =
            accounts::insert(tx, &AccountFields::new("Trading", AccountType::Brokerage))?.id;
        let vti = securities::find_by_label(tx.conn(), "VTI")?
            .expect("the sample has VTI")
            .id;
        let opening = categories::system(
            tx.conn(),
            kansha_core::categories::SystemCategory::OpeningBalance,
        )?
        .id;
        let start = today.add_days(-2 * 1200).unwrap();
        let day = |n: i64| start.add_days(2 * n).unwrap();
        let mut rows = 0;
        let mut post = |i: &InvInput| -> kansha_core::Result<()> {
            invest::create(tx, i)?;
            rows += 1;
            Ok(())
        };
        let mut cash = InvInput::new(account, InvAction::CashIn, day(0));
        cash.amount = Some(Money::from_cents(500_000_000));
        cash.counterpart = Some(Target::Category(opening));
        post(&cash)?;
        for n in 1..1200 {
            let on = day(n);
            let price = Price::from_raw(200_000_000 + (n % 50) * 1_000_000);
            let input = |action| {
                let mut i = InvInput::new(account, action, on);
                i.security = Some(vti);
                i
            };
            let mut buy = input(InvAction::Buy);
            buy.quantity = Some(Quantity::from_raw(10_000_000));
            buy.price = Some(price);
            post(&buy)?;
            if n % 2 == 0 {
                let mut d = input(InvAction::Dividend);
                d.amount = Some(Money::from_cents(1_250));
                post(&d)?;
            }
            if n % 3 == 0 {
                let mut s = input(InvAction::Sell);
                s.quantity = Some(Quantity::from_raw(5_000_000));
                s.price = Some(price);
                post(&s)?;
            }
            if n % 5 == 0 {
                let mut r = input(InvAction::ReinvestDividend);
                r.quantity = Some(Quantity::from_raw(100_000));
                r.price = Some(price);
                post(&r)?;
            }
            if n % 15 == 0 {
                let mut i = InvInput::new(account, InvAction::Interest, on);
                i.amount = Some(Money::from_cents(375));
                post(&i)?;
            }
        }
        Ok((account, rows))
    })
    .unwrap()
}
