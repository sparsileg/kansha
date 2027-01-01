//! Migration runner tests (TEST-100, §21, NFR-060).
//!
//! Pattern for each future migration N: build a database with
//! `Db::open_in_memory_at(&clock, N - 1)`, insert sample rows with raw
//! SQL, run `db.migrate(&clock)`, then assert the rows survived and the
//! new schema holds. Migration 1 has no predecessor, so its test starts
//! from an empty database.

use kansha_core::persistence::migrate::{APPLICATION_ID, LATEST_VERSION, MIGRATIONS};
use kansha_core::{Db, Error};
use rusqlite::Connection;

use crate::fixture::{clock, count, date, db};

const TABLES: &[&str] = &[
    "account",
    "audit_log",
    "budget",
    "budget_amount",
    "budget_category",
    "budget_year",
    "category",
    "entry_file",
    "import_batch",
    "import_fitid",
    "insight",
    "investment_txn",
    "loan",
    "loan_other",
    "loan_rate",
    "lot",
    "lot_adjustment",
    "lot_disposal",
    "payee",
    "payee_rule",
    "pending_entry",
    "pending_split",
    "posting",
    "posting_tag",
    "price",
    "reconciliation",
    "report_folder",
    "saved_report",
    "schedule",
    "schedule_line",
    "schedule_occurrence",
    "schema_version",
    "security",
    "security_class_mix",
    "setting",
    "spending_card",
    "tag",
    "tax_line",
    "txn",
];

#[test]
fn fresh_database_is_at_latest_version_with_all_tables() {
    let db = db();
    assert_eq!(db.schema_version().unwrap(), LATEST_VERSION);
    let mut stmt = db
        .conn()
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
        .unwrap();
    let names: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(names, TABLES);
}

#[test]
fn every_table_is_strict() {
    let db = db();
    for table in TABLES {
        let strict: i64 = db
            .conn()
            .query_row(
                "SELECT strict FROM pragma_table_list WHERE name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(strict, 1, "{table} is not STRICT");
    }
}

#[test]
fn schema_version_records_each_migration() {
    let db = db();
    let rows: Vec<(u32, String, String)> = db
        .conn()
        .prepare("SELECT version, description, applied_at FROM schema_version ORDER BY version")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(rows.len(), MIGRATIONS.len());
    assert_eq!(
        rows[0],
        (1, "initial schema".into(), "2026-06-30T12:00:00Z".into())
    );
}

#[test]
fn migration_0001_seeds_system_categories() {
    let db = db();
    let n: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM category WHERE system_key IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // Eleven from 0001; Retirement Distributions from 0023; Education
    // Distributions from 0027.
    assert_eq!(n, 13);
    assert_eq!(count(&db, "audit_log"), 0);
}

#[test]
fn migrating_step_by_step_matches_fresh() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 0).unwrap();
    assert_eq!(db.schema_version().unwrap(), 0);
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    // Idempotent: nothing left to apply.
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
}

#[test]
fn file_database_uses_wal_full_sync_and_foreign_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kansha.db");
    let db = Db::open(&path, &clock()).unwrap();
    let conn = db.conn();
    let mode: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    let sync: i64 = conn
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .unwrap();
    let fk: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    let app: i32 = conn
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .unwrap();
    // A page cache of up to 50 MiB: a whole book stays in memory.
    let cache: i64 = conn
        .query_row("PRAGMA cache_size", [], |r| r.get(0))
        .unwrap();
    assert_eq!(
        (mode.as_str(), sync, fk, app, cache),
        ("wal", 2, 1, APPLICATION_ID, -51_200)
    );
}

#[test]
fn reopening_a_file_keeps_data_and_applies_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kansha.db");
    {
        let db = Db::open(&path, &clock()).unwrap();
        db.conn()
            .execute("INSERT INTO setting (key, value) VALUES ('k', 'v')", [])
            .unwrap();
    }
    let db = Db::open(&path, &clock()).unwrap();
    assert_eq!(db.schema_version().unwrap(), LATEST_VERSION);
    assert_eq!(count(&db, "schema_version"), i64::from(LATEST_VERSION));
    assert_eq!(count(&db, "setting"), 1);
}

#[test]
fn refuses_a_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kansha.db");
    drop(Db::open(&path, &clock()).unwrap());
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "INSERT INTO schema_version (version, description, applied_at)
             VALUES (?1, 'from the future', '2030-01-01T00:00:00Z')",
            [LATEST_VERSION + 1],
        )
        .unwrap();
    }
    let err = Db::open(&path, &clock()).unwrap_err();
    assert_eq!(
        err,
        Error::SchemaTooNew {
            found: LATEST_VERSION + 1,
            supported: LATEST_VERSION
        }
    );
}

#[test]
fn refuses_a_non_kansha_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("other.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute("CREATE TABLE notes (body TEXT)", []).unwrap();
    }
    assert!(matches!(
        Db::open(&path, &clock()),
        Err(Error::NotKanshaDatabase(_))
    ));
    // And the foreign file is left untouched.
    let conn = Connection::open(&path).unwrap();
    let app: i32 = conn
        .query_row("PRAGMA application_id", [], |r| r.get(0))
        .unwrap();
    assert_eq!(app, 0);
}

#[test]
fn refuses_a_schema_version_gap() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kansha.db");
    drop(Db::open(&path, &clock()).unwrap());
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute(
            "INSERT INTO schema_version (version, description, applied_at)
             VALUES (?1, 'gap', '2030-01-01T00:00:00Z')",
            [LATEST_VERSION + 2],
        )
        .unwrap();
    }
    assert!(matches!(Db::open(&path, &clock()), Err(Error::Database(_))));
}

#[test]
fn foreign_keys_hold_after_migration() {
    let db = db();
    let dangling: Option<String> = db
        .conn()
        .query_row("PRAGMA foreign_key_check", [], |r| r.get(0))
        .ok();
    assert_eq!(dangling, None);
    let ok: String = db
        .conn()
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ok, "ok");
}

#[test]
fn migration_0002_adds_the_review_flag_and_keeps_existing_occurrences() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 1).unwrap();
    let c = db.conn();
    c.execute(
        "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
         VALUES ('C', 'checking', 'banking', 'taxable', '2026-06-30T12:00:00Z')",
        [],
    )
    .unwrap();
    c.execute(
        "INSERT INTO schedule (account_id, frequency, start_date, next_due, created_at)
         VALUES (1, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z')",
        [],
    )
    .unwrap();
    c.execute(
        "INSERT INTO schedule_occurrence (schedule_id, due_date, status)
         VALUES (1, '2026-07-01', 'skipped')",
        [],
    )
    .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let flag: i64 = db
        .conn()
        .query_row("SELECT needs_review FROM schedule_occurrence", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(flag, 0);
    assert!(
        db.conn()
            .execute("UPDATE schedule_occurrence SET needs_review = 2", [])
            .is_err()
    );
}

#[test]
fn migration_0003_adds_tax_lines_and_maps_investment_income() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 2).unwrap();
    db.conn()
        .execute(
            "INSERT INTO category (kind, name, created_at)
             VALUES ('expense', 'Property Tax', '2026-06-30T12:00:00Z')",
            [],
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let line_of = |key: &str| -> Option<String> {
        c.query_row(
            "SELECT t.form || ':' || t.line FROM category c
             LEFT JOIN tax_line t ON t.id = c.tax_line_id WHERE c.system_key = ?1",
            [key],
            |r| r.get(0),
        )
        .unwrap()
    };
    assert_eq!(
        line_of("interest").as_deref(),
        Some("Schedule B:Interest income")
    );
    assert_eq!(
        line_of("dividends").as_deref(),
        Some("Schedule B:Dividend income")
    );
    assert_eq!(
        line_of("cg_dist_short").as_deref(),
        Some("Schedule B:Dividend income")
    );
    assert_eq!(
        line_of("cg_dist_long").as_deref(),
        Some("1099-DIV:Total capital gain distr.")
    );
    assert_eq!(line_of("realized_gain"), None);
    // The user's category survives, unmapped.
    let user: Option<i64> = c
        .query_row(
            "SELECT tax_line_id FROM category WHERE name = 'Property Tax'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(user, None);
    assert!(count(&db, "tax_line") >= 30);
    // Accounts take transfer lines; a missing line is refused.
    assert!(
        c.execute(
            "INSERT INTO account (name, type, account_group, tax_treatment, tax_line_out_id,
                 created_at)
             VALUES ('X', 'checking', 'banking', 'taxable', 9999, '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
}

#[test]
fn migration_0004_keeps_lot_adjustments_and_accepts_average() {
    use kansha_core::accounts::{AccountFields, AccountType};
    use kansha_core::invest::{self, InvAction, InvInput, SplitRatio};
    use kansha_core::persistence::{Origin, accounts, securities};
    use kansha_core::securities::{SecurityFields, SecurityType};
    use kansha_core::{Money, Quantity};

    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 3).unwrap();
    // A split and a return of capital, recorded under schema 3.
    let ten: Quantity = "10".parse().unwrap();
    let cost: Money = "1000.00".parse().unwrap();
    let roc: Money = "50.00".parse().unwrap();
    db.write(&clock, Origin::Ui, |tx| {
        let a = accounts::insert(tx, &AccountFields::new("Brokerage", AccountType::Brokerage))?.id;
        let s = securities::insert(tx, &SecurityFields::new("Fund", SecurityType::MutualFund))?.id;
        let at = |action, d: &str| {
            let mut i = InvInput::new(a, action, date(d));
            i.security = Some(s);
            i
        };
        let mut buy = at(InvAction::Buy, "2025-01-10");
        buy.quantity = Some(ten);
        buy.amount = Some(cost);
        invest::create(tx, &buy)?;
        let mut split = at(InvAction::Split, "2025-02-10");
        split.split = Some(SplitRatio { new: 2, old: 1 });
        invest::create(tx, &split)?;
        let mut cap = at(InvAction::ReturnOfCapital, "2025-03-10");
        cap.amount = Some(roc);
        invest::create(tx, &cap)?;
        Ok(())
    })
    .unwrap();
    let rows = |db: &Db| -> Vec<(i64, String, i64, i64)> {
        let mut st = db
            .conn()
            .prepare("SELECT id, kind, quantity_delta, basis_delta FROM lot_adjustment ORDER BY id")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let before = rows(&db);
    assert_eq!(before.len(), 2);

    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    assert_eq!(rows(&db), before);
    let indexes: i64 = db
        .conn()
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'index'
             AND name IN ('lot_adjustment_lot', 'lot_adjustment_txn')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 2);

    // 'average' changes basis only, and never by zero.
    let (lot, txn): (i64, i64) = db
        .conn()
        .query_row("SELECT id, origin_txn_id FROM lot", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    let insert = |q: i64, b: i64| {
        db.conn().execute(
            "INSERT INTO lot_adjustment (lot_id, txn_id, kind, quantity_delta, basis_delta)
             VALUES (?1, ?2, 'average', ?3, ?4)",
            rusqlite::params![lot, txn, q, b],
        )
    };
    assert!(insert(0, 0).is_err());
    assert!(insert(5, 100).is_err());
    assert!(insert(0, -100).is_ok());
    assert!(insert(0, 100).is_ok());
}

#[test]
fn migration_0005_adds_the_other_group_and_moves_hsa_accounts() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 4).unwrap();
    let c = db.conn();
    c.execute_batch(
        "INSERT INTO account (name, type, account_group, tax_treatment, sort_order, created_at)
             VALUES ('Checking', 'checking', 'banking', 'taxable', 3, '2026-06-30T12:00:00Z');
         INSERT INTO account (name, type, account_group, tax_treatment, cash_mode, mmf_mode,
                 default_lot_method, created_at)
             VALUES ('HSA', 'hsa', 'retirement', 'tax_exempt', 'internal', 'security', 'fifo',
                 '2026-06-30T12:00:00Z');
         INSERT INTO account (name, type, account_group, tax_treatment, cash_mode, mmf_mode,
                 default_lot_method, created_at)
             VALUES ('HSA kept in assets', 'hsa', 'assets', 'tax_exempt', 'internal', 'security',
                 'fifo', '2026-06-30T12:00:00Z');
         INSERT INTO schedule (account_id, frequency, start_date, next_due, created_at)
             VALUES (1, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let groups: Vec<(String, String, i64)> = {
        let mut st = c
            .prepare("SELECT name, account_group, sort_order FROM account ORDER BY id")
            .unwrap();
        st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    assert_eq!(
        groups,
        vec![
            ("Checking".into(), "banking".into(), 3),
            // An HSA in Retirement (the old default) moves to Other; one
            // the user put elsewhere stays.
            ("HSA".into(), "other".into(), 0),
            ("HSA kept in assets".into(), "assets".into(), 0),
        ]
    );
    // References to accounts survive the rebuild, and are enforced.
    assert_eq!(count(&db, "schedule"), 1);
    let fk: i64 = c
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .unwrap();
    assert_eq!(fk, 1);
    assert!(
        c.execute(
            "INSERT INTO schedule (account_id, frequency, start_date, next_due, created_at)
             VALUES (99, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
    assert!(c.execute("DELETE FROM account WHERE id = 1", []).is_err());
    assert!(
        c.execute(
            "UPDATE account SET account_group = 'nowhere' WHERE id = 1",
            []
        )
        .is_err()
    );
    let indexes: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'index'
             AND name IN ('account_linked_cash', 'account_linked_liability')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 2);
}

#[test]
fn migration_0006_accepts_donor_advised_funds_and_keeps_securities() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 5).unwrap();
    let c = db.conn();
    c.execute_batch(
        "INSERT INTO security (name, ticker, type, asset_class, hidden, created_at)
             VALUES ('Fund', 'FND', 'mutual_fund', 'us_equity', 1, '2026-06-30T12:00:00Z');
         INSERT INTO price (security_id, price_date, price, source)
             VALUES (1, '2026-06-30', 12000000, 'manual');",
    )
    .unwrap();
    assert!(
        c.execute(
            "INSERT INTO security (name, type, asset_class, created_at)
             VALUES ('Giving', 'donor_advised_fund', 'other', '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let kept: (String, String, i64) = c
        .query_row(
            "SELECT name, ticker, hidden FROM security WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(kept, ("Fund".into(), "FND".into(), 1));
    assert_eq!(count(&db, "price"), 1);
    // Migration 0007 moves DAF to the account types.
    assert!(
        c.execute(
            "INSERT INTO security (name, type, asset_class, created_at)
             VALUES ('Giving', 'donor_advised_fund', 'other', '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
    // Tickers stay unique (ignoring case), and prices need a security.
    assert!(
        c.execute(
            "INSERT INTO security (name, ticker, type, asset_class, created_at)
             VALUES ('Dup', 'fnd', 'etf', 'us_equity', '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
    assert!(
        c.execute(
            "INSERT INTO price (security_id, price_date, price, source)
             VALUES (99, '2026-06-30', 1, 'manual')",
            [],
        )
        .is_err()
    );
}

#[test]
fn migration_0007_moves_daf_to_account_types() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 6).unwrap();
    let c = db.conn();
    c.execute_batch(
        "INSERT INTO security (name, type, asset_class, created_at)
             VALUES ('Giving', 'donor_advised_fund', 'other', '2026-06-30T12:00:00Z');
         INSERT INTO account (name, type, account_group, tax_treatment, created_at)
             VALUES ('Keep', 'checking', 'banking', 'taxable', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
    let daf_account = "INSERT INTO account (name, type, account_group, tax_treatment, cash_mode,
             mmf_mode, default_lot_method, created_at)
         VALUES ('Example Giving Fund', 'donor_advised_fund', 'investments', 'taxable',
             'internal', 'cash', 'fifo', '2026-06-30T12:00:00Z')";
    assert!(c.execute(daf_account, []).is_err());
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let t: String = c
        .query_row("SELECT type FROM security WHERE name = 'Giving'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert_eq!(t, "other");
    assert_eq!(count(&db, "account"), 1);
    c.execute(daf_account, []).unwrap();
    // An investment type must say how cash is held.
    assert!(
        c.execute(
            "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
             VALUES ('Bad', 'donor_advised_fund', 'investments', 'taxable', '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
}

#[test]
fn migration_0008_drops_tithing_purges_price_audit_and_accepts_true_ups() {
    use kansha_core::accounts::{AccountFields, AccountType};
    use kansha_core::invest::{self, InvAction, InvInput};
    use kansha_core::persistence::{Origin, accounts, securities};
    use kansha_core::securities::{SecurityFields, SecurityType};

    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 7).unwrap();
    // A buy and a sale under schema 7; a tithable category; price and
    // other audit entries.
    db.write(&clock, Origin::Ui, |tx| {
        let a = accounts::insert(tx, &AccountFields::new("Brokerage", AccountType::Brokerage))?.id;
        let s = securities::insert(tx, &SecurityFields::new("Fund", SecurityType::MutualFund))?.id;
        let mut buy = InvInput::new(a, InvAction::Buy, date("2025-01-10"));
        buy.security = Some(s);
        buy.quantity = Some("10".parse()?);
        buy.amount = Some("1000.00".parse()?);
        invest::create(tx, &buy)?;
        let mut sell = InvInput::new(a, InvAction::Sell, date("2025-02-10"));
        sell.security = Some(s);
        sell.quantity = Some("4".parse()?);
        sell.amount = Some("500.00".parse()?);
        invest::create(tx, &sell)?;
        Ok(())
    })
    .unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO category (kind, name, tax_related, tithable, giving, created_at,
                 tax_line_id)
                 VALUES ('income', 'Salary', 1, 1, 0, '2026-06-30T12:00:00Z',
                 (SELECT min(id) FROM tax_line));
             INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
                 VALUES ('2026-06-30T12:00:00Z', 'price', 1, 'create', '{}', 'ui'),
                        ('2026-06-30T12:00:00Z', 'price', 1, 'create', '{}', 'ui');",
        )
        .unwrap();
    let audits = count(&db, "audit_log");
    let rows = |db: &Db, sql: &str| -> Vec<String> {
        let mut st = db.conn().prepare(sql).unwrap();
        st.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let inv = "SELECT txn_id || action || quantity || ifnull(lot_method, '') FROM investment_txn
               ORDER BY txn_id";
    let disp = "SELECT id || lot_id || kind || quantity || basis || gain FROM lot_disposal";
    let cat = "SELECT id || name || tax_related || hidden || ifnull(tax_line_id, '-')
               FROM category ORDER BY id";
    let (inv_before, disp_before, cat_before) = (rows(&db, inv), rows(&db, disp), rows(&db, cat));

    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    assert_eq!(rows(&db, inv), inv_before);
    assert_eq!(rows(&db, disp), disp_before);
    let cat_after = rows(&db, cat);
    assert_eq!(cat_after[..cat_before.len()], cat_before);
    assert_eq!(
        cat_after.len(),
        cat_before.len() + 2,
        "0023 and 0027 add one each"
    );
    assert_eq!(count(&db, "audit_log"), audits - 2);
    let c = db.conn();
    let price_audits: i64 = c
        .query_row(
            "SELECT count(*) FROM audit_log WHERE entity = 'price'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(price_audits, 0);
    // Still append-only.
    assert!(c.execute("DELETE FROM audit_log", []).is_err());
    // The tithing columns are gone; indexes are back.
    assert!(c.prepare("SELECT tithable FROM category").is_err());
    assert!(c.prepare("SELECT giving FROM category").is_err());
    let indexes: i64 = c
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE type = 'index' AND name IN (
                 'category_sibling_name', 'category_parent', 'category_tax_line',
                 'investment_txn_account', 'investment_txn_security',
                 'investment_txn_to_account', 'lot_disposal_lot', 'lot_disposal_txn')",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 8);
    // 'true_up' is a transaction action and a disposal kind, without
    // shares or proceeds.
    let (lot, txn): (i64, i64) = c
        .query_row("SELECT id, origin_txn_id FROM lot", [], |r| {
            Ok((r.get(0)?, r.get(1)?))
        })
        .unwrap();
    c.execute(
        "UPDATE investment_txn SET action = 'true_up', quantity = NULL, price = NULL,
             commission = 0
         WHERE txn_id = ?1",
        [txn],
    )
    .unwrap();
    c.execute(
        "INSERT INTO lot_disposal (lot_id, txn_id, kind, quantity, basis)
         VALUES (?1, ?2, 'true_up', 1000000, 100)",
        [lot, txn],
    )
    .unwrap();
    assert!(
        c.execute(
            "INSERT INTO lot_disposal (lot_id, txn_id, kind, quantity, basis, proceeds, gain, term)
             VALUES (?1, ?2, 'true_up', 1000000, 100, 200, 100, 'long')",
            [lot, txn],
        )
        .is_err()
    );
}

#[test]
fn migration_0009_stores_each_schedules_direction_from_its_sign() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 8).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
                 VALUES ('C', 'checking', 'banking', 'taxable', '2026-06-30T12:00:00Z');
             INSERT INTO category (kind, name, created_at)
                 VALUES ('expense', 'Bills', '2026-06-30T12:00:00Z');
             INSERT INTO schedule (account_id, frequency, start_date, next_due, created_at)
                 VALUES (1, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z'),
                        (1, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z'),
                        (1, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z');
             INSERT INTO schedule_line (schedule_id, line_no, category_id, amount)
                 SELECT 1, 1, max(id), 5000 FROM category;
             INSERT INTO schedule_line (schedule_id, line_no, category_id, amount)
                 SELECT 2, 1, max(id), -5000 FROM category;
             INSERT INTO schedule_line (schedule_id, line_no, category_id, amount)
                 SELECT 3, 1, max(id), 0 FROM category;",
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let mut st = c
        .prepare("SELECT direction FROM schedule ORDER BY id")
        .unwrap();
    let dirs: Vec<String> = st
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    // Lines are in posting sign: a payment's sum is positive.
    assert_eq!(dirs, ["payment", "deposit", "payment"]);
    assert!(
        c.execute("UPDATE schedule SET direction = 'transfer'", [])
            .is_err()
    );
}

#[test]
fn migration_0010_accepts_roth_conversions_and_orders_forms_as_quicken() {
    use kansha_core::accounts::{AccountFields, AccountType};
    use kansha_core::invest::{self, InvAction, InvInput};
    use kansha_core::persistence::{Origin, accounts, securities};
    use kansha_core::securities::{SecurityFields, SecurityType};

    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 9).unwrap();
    db.write(&clock, Origin::Ui, |tx| {
        let a = accounts::insert(tx, &AccountFields::new("IRA", AccountType::TraditionalIra))?.id;
        let s = securities::insert(tx, &SecurityFields::new("Fund", SecurityType::MutualFund))?.id;
        let mut buy = InvInput::new(a, InvAction::Buy, date("2025-01-10"));
        buy.security = Some(s);
        buy.quantity = Some("10".parse()?);
        buy.amount = Some("1000.00".parse()?);
        invest::create(tx, &buy)?;
        Ok(())
    })
    .unwrap();
    let rows = |db: &Db, sql: &str| -> Vec<String> {
        let mut st = db.conn().prepare(sql).unwrap();
        st.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    };
    let inv = "SELECT txn_id || action || quantity || account_id FROM investment_txn";
    let before = rows(&db, inv);
    let lines_before = rows(&db, "SELECT form || line FROM tax_line ORDER BY id");

    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    assert_eq!(rows(&db, inv), before);
    // 0028 adds 1099-R's QCD line.
    let mut lines_want = lines_before;
    lines_want.push("1099-RQualified charitable distrib.".into());
    assert_eq!(
        rows(&db, "SELECT form || line FROM tax_line ORDER BY id"),
        lines_want
    );
    // Forms by their first line, as Quicken lists them; lines keep their
    // order within a form.
    let forms = rows(
        &db,
        "SELECT form FROM tax_line GROUP BY form ORDER BY min(sort_order)",
    );
    assert_eq!(
        forms,
        [
            "Form 1040",
            "Schedule A",
            "Schedule B",
            "1099-DIV",
            "W-2",
            "SSA-1099",
            "1099-R",
            "1099-G",
            "1099-SA",
            "Form 8889"
        ]
    );
    assert_eq!(
        rows(
            &db,
            "SELECT line FROM tax_line WHERE form = '1099-R' ORDER BY sort_order"
        )[..4],
        [
            "Total IRA taxable distrib.",
            "Qualified charitable distrib.",
            "IRA federal tax withheld",
            "IRA state tax withheld"
        ]
    );
    let c = db.conn();
    let account: i64 = c
        .query_row("SELECT account_id FROM investment_txn", [], |r| r.get(0))
        .unwrap();
    c.execute_batch(
        "INSERT INTO account (name, type, account_group, tax_treatment, created_at, cash_mode,
                 mmf_mode, default_lot_method)
             VALUES ('Roth', 'roth_ira', 'retirement', 'tax_exempt', '2026-06-30T12:00:00Z',
                 'internal', 'security', 'fifo');
         INSERT INTO txn (txn_date, origin, created_at)
             VALUES ('2026-01-01', 'manual', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
    let new_txn: i64 = c
        .query_row("SELECT max(id) FROM txn", [], |r| r.get(0))
        .unwrap();
    let roth: i64 = c
        .query_row("SELECT id FROM account WHERE name = 'Roth'", [], |r| {
            r.get(0)
        })
        .unwrap();
    // A conversion in cash needs its tax columns; other actions refuse them.
    assert!(
        c.execute(
            "INSERT INTO investment_txn (txn_id, account_id, action, to_account_id)
             VALUES (?1, ?2, 'roth_conversion', ?3)",
            [new_txn, account, roth],
        )
        .is_err()
    );
    c.execute(
        "INSERT INTO investment_txn (txn_id, account_id, action, to_account_id, nontaxable,
             withheld_federal, withheld_state)
         VALUES (?1, ?2, 'roth_conversion', ?3, 0, 0, 0)",
        [new_txn, account, roth],
    )
    .unwrap();
    assert!(
        c.execute(
            "UPDATE investment_txn SET nontaxable = 0 WHERE action = 'buy'",
            [],
        )
        .is_err()
    );
}

#[test]
fn migration_0013_files_saved_reports_in_unfiled_and_keeps_the_audit_log() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 12).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO saved_report (name, report_type, settings_json, created_at, updated_at)
                 VALUES ('Mine', 'capital_gains', '{}', '2026-01-01T00:00:00Z',
                         '2026-01-02T00:00:00Z');
             INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
                 VALUES ('2026-01-01T00:00:00Z', 'saved_report', 1, 'create', '{}', 'ui');",
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let row: (i64, String, i64, String) = c
        .query_row(
            "SELECT s.id, s.name, s.folder_id, f.name FROM saved_report s
             JOIN report_folder f ON f.id = s.folder_id",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap();
    assert_eq!(row, (1, "Mine".into(), 1, "Unfiled".into()));
    assert_eq!(count(&db, "audit_log"), 1);
    c.execute(
        "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
             VALUES ('2026-01-01T00:00:00Z', 'report_folder', 2, 'create', '{}', 'ui')",
        [],
    )
    .unwrap();
    // Still append-only.
    assert!(c.execute("DELETE FROM audit_log", []).is_err());
    assert!(c.execute("UPDATE audit_log SET entity_id = 9", []).is_err());
    // A report must name a folder that exists.
    assert!(
        c.execute("UPDATE saved_report SET folder_id = 99", [])
            .is_err()
    );
}

#[test]
fn migration_0014_turns_the_dashboard_cards_into_the_first_insight() {
    let clock = clock();
    let cards_after = |setting: Option<&str>| -> String {
        let mut db = Db::open_in_memory_at(&clock, 13).unwrap();
        if let Some(v) = setting {
            db.conn()
                .execute(
                    "INSERT INTO setting (key, value) VALUES ('dashboard_cards', ?1)",
                    [v],
                )
                .unwrap();
        }
        assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
        assert_eq!(count(&db, "setting WHERE key = 'dashboard_cards'"), 0);
        db.conn()
            .query_row("SELECT cards FROM insight WHERE position = 1", [], |r| {
                r.get(0)
            })
            .unwrap()
    };
    let all = r#"["net_worth","this_month","net_worth_trend","upcoming","attention"]"#;
    assert_eq!(cards_after(None), all);
    assert_eq!(cards_after(Some("not json")), all);
    // Shown cards in their order; repeats and unknown IDs dropped; cards
    // the list lacked (net_worth_trend) after them; hidden ones left out.
    assert_eq!(
        cards_after(Some(
            r#"{"order":["attention","zzz","net_worth","attention","this_month","upcoming"],
                "hidden":["this_month","upcoming"]}"#
        )),
        r#"["attention","net_worth","net_worth_trend"]"#
    );
    assert_eq!(
        cards_after(Some(
            r#"{"order":[],"hidden":["net_worth","this_month","net_worth_trend","upcoming","attention"]}"#
        )),
        "[]"
    );

    // The audit log takes insights and is still append-only.
    let mut db = Db::open_in_memory_at(&clock, 13).unwrap();
    db.migrate(&clock).unwrap();
    let c = db.conn();
    c.execute(
        "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
             VALUES ('2026-01-01T00:00:00Z', 'insight', 1, 'create', '{}', 'ui')",
        [],
    )
    .unwrap();
    assert!(c.execute("DELETE FROM audit_log", []).is_err());
    assert!(c.execute("UPDATE insight SET cards = '{}'", []).is_err());
}

#[test]
fn migration_0015_names_the_first_insight_status() {
    let clock = clock();
    let names_after = |sql: &str| -> Vec<String> {
        let mut db = Db::open_in_memory_at(&clock, 14).unwrap();
        db.conn().execute_batch(sql).unwrap();
        assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
        let mut st = db
            .conn()
            .prepare("SELECT name FROM insight ORDER BY position, id")
            .unwrap();
        st.query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    // 0014's insight is renamed.
    assert_eq!(names_after(""), ["Status"]);
    // One the user renamed, or made with that name, is kept.
    assert_eq!(names_after("UPDATE insight SET name = 'Mine'"), ["Mine"]);
    assert_eq!(
        names_after(
            "UPDATE insight SET name = 'Old' WHERE id = 1;
             INSERT INTO insight (name, position, cards, created_at)
                 VALUES ('Dashboard', 2, '[]', '2026-10-01T00:00:00Z');"
        ),
        ["Old", "Dashboard"]
    );
    // A "Status" already there (any case) leaves "Dashboard" alone.
    assert_eq!(
        names_after(
            "INSERT INTO insight (name, position, cards, created_at)
                 VALUES ('STATUS', 2, '[]', '2026-10-01T00:00:00Z');"
        ),
        ["Dashboard", "STATUS"]
    );
}

#[test]
fn migration_0022_keeps_each_spending_cards_columns() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 21).unwrap();
    db.conn()
        .execute(
            "INSERT INTO spending_card (name, categories, created_at)
             VALUES ('Car', '[1]', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
    db.migrate(&clock).unwrap();
    let card = kansha_core::persistence::spending::list(db.conn()).unwrap();
    assert!(card[0].tags.is_empty());
    assert_eq!(
        card[0].columns,
        [
            kansha_core::spending::SpendingColumn::Year,
            kansha_core::spending::SpendingColumn::Month,
            kansha_core::spending::SpendingColumn::MonthlyAvg,
        ]
    );
}

#[test]
fn migration_0016_makes_auto_expenses_a_spending_card() {
    let clock = clock();
    // (cards on the first insight, the spending cards as
    // "name|accounts|categories") after the setup SQL.
    let after = |sql: &str| -> (String, Vec<String>) {
        let mut db = Db::open_in_memory_at(&clock, 15).unwrap();
        db.conn().execute_batch(sql).unwrap();
        assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
        let c = db.conn();
        assert_eq!(
            count(
                &db,
                "setting WHERE key IN ('auto_accounts', 'auto_categories')"
            ),
            0
        );
        let cards = c
            .query_row("SELECT cards FROM insight WHERE position = 1", [], |r| {
                r.get(0)
            })
            .unwrap();
        let mut st = c
            .prepare(
                "SELECT id || ' ' || name || '|' || coalesce(accounts, 'null') || '|' || categories
                 FROM spending_card ORDER BY id",
            )
            .unwrap();
        let rows = st
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        (cards, rows)
    };
    let status = r#"["net_worth","this_month","net_worth_trend","upcoming","attention"]"#;

    // Never used: no card.
    assert_eq!(after(""), (status.into(), vec![]));
    // Customized, not shown: the card keeps the choices.
    assert_eq!(
        after(
            "INSERT INTO setting (key, value) VALUES ('auto_accounts', '[3,4]');
             INSERT INTO setting (key, value) VALUES ('auto_categories', '[7]');"
        ),
        (status.into(), vec!["1 Auto Expenses|[3,4]|[7]".into()])
    );
    // Shown, never customized: in its place on each insight.
    assert_eq!(
        after(
            r#"UPDATE insight SET cards = '["net_worth","auto_expenses","attention"]';
               INSERT INTO insight (name, position, cards, created_at)
                   VALUES ('Car', 2, '["auto_expenses"]', '2026-10-01T00:00:00Z');"#
        ),
        (
            r#"["net_worth","spending:1","attention"]"#.into(),
            vec!["1 Auto Expenses|null|[]".into()]
        )
    );

    // The audit log takes spending cards and is still append-only.
    let mut db = Db::open_in_memory_at(&clock, 15).unwrap();
    db.migrate(&clock).unwrap();
    let c = db.conn();
    c.execute(
        "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
             VALUES ('2026-01-01T00:00:00Z', 'spending_card', 1, 'create', '{}', 'ui')",
        [],
    )
    .unwrap();
    assert!(c.execute("DELETE FROM audit_log", []).is_err());
    assert!(
        c.execute(
            "INSERT INTO spending_card (name, categories, created_at)
                 VALUES ('X', '{}', '2026-01-01T00:00:00Z')",
            []
        )
        .is_err()
    );
}

#[test]
fn migration_0017_adds_averaging_off_for_existing_schedules() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 16).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
                 VALUES ('C', 'checking', 'banking', 'taxable', '2026-06-30T12:00:00Z');
             INSERT INTO schedule (account_id, frequency, start_date, next_due, created_at)
                 VALUES (1, 'once', '2026-07-01', '2026-07-01', '2026-06-30T12:00:00Z');",
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let n: Option<i64> = c
        .query_row("SELECT average_of FROM schedule", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, None);
    assert!(c.execute("UPDATE schedule SET average_of = 3", []).is_ok());
    assert!(c.execute("UPDATE schedule SET average_of = 0", []).is_err());
    assert!(
        c.execute("UPDATE schedule SET average_of = 100", [])
            .is_err()
    );
}

#[test]
fn migration_0018_makes_estimates_average_their_last_three_payments() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 17).unwrap();
    let c = db.conn();
    c.execute_batch(
        "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
             VALUES ('C', 'checking', 'banking', 'taxable', '2026-06-30T12:00:00Z');
         INSERT INTO category (kind, name, created_at)
             VALUES ('expense', 'Bills', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
    let cat: i64 = c
        .query_row("SELECT max(id) FROM category", [], |r| r.get(0))
        .unwrap();
    // Schedule `id`: one line of `cents` (register sign).
    let schedule = |id: i64, amount_type: &str, mode: &str, direction: &str, cents: i64| {
        c.execute(
            "INSERT INTO schedule (id, account_id, amount_type, mode, direction, frequency,
                 start_date, next_due, created_at)
             VALUES (?1, 1, ?2, ?3, ?4, 'daily', '2026-01-01', '2026-11-01',
                 '2026-06-30T12:00:00Z')",
            rusqlite::params![id, amount_type, mode, direction],
        )
        .unwrap();
        c.execute(
            "INSERT INTO schedule_line (schedule_id, line_no, category_id, amount)
             VALUES (?1, 1, ?2, ?3)",
            rusqlite::params![id, cat, -cents],
        )
        .unwrap();
    };
    // A payment of `cents` (register sign) entered from `id` for `due`.
    let pay = |id: i64, due: &str, cents: i64, status: &str| {
        c.execute(
            "INSERT INTO txn (txn_date, status, origin, schedule_id, created_at)
             VALUES (?1, ?2, 'schedule', ?3, '2026-06-30T12:00:00Z')",
            rusqlite::params![due, status, id],
        )
        .unwrap();
        let txn = c.last_insert_rowid();
        c.execute(
            "INSERT INTO posting (txn_id, line_no, account_id, amount) VALUES (?1, 1, 1, ?2)",
            rusqlite::params![txn, cents],
        )
        .unwrap();
        c.execute(
            "INSERT INTO posting (txn_id, line_no, category_id, amount) VALUES (?1, 2, ?2, ?3)",
            rusqlite::params![txn, cat, -cents],
        )
        .unwrap();
        c.execute(
            "INSERT INTO schedule_occurrence (schedule_id, due_date, status, txn_id)
             VALUES (?1, ?2, 'entered', ?3)",
            rusqlite::params![id, due, txn],
        )
        .unwrap();
    };
    // 1: the last 3 of 4, a void one left out: (100.00 + 100.01 + 100.03) / 3.
    schedule(1, "estimated", "remind", "payment", -9999);
    pay(1, "2026-06-01", -50000, "normal");
    pay(1, "2026-07-01", -10000, "normal");
    pay(1, "2026-08-01", -10001, "normal");
    pay(1, "2026-09-01", -99999, "void");
    pay(1, "2026-10-01", -10003, "normal");
    // 2 and 3: halves round to even.
    schedule(2, "estimated", "remind", "payment", -1);
    pay(2, "2026-09-01", -10000, "normal");
    pay(2, "2026-10-01", -10001, "normal");
    schedule(3, "estimated", "remind", "payment", -1);
    pay(3, "2026-09-01", -10001, "normal");
    pay(3, "2026-10-01", -10002, "normal");
    // 4: no payments yet.
    schedule(4, "estimated", "remind", "payment", -12345);
    // 5: a deposit whose payments went out.
    schedule(5, "estimated", "remind", "deposit", 500);
    pay(5, "2026-10-01", -700, "normal");
    // 6: fixed; 7: auto-entry estimate. Both left as they are.
    schedule(6, "fixed", "remind", "payment", -2500);
    schedule(7, "estimated", "auto", "payment", -2600);

    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let got = |id: i64| -> (Option<i64>, i64) {
        c.query_row(
            "SELECT s.average_of, -l.amount FROM schedule s
             JOIN schedule_line l ON l.schedule_id = s.id WHERE s.id = ?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap()
    };
    assert_eq!(got(1), (Some(3), -10001));
    assert_eq!(got(2), (Some(3), -10000));
    assert_eq!(got(3), (Some(3), -10002));
    assert_eq!(got(4), (Some(3), 0));
    assert_eq!(got(5), (Some(3), 0));
    assert_eq!(got(6), (None, -2500));
    assert_eq!(got(7), (None, -2600));
}

#[test]
fn migration_0019_adds_pending_entries_and_keeps_the_audit_log() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 18).unwrap();
    db.conn()
        .execute(
            "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
                 VALUES ('2026-01-01T00:00:00Z', 'txn', 1, 'create', '{}', 'ui')",
            [],
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    assert_eq!(count(&db, "audit_log"), 1);
    c.execute_batch(
        "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
             VALUES ('2026-01-01T00:00:00Z', 'pending_entry', 1, 'create', '{}', 'system');
         INSERT INTO entry_file (file_name, sha256, source, received_at, entry_count)
             VALUES ('a.txt', printf('%064d', 0), 'cli', '2026-01-01T00:00:00Z', 1);
         INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount,
                 account_name, category_name)
             VALUES (1, 2, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d21', '2026-01-01', 'Shell',
                 4520, 'Checking', 'Auto');",
    )
    .unwrap();
    // Still append-only.
    assert!(c.execute("DELETE FROM audit_log", []).is_err());
    // An id is received once.
    assert!(
        c.execute(
            "INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount,
                 account_name)
             VALUES (1, 3, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d21', '2026-01-01', 'X', 1, 'C')",
            [],
        )
        .is_err()
    );
    // Decided needs a time; only an approved entry has a transaction.
    assert!(
        c.execute("UPDATE pending_entry SET status = 'approved'", [])
            .is_err()
    );
    assert!(
        c.execute(
            "UPDATE pending_entry SET status = 'rejected', txn_id = NULL,
                 decided_at = '2026-01-02T00:00:00Z'",
            [],
        )
        .is_ok()
    );
}

/// One buy, in an account and security made by raw SQL, for the
/// `investment_txn` rebuilds.
fn seed_a_buy(c: &Connection) {
    c.execute_batch(
        "INSERT INTO account (name, type, account_group, tax_treatment, created_at,
                 cash_mode, mmf_mode, default_lot_method)
             VALUES ('Brokerage', 'brokerage', 'investments', 'taxable', '2026-06-30T12:00:00Z',
                 'internal', 'security', 'fifo');
         INSERT INTO security (name, type, asset_class, created_at)
             VALUES ('Fund', 'mutual_fund', 'us_equity', '2026-06-30T12:00:00Z');
         INSERT INTO txn (txn_date, origin, created_at)
             VALUES ('2026-01-01', 'manual', '2026-06-30T12:00:00Z');
         INSERT INTO investment_txn (txn_id, account_id, security_id, action, quantity, price)
             VALUES (1, 1, 1, 'buy', 10000000, 100000000);
         INSERT INTO txn (txn_date, origin, created_at)
             VALUES ('2026-01-02', 'manual', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
}

fn kept_buy(c: &Connection) -> (i64, i64, String, i64, i64) {
    c.query_row(
        "SELECT account_id, security_id, action, quantity, price
         FROM investment_txn WHERE txn_id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )
    .unwrap()
}

#[test]
fn migration_0011_accepts_a_dividend_without_a_security_and_keeps_rows() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 10).unwrap();
    seed_a_buy(db.conn());
    let dividend = "INSERT INTO investment_txn (txn_id, account_id, action)
                    VALUES (2, 1, 'dividend')";
    assert!(db.conn().execute(dividend, []).is_err());
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    assert_eq!(kept_buy(c), (1, 1, "buy".into(), 10_000_000, 100_000_000));
    assert!(c.execute(dividend, []).is_ok());
}

#[test]
fn migration_0012_accepts_a_reinvested_dividend_in_the_cash_only() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 11).unwrap();
    seed_a_buy(db.conn());
    let reinvest = |action: &str| {
        format!("INSERT INTO investment_txn (txn_id, account_id, action) VALUES (2, 1, '{action}')")
    };
    assert!(
        db.conn()
            .execute(&reinvest("reinvest_dividend"), [])
            .is_err()
    );
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    assert_eq!(kept_buy(c), (1, 1, "buy".into(), 10_000_000, 100_000_000));
    assert!(c.execute(&reinvest("reinvest_cg_long"), []).is_err());
    assert!(c.execute(&reinvest("reinvest_dividend"), []).is_ok());
}

/// An audit row, written before the `audit_log` rebuild.
const AUDIT_ROW: &str = "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
     VALUES ('2026-06-30T12:00:00Z', 'account', 7, 'create', '{\"name\":\"C\"}', 'ui')";

fn audit_insert(entity: &str) -> String {
    format!(
        "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
         VALUES ('2026-06-30T12:00:00Z', '{entity}', 1, 'create', '{{}}', 'ui')"
    )
}

/// The rebuilt log kept its row and is still append-only.
fn assert_audit_kept(c: &Connection) {
    let kept: (String, i64, String) = c
        .query_row(
            "SELECT entity, entity_id, after_json FROM audit_log WHERE id = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    assert_eq!(kept, ("account".into(), 7, "{\"name\":\"C\"}".into()));
    assert!(c.execute("UPDATE audit_log SET entity_id = 8", []).is_err());
    assert!(c.execute("DELETE FROM audit_log", []).is_err());
}

#[test]
fn migration_0020_adds_loans_and_keeps_the_audit_log() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 19).unwrap();
    db.conn().execute(AUDIT_ROW, []).unwrap();
    assert!(db.conn().execute(&audit_insert("loan"), []).is_err());
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    assert_audit_kept(c);
    assert!(c.execute(&audit_insert("loan"), []).is_ok());
    c.execute_batch(
        "INSERT INTO account (name, type, account_group, tax_treatment, created_at) VALUES
             ('Loan', 'loan', 'liabilities', 'taxable', '2026-06-30T12:00:00Z'),
             ('C', 'checking', 'banking', 'taxable', '2026-06-30T12:00:00Z');
         INSERT INTO category (kind, name, created_at)
             VALUES ('expense', 'Loan Interest', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
    let cat: i64 = c
        .query_row("SELECT max(id) FROM category", [], |r| r.get(0))
        .unwrap();
    let loan = |paying: i64| {
        c.execute(
            "INSERT INTO loan (account_id, loan_type, opening_date, original_balance,
                 length_months, compounding, frequency, paying_account_id,
                 interest_category_id)
             VALUES (1, 'auto', '2026-01-01', 1000000, 60, 'monthly', 'monthly', ?1, ?2)",
            rusqlite::params![paying, cat],
        )
    };
    assert!(loan(1).is_err(), "a loan can't pay itself");
    assert!(loan(2).is_ok());
    c.execute(
        "INSERT INTO loan_rate (loan_id, effective_date, rate)
         VALUES (1, '2026-01-01', 6000000)",
        [],
    )
    .unwrap();
    c.execute("DELETE FROM loan WHERE account_id = 1", [])
        .unwrap();
    assert_eq!(count(&db, "loan_rate"), 0, "its rates go with it");
}

#[test]
fn migration_0023_adds_retirement_distributions_or_takes_up_a_book_category() {
    let key = "SELECT id, name FROM category WHERE system_key = 'retirement_distributions'";
    let row = |c: &Connection| {
        c.query_row(key, [], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .unwrap()
    };
    let up = |sql: &str| {
        let clock = clock();
        let mut db = Db::open_in_memory_at(&clock, 22).unwrap();
        db.conn().execute_batch(sql).unwrap();
        assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
        db
    };
    let plain = up("");
    assert_eq!(row(plain.conn()).1, "Retirement Distributions");

    let income = up("INSERT INTO category (id, kind, name, created_at)
         VALUES (900, 'income', 'retirement distributions', '2026-06-30T12:00:00Z')");
    assert_eq!(row(income.conn()).0, 900);

    let expense = up("INSERT INTO category (id, kind, name, created_at)
         VALUES (900, 'expense', 'Retirement Distributions', '2026-06-30T12:00:00Z')");
    assert_eq!(row(expense.conn()).1, "Retirement Distributions (built-in)");
}

#[test]
fn migration_0021_adds_budgets_and_keeps_the_audit_log() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 20).unwrap();
    db.conn().execute(AUDIT_ROW, []).unwrap();
    assert!(db.conn().execute(&audit_insert("budget"), []).is_err());
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    assert_audit_kept(c);
    assert!(c.execute(&audit_insert("budget"), []).is_ok());
    c.execute_batch(
        "INSERT INTO category (kind, name, created_at)
             VALUES ('expense', 'Food', '2026-06-30T12:00:00Z');
         INSERT INTO budget (name, created_at) VALUES ('Home', '2026-06-30T12:00:00Z');
         INSERT INTO budget_year (budget_id, year) VALUES (1, 2026);",
    )
    .unwrap();
    let cat: i64 = c
        .query_row("SELECT max(id) FROM category", [], |r| r.get(0))
        .unwrap();
    c.execute(
        "INSERT INTO budget_category (budget_id, category_id) VALUES (1, ?1)",
        [cat],
    )
    .unwrap();
    let amount = |cents: i64| {
        c.execute(
            "INSERT INTO budget_amount (budget_id, year, category_id, month, amount)
             VALUES (1, 2026, ?1, 3, ?2)",
            [cat, cents],
        )
    };
    assert!(
        c.execute(
            "INSERT INTO budget (name, created_at) VALUES ('HOME', '2026-06-30T12:00:00Z')",
            []
        )
        .is_err(),
        "names are unique in any case"
    );
    assert!(amount(0).is_err(), "zero is not stored");
    assert!(amount(-500).is_ok(), "a refund budget may be negative");
    c.execute("DELETE FROM budget_year", []).unwrap();
    assert_eq!(
        count(&db, "budget_amount"),
        0,
        "its amounts go with the year"
    );
}

#[test]
fn migration_0024_makes_bonds_intermediate_and_keeps_securities() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 23).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO security (id, name, ticker, type, asset_class, hidden, notes, created_at)
                 VALUES (7, 'Bond Fund', 'BND', 'etf', 'bond', 1, 'n', '2026-06-30T12:00:00Z');
             INSERT INTO security (id, name, type, asset_class, created_at)
                 VALUES (8, 'Stocks', 'etf', 'us_equity', '2026-06-30T12:00:00Z');
             INSERT INTO price (security_id, price_date, price, source)
                 VALUES (7, '2026-06-30', 26000000, 'manual');",
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let rows: Vec<(i64, String, Option<String>, i64, String)> = c
        .prepare("SELECT id, asset_class, ticker, hidden, notes FROM security ORDER BY id")
        .unwrap()
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(
        rows,
        vec![
            (
                7,
                "bond_intermediate".into(),
                Some("BND".into()),
                1,
                "n".into()
            ),
            (8, "us_equity".into(), None, 0, String::new()),
        ]
    );
    assert_eq!(count(&db, "price"), 1);
    let insert = |class: &str| {
        c.execute(
            "INSERT INTO security (name, type, asset_class, created_at)
             VALUES ('New', 'bond', ?1, '2026-06-30T12:00:00Z')",
            [class],
        )
    };
    assert!(insert("bond").is_err(), "the old class is gone");
    for class in [
        "bond_short",
        "bond_long",
        "bond_intl",
        "us_small_mid",
        "emerging",
        "bond_tips",
        "bond_muni",
    ] {
        assert!(insert(class).is_ok(), "{class}");
        c.execute("DELETE FROM security WHERE name = 'New'", [])
            .unwrap();
    }
}

#[test]
fn migration_0025_adds_the_class_mix() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 24).unwrap();
    db.conn()
        .execute(
            "INSERT INTO security (id, name, type, asset_class, created_at)
             VALUES (1, 'Balanced', 'mutual_fund', 'us_equity', '2026-06-30T12:00:00Z')",
            [],
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let mix = |sec: i64, class: &str, pct: i64| {
        c.execute(
            "INSERT INTO security_class_mix (security_id, asset_class, percent) VALUES (?1, ?2, ?3)",
            rusqlite::params![sec, class, pct],
        )
    };
    assert!(mix(1, "us_equity", 60_000_000).is_ok());
    assert!(
        mix(1, "us_equity", 40_000_000).is_err(),
        "one row per class"
    );
    assert!(
        mix(1, "bond", 40_000_000).is_err(),
        "only the current classes"
    );
    assert!(mix(1, "cash", 0).is_err(), "above 0");
    assert!(mix(1, "cash", 100_000_000).is_err(), "below 100");
    assert!(mix(1, "cash", 12_345_678).is_err(), "two decimals");
    assert!(mix(9, "cash", 40_000_000).is_err(), "needs a security");
}

#[test]
fn migration_0026_gives_every_spending_card_rows_by_category() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 25).unwrap();
    db.conn()
        .execute(
            "INSERT INTO spending_card (name, categories, created_at)
             VALUES ('Car', '[1]', '2026-01-01T00:00:00Z')",
            [],
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let card = kansha_core::persistence::spending::list(db.conn()).unwrap();
    assert_eq!(
        card[0].rows_by,
        kansha_core::spending::SpendingRowsBy::Category
    );
    assert!(
        db.conn()
            .execute("UPDATE spending_card SET rows_by = 'payee'", [])
            .is_err(),
        "only category or tag"
    );
}

#[test]
fn migration_0027_accepts_529_accounts_and_adds_education_distributions() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 26).unwrap();
    let c = db.conn();
    c.execute_batch(
        "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
             VALUES ('Savings', 'savings', 'banking', 'taxable', '2026-06-30T12:00:00Z');
         INSERT INTO account (name, type, account_group, tax_treatment, cash_mode,
                 linked_cash_account_id, mmf_mode, default_lot_method, created_at)
             VALUES ('Giving', 'donor_advised_fund', 'investments', 'tax_exempt', 'linked',
                 1, 'cash', 'fifo', '2026-06-30T12:00:00Z');
         INSERT INTO category (id, kind, name, created_at)
             VALUES (900, 'income', 'Education Distributions', '2026-06-30T12:00:00Z');",
    )
    .unwrap();
    let plan = "INSERT INTO account (name, type, account_group, tax_treatment, cash_mode,
             mmf_mode, default_lot_method, created_at)
         VALUES ('529 Plan', 'education_529', 'investments', 'tax_exempt',
             'internal', 'cash', 'average', '2026-06-30T12:00:00Z')";
    assert!(c.execute(plan, []).is_err());
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    assert_eq!(count(&db, "account"), 2);
    let linked: i64 = c
        .query_row(
            "SELECT linked_cash_account_id FROM account WHERE name = 'Giving'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(linked, 1, "rows and links kept");
    c.execute(plan, []).unwrap();
    // An investment type must say how cash is held.
    assert!(
        c.execute(
            "INSERT INTO account (name, type, account_group, tax_treatment, created_at)
             VALUES ('Bad', 'education_529', 'investments', 'tax_exempt', '2026-06-30T12:00:00Z')",
            [],
        )
        .is_err()
    );
    // The book's income category of that name becomes the built-in one.
    let id: i64 = c
        .query_row(
            "SELECT id FROM category WHERE system_key = 'education_distributions'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(id, 900);

    let mut fresh = Db::open_in_memory_at(&clock, 26).unwrap();
    assert_eq!(fresh.migrate(&clock).unwrap(), LATEST_VERSION);
    let name: String = fresh
        .conn()
        .query_row(
            "SELECT name FROM category WHERE system_key = 'education_distributions'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(name, "Education Distributions");
}

#[test]
fn migration_0034_keeps_each_download_rows_bank_date_and_amount() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 33).unwrap();
    db.conn()
        .execute_batch(
            "INSERT INTO import_batch (id, source_file, format, status, created_at, committed_at)
                 VALUES (1, 'a.QFX', 'qfx', 'committed', '2026-01-01T00:00:00Z',
                         '2026-01-01T00:00:00Z');
             INSERT INTO entry_file (id, file_name, sha256, source, received_at, entry_count,
                     import_batch_id)
                 VALUES (1, 'a.QFX', printf('%064d', 0), 'ofx', '2026-01-01T00:00:00Z', 1, 1);
             INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount,
                     account_name, category_name, ofx_key, fitid)
                 VALUES (1, 1, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d21', '2026-01-02', 'Shop',
                         4520, 'Card', '', 'B|1', 'F1');",
        )
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let c = db.conn();
    let kept: (String, i64) = c
        .query_row(
            "SELECT bank_date, bank_amount FROM pending_entry",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(kept, ("2026-01-02".into(), -4520));
    // One id may name two charges now.
    c.execute(
        "INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount,
                 account_name, category_name, ofx_key, fitid, bank_date, bank_amount)
             VALUES (1, 2, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d22', '2026-01-03', 'Other',
                     100, 'Card', '', 'B|1', 'F1', '2026-01-03', -100)",
        [],
    )
    .unwrap();
}

#[test]
fn migration_0035_gives_each_decided_download_row_its_account() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 34).unwrap();
    let row = |n: i64, account: &str, status: &str, more: &str, values: &str| {
        format!(
            "INSERT INTO pending_entry (file_id, line_no, uid, txn_date, payee, amount,
                     account_name, category_name, ofx_key, fitid, bank_date, bank_amount,
                     status{more})
                 VALUES (1, {n}, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d2{n}', '2026-01-02', 'Shop',
                         100, '{account}', '', 'B|1', 'F{n}', '2026-01-02', -100, '{status}'{values});"
        )
    };
    db.conn()
        .execute_batch(&format!(
            "INSERT INTO account (id, name, type, account_group, tax_treatment, created_at)
                 VALUES (7, 'Card', 'credit_card', 'credit', 'taxable', '2026-01-01T00:00:00Z');
             INSERT INTO import_batch (id, source_file, format, status, created_at, committed_at)
                 VALUES (1, 'a.QFX', 'qfx', 'committed', '2026-01-01T00:00:00Z',
                         '2026-01-01T00:00:00Z');
             INSERT INTO entry_file (id, file_name, sha256, source, received_at, entry_count,
                     import_batch_id)
                 VALUES (1, 'a.QFX', printf('%064d', 0), 'ofx', '2026-01-01T00:00:00Z', 4, 1);
             {}{}{}{}",
            row(
                1,
                "card",
                "approved",
                ", decided_at",
                ", '2026-01-03T00:00:00Z'"
            ),
            row(
                2,
                "Old name",
                "approved",
                ", decided_at, match_account_id, match_cleared",
                ", '2026-01-03T00:00:00Z', 7, 'unmarked'"
            ),
            row(
                3,
                "Renamed",
                "approved",
                ", decided_at",
                ", '2026-01-03T00:00:00Z'"
            ),
            row(4, "Card", "pending", "", ""),
        ))
        .unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let mut stmt = db
        .conn()
        .prepare("SELECT bank_account_id, check_num FROM pending_entry ORDER BY line_no")
        .unwrap();
    let got: Vec<(Option<i64>, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let e = String::new;
    assert_eq!(
        got,
        [(Some(7), e()), (Some(7), e()), (None, e()), (None, e())]
    );
}

#[test]
fn migration_0036_makes_a_sale_on_29_february_a_year_after_the_28th_short_term() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 35).unwrap();
    // (acquired, sold, term stored)
    let sales = [
        ("2023-02-28", "2024-02-29", "long"),
        ("2023-02-27", "2024-02-29", "long"),
        ("2022-02-28", "2024-02-29", "long"),
        ("2023-02-28", "2024-03-01", "long"),
        ("2023-06-01", "2024-02-29", "short"),
    ];
    let c = db.conn();
    c.execute_batch(
        "INSERT INTO account (id, name, type, account_group, tax_treatment, created_at,
                 cash_mode, mmf_mode, default_lot_method)
             VALUES (7, 'Brokerage', 'brokerage', 'investments', 'taxable',
                 '2026-01-01T00:00:00Z', 'internal', 'cash', 'fifo');
         INSERT INTO security (id, name, type, asset_class, created_at)
             VALUES (3, 'Fund', 'etf', 'us_equity', '2026-01-01T00:00:00Z');",
    )
    .unwrap();
    for (i, (acquired, sold, term)) in sales.iter().enumerate() {
        let (buy, sell) = (i * 2 + 1, i * 2 + 2);
        c.execute_batch(&format!(
            "INSERT INTO txn (id, txn_date, origin, created_at) VALUES
                 ({buy}, '{acquired}', 'manual', '2026-01-01T00:00:00Z'),
                 ({sell}, '{sold}', 'manual', '2026-01-01T00:00:00Z');
             INSERT INTO lot (id, account_id, security_id, acquired_date, quantity,
                     cost_basis, origin_txn_id)
                 VALUES ({buy}, 7, 3, '{acquired}', 1000000, 1000, {buy});
             INSERT INTO lot_disposal (lot_id, txn_id, kind, quantity, basis, proceeds, gain, term)
                 VALUES ({buy}, {sell}, 'sale', 1000000, 1000, 1500, 500, '{term}');"
        ))
        .unwrap();
    }
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
    let mut stmt = db
        .conn()
        .prepare("SELECT term FROM lot_disposal ORDER BY id")
        .unwrap();
    let got: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(got, ["short", "long", "long", "long", "short"]);
}

/// Migration 0037: the last change's time comes from an index, and is what
/// reading the whole log gives, with the clock set back too.
#[test]
fn migration_0037_finds_the_last_change_without_reading_the_log() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 36).unwrap();
    let add = |at: &str, origin: &str| {
        format!(
            "INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
             VALUES ('{at}', 'payee', 1, 'create', '{{}}', '{origin}');"
        )
    };
    let rows = [
        add("2026-03-01T10:00:00Z", "ui"),
        add("2026-04-01T10:00:00Z", "system"),
        // The clock was set back before this one.
        add("2026-02-01T10:00:00Z", "ui"),
    ];
    db.conn().execute_batch(&rows.concat()).unwrap();
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);

    let last = |before: &str| {
        kansha_core::persistence::audit::last_change_before(db.conn(), before.parse().unwrap())
            .unwrap()
            .map(|t| t.to_string())
    };
    assert_eq!(
        last("2026-05-01T00:00:00Z").as_deref(),
        Some("2026-03-01T10:00:00Z")
    );
    assert_eq!(
        last("2026-03-01T10:00:00Z").as_deref(),
        Some("2026-02-01T10:00:00Z")
    );
    assert_eq!(last("2026-01-01T00:00:00Z"), None);

    let plan: String = db
        .conn()
        .query_row(
            "EXPLAIN QUERY PLAN
             SELECT max(at) FROM audit_log WHERE origin <> 'system' AND at < '2026-05-01T00:00:00Z'",
            [],
            |r| r.get(3),
        )
        .unwrap();
    assert!(plan.contains("audit_log_changed_at"), "{plan}");
}

/// Every row of `table` as text, in the columns it has at this version.
fn all_rows(c: &Connection, table: &str, columns: &[String]) -> Vec<String> {
    let list = columns
        .iter()
        .map(|c| format!("quote({c})"))
        .collect::<Vec<_>>()
        .join(" || ',' || ");
    c.prepare(&format!("SELECT {list} FROM {table} ORDER BY 1"))
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn columns(c: &Connection, table: &str) -> Vec<String> {
    c.prepare("SELECT name FROM pragma_table_info(?1)")
        .unwrap()
        .query_map([table], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// Run migration `to` on a database at the version before it, filled by
/// `seed`: every column of every row in `tables` is as it was. Then the
/// rest of the migrations.
fn step(to: u32, seed: &str, tables: &[&str], after: impl FnOnce(&Connection)) {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, to - 1).unwrap();
    db.conn().execute_batch(seed).unwrap();
    let before: Vec<_> = tables
        .iter()
        .map(|t| {
            let cols = columns(db.conn(), t);
            let rows = all_rows(db.conn(), t, &cols);
            assert!(!rows.is_empty(), "{t} has no rows to keep");
            (*t, cols, rows)
        })
        .collect();
    db.migrate_to(&clock, to).unwrap();
    for (t, cols, rows) in &before {
        assert_eq!(&all_rows(db.conn(), t, cols), rows, "{t}");
    }
    after(db.conn());
    assert_eq!(db.migrate(&clock).unwrap(), LATEST_VERSION);
}

/// An account, a security, a buy with its lot, a payee, an entry file from
/// the command line with a waiting entry and a split one, and a history
/// row.
const BOOK_AT_27: &str = "
    INSERT INTO account (id, name, type, account_group, tax_treatment, created_at,
            cash_mode, mmf_mode, default_lot_method)
        VALUES (1, 'IRA', 'traditional_ira', 'retirement', 'tax_deferred',
            '2026-01-01T00:00:00Z', 'internal', 'cash', 'fifo');
    INSERT INTO account (id, name, type, account_group, tax_treatment, created_at)
        VALUES (2, 'Card', 'credit_card', 'credit', 'taxable', '2026-01-01T00:00:00Z');
    INSERT INTO security (id, name, type, asset_class, created_at)
        VALUES (1, 'Fund', 'mutual_fund', 'us_equity', '2026-01-01T00:00:00Z');
    INSERT INTO payee (id, name, created_at) VALUES (1, 'Shop', '2026-01-01T00:00:00Z');
    INSERT INTO txn (id, txn_date, origin, created_at) VALUES
        (1, '2026-01-02', 'manual', '2026-01-02T00:00:00Z'),
        (2, '2026-01-03', 'manual', '2026-01-03T00:00:00Z'),
        (3, '2026-01-04', 'manual', '2026-01-04T00:00:00Z');
    INSERT INTO investment_txn (txn_id, account_id, security_id, action, quantity, price,
            commission, settle_date)
        VALUES (1, 1, 1, 'buy', 10000000, 100000000, 495, '2026-01-05');
    INSERT INTO investment_txn (txn_id, account_id, security_id, action)
        VALUES (2, 1, 1, 'dividend');
    INSERT INTO lot (id, account_id, security_id, acquired_date, quantity, cost_basis,
            origin_txn_id)
        VALUES (1, 1, 1, '2026-01-02', 10000000, 100495, 1);
    INSERT INTO entry_file (id, file_name, sha256, sender, source, received_at, archive_path,
            entry_count)
        VALUES (3, 'a.txt', printf('%064d', 0), 'phone', 'cli', '2026-01-04T00:00:00Z',
            'a.txt.age', 2);
    INSERT INTO pending_entry (id, file_id, line_no, uid, txn_date, payee, amount,
            account_name, category_name, memo, status, txn_id, decided_at)
        VALUES (5, 3, 2, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d21', '2026-01-04', 'Shop', 4520,
            'Card', 'Auto', 'tires', 'approved', 3, '2026-01-05T00:00:00Z');
    INSERT INTO pending_entry (id, file_id, line_no, uid, txn_date, payee, amount, account_name)
        VALUES (6, 3, 3, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d22', '2026-01-04', 'Market', 300,
            'Card');
    INSERT INTO pending_split (entry_id, line_no, amount, category_name)
        VALUES (6, 1, 100, 'Food'), (6, 2, 200, 'Auto');
    INSERT INTO audit_log (at, entity, entity_id, action, after_json, origin)
        VALUES ('2026-06-30T12:00:00Z', 'account', 7, 'create', '{\"name\":\"C\"}', 'ui');
    INSERT INTO import_batch (id, source_file, format, status, created_at, committed_at)
        VALUES (1, 'a.QFX', 'qfx', 'committed', '2026-01-05T00:00:00Z', '2026-01-05T00:00:00Z');
";

/// A card download's file and row, as 0029 stores them.
const DOWNLOAD_AT_29: &str = "
    INSERT INTO entry_file (id, file_name, sha256, source, received_at, entry_count,
            import_batch_id)
        VALUES (4, 'a.QFX', printf('%064d', 1), 'ofx', '2026-01-05T00:00:00Z', 1, 1);
    INSERT INTO pending_entry (id, file_id, line_no, uid, txn_date, payee, amount,
            account_name, category_name, ofx_key, fitid, status, txn_id, decided_at)
        VALUES (7, 4, 1, '1b4e28ba-2fa1-4d2a-9c3e-0f6a8b7c5d23', '2026-01-05', 'SHOP 12', 4520,
            'Card', '', 'B|1', 'F1', 'approved', 3, '2026-01-06T00:00:00Z');
";

#[test]
fn migration_0028_accepts_a_qcd_and_keeps_investment_rows() {
    let qcd = "INSERT INTO investment_txn (txn_id, account_id, action) VALUES (3, 1, 'qcd')";
    let old = Db::open_in_memory_at(&clock(), 27).unwrap();
    old.conn().execute_batch(BOOK_AT_27).unwrap();
    assert!(old.conn().execute(qcd, []).is_err());
    step(28, BOOK_AT_27, &["investment_txn", "lot"], |c| {
        c.execute(qcd, []).unwrap();
        // A QCD is cash: never with a security.
        assert!(
            c.execute(
                "UPDATE investment_txn SET security_id = 1 WHERE txn_id = 3",
                []
            )
            .is_err()
        );
        // Deleting a transaction still takes its investment row along.
        c.execute("DELETE FROM txn WHERE id = 3", []).unwrap();
        assert_eq!(all_rows(c, "investment_txn", &["txn_id".into()]).len(), 2);
    });
}

#[test]
fn migration_0029_keeps_entry_files_and_accepts_a_download() {
    let kept = ["entry_file", "pending_entry", "pending_split"];
    step(29, BOOK_AT_27, &kept, |c| {
        c.execute_batch(DOWNLOAD_AT_29).unwrap();
        // Only a download has an import, and it must have one.
        for bad in [
            "UPDATE entry_file SET import_batch_id = 1 WHERE id = 3",
            "UPDATE entry_file SET import_batch_id = NULL WHERE id = 4",
        ] {
            assert!(c.execute(bad, []).is_err(), "{bad}");
        }
        // The entries still name their file.
        assert!(
            c.execute("DELETE FROM entry_file WHERE id = 3", [])
                .is_err()
        );
    });
}

#[test]
fn migration_0030_adds_a_match_and_keeps_download_rows() {
    let seed = format!("{BOOK_AT_27}{DOWNLOAD_AT_29}");
    step(30, &seed, &["pending_entry", "entry_file"], |c| {
        let matched = "UPDATE pending_entry SET match_account_id = 2, match_cleared = 'unmarked'";
        c.execute(&format!("{matched} WHERE id = 7"), []).unwrap();
        // Only a download's approved row is a match.
        assert!(c.execute(&format!("{matched} WHERE id = 5"), []).is_err());
    });
}

#[test]
fn migration_0031_adds_the_amount_before_a_match() {
    let seed = format!(
        "{BOOK_AT_27}{DOWNLOAD_AT_29}
         UPDATE pending_entry SET match_account_id = 2, match_cleared = 'cleared' WHERE id = 7;"
    );
    step(31, &seed, &["pending_entry"], |c| {
        let was = "UPDATE pending_entry SET match_amount_was = -4500 WHERE id =";
        c.execute(&format!("{was} 7"), []).unwrap();
        assert!(c.execute(&format!("{was} 5"), []).is_err());
    });
}

#[test]
fn migration_0032_adds_payee_rules_and_keeps_the_audit_log() {
    let seed = format!("{BOOK_AT_27}{DOWNLOAD_AT_29}");
    step(32, &seed, &["audit_log", "pending_entry", "payee"], |c| {
        assert_audit_kept(c);
        c.execute(&audit_insert("payee_rule"), []).unwrap();
        let rule = "INSERT INTO payee_rule (match_kind, pattern, payee_id, created_at)
                    VALUES ('contains', 'SHOP', 1, '2026-01-06T00:00:00Z')";
        c.execute(rule, []).unwrap();
        // A payee with a rule is in use; a pattern is used once.
        assert!(c.execute("DELETE FROM payee WHERE id = 1", []).is_err());
        assert!(c.execute(&rule.replace("SHOP", "shop"), []).is_err());
    });
}

#[test]
fn migration_0033_keeps_an_imports_rows_and_takes_its_ids() {
    let seed = format!("{BOOK_AT_27}{DOWNLOAD_AT_29}");
    let kept = ["import_batch", "txn", "pending_entry", "investment_txn"];
    step(33, &seed, &kept, |c| {
        let id = "INSERT INTO import_fitid (ofx_key, fitid, import_batch_id, txn_id)
                  VALUES ('B|1', 'F1', 1, 2)";
        c.execute(id, []).unwrap();
        // The same id under two rows is allowed; a deleted entry is let go.
        c.execute(id, []).unwrap();
        c.execute("DELETE FROM txn WHERE id = 2", []).unwrap();
        assert_eq!(
            all_rows(c, "import_fitid", &["ifnull(txn_id, 0)".into()]),
            ["0", "0"]
        );
        assert!(c.execute(&id.replace("1, 2)", "9, 1)"), []).is_err());
    });
}

/// The two tables as a development build made them before 0.90.0: the same
/// but for four asset classes (#168).
fn draft_class_tables() -> String {
    let released = Db::open_in_memory_at(&clock(), 37).unwrap();
    let mut sql = "DROP TABLE security_class_mix; DROP TABLE security;".to_string();
    for table in ["security", "security_class_mix"] {
        let mut made: String = released
            .conn()
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                [table],
                |r| r.get(0),
            )
            .unwrap();
        for class in NOT_IN_DRAFT {
            let quoted = format!("'{class}',");
            assert!(made.contains(&quoted), "{table}: {class}");
            made = made.replace(&quoted, "");
        }
        sql.push_str(&made);
        sql.push(';');
    }
    sql
}

const NOT_IN_DRAFT: [&str; 4] = ["us_small_mid", "emerging", "bond_tips", "bond_muni"];

/// Securities with every column filled, a mix, a price and a lot, and a
/// deleted security whose id was the highest.
const SECURITIES_AT_37: &str = "
    INSERT INTO account (id, name, type, account_group, tax_treatment, created_at,
            cash_mode, mmf_mode, default_lot_method)
        VALUES (1, 'IRA', 'traditional_ira', 'retirement', 'tax_deferred',
            '2026-01-01T00:00:00Z', 'internal', 'cash', 'fifo');
    INSERT INTO security (id, name, ticker, type, asset_class, cusip, default_lot_method,
            hidden, notes, created_at) VALUES
        (3, 'Balanced', 'BAL', 'mutual_fund', 'us_equity', '123456789', 'hifo', 1, 'n',
            '2026-01-01T00:00:00Z'),
        (5, 'CD', NULL, 'cd', 'cash', NULL, NULL, 0, '', '2026-01-02T00:00:00Z'),
        (9, 'Deleted', NULL, 'other', 'other', NULL, NULL, 0, '', '2026-01-03T00:00:00Z');
    DELETE FROM security WHERE id = 9;
    INSERT INTO security_class_mix (security_id, asset_class, percent)
        VALUES (3, 'us_equity', 60000000), (3, 'bond_intermediate', 40000000);
    INSERT INTO price (security_id, price_date, price, source)
        VALUES (3, '2026-06-30', 26000000, 'manual');
    INSERT INTO txn (id, txn_date, origin, created_at)
        VALUES (1, '2026-01-02', 'manual', '2026-01-02T00:00:00Z');
    INSERT INTO lot (id, account_id, security_id, acquired_date, quantity, cost_basis,
            origin_txn_id)
        VALUES (1, 1, 3, '2026-01-02', 10000000, 100495, 1);
";

#[test]
fn migration_0038_gives_a_draft_book_every_asset_class_and_keeps_rows() {
    let schema_issues = |c: &Connection| {
        kansha_core::integrity::schema_differences(c)
            .unwrap()
            .into_iter()
            .map(|i| i.detail)
            .collect::<Vec<_>>()
    };
    let draft = format!("{}{SECURITIES_AT_37}", draft_class_tables());
    let insert = |class: &str| {
        format!(
            "INSERT INTO security (name, type, asset_class, created_at)
             VALUES ('New {class}', 'etf', '{class}', '2026-06-30T12:00:00Z')"
        )
    };

    // What the draft book does before.
    let old = Db::open_in_memory_at(&clock(), 37).unwrap();
    old.conn().execute_batch(&draft).unwrap();
    assert_eq!(
        schema_issues(old.conn()),
        [
            "the table security is not as Kansha makes it",
            "the table security_class_mix is not as Kansha makes it",
        ]
    );
    for class in NOT_IN_DRAFT {
        assert!(old.conn().execute(&insert(class), []).is_err(), "{class}");
    }

    let kept = ["security", "security_class_mix", "price", "lot"];
    for (book, seed) in [("draft", draft.as_str()), ("released", SECURITIES_AT_37)] {
        step(38, seed, &kept, |c| {
            assert_eq!(schema_issues(c), Vec::<String>::new(), "{book}");
            for class in NOT_IN_DRAFT {
                c.execute(&insert(class), []).unwrap();
                c.execute(
                    "INSERT INTO security_class_mix (security_id, asset_class, percent)
                     VALUES (5, ?1, 10000000)",
                    [class],
                )
                .unwrap();
            }
            // The id of the deleted security is not given out again.
            let first: i64 = c
                .query_row(
                    "SELECT min(id) FROM security WHERE name LIKE 'New %'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(first, 10, "{book}");
            // Prices, lots and mixes still name their security.
            assert!(c.execute("DELETE FROM security WHERE id = 3", []).is_err());
        });
    }
}

/// Books applied before the column keep no fingerprint; this migration and
/// later ones record theirs.
#[test]
fn migration_0039_keeps_the_record_and_adds_fingerprints() {
    let clock = clock();
    let mut db = Db::open_in_memory_at(&clock, 38).unwrap();
    let cols = ["version", "description", "applied_at"].map(str::to_owned);
    let before = all_rows(db.conn(), "schema_version", &cols);
    db.migrate(&clock).unwrap();
    let after = all_rows(db.conn(), "schema_version", &cols);
    assert_eq!(after.len(), MIGRATIONS.len());
    assert!(before.iter().all(|r| after.contains(r)));
    let stored: Vec<(u32, Option<String>)> = db
        .conn()
        .prepare("SELECT version, fingerprint FROM schema_version ORDER BY version")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for ((version, fingerprint), m) in stored.iter().zip(MIGRATIONS) {
        let want = (*version >= 39).then(|| m.fingerprint());
        assert_eq!(*fingerprint, want, "migration {version}");
    }
}

/// #169: a book that went through a draft of a migration is found, also
/// when its tables look right and after an upgrade.
#[test]
fn a_book_from_a_draft_migration_is_named() {
    let db = db();
    let issues = || kansha_core::integrity::schema_differences(db.conn()).unwrap();
    assert_eq!(issues(), []);
    db.conn()
        .execute(
            "UPDATE schema_version SET fingerprint = ?1 WHERE version = 39",
            ["0".repeat(64)],
        )
        .unwrap();
    let found = issues();
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(
        found[0].detail,
        "migration 39 (migration fingerprints) was changed after it was applied to this book"
    );
}

/// Every migration's fingerprint. Only ever add a line, for a new
/// migration, in the commit that adds it.
const FROZEN: &[(u32, &str)] = &[
    (
        1,
        "053137cf275e93679e000ae076e79feaa5d5af7a84193a29463f78b7af02fcf1",
    ),
    (
        2,
        "efb05c2cee76429943d7df6e09b5be933e5703227eab29da126a6f77a7a280b4",
    ),
    (
        3,
        "56c18301607f19b5cc1af411671c289cb6a2eb291d7afa83d7f1baf1ac8d60e1",
    ),
    (
        4,
        "d995de72dbb9f94680467be3a582b866a16eb76e1c4b0a5213df31ce7ee5f112",
    ),
    (
        5,
        "da992339782aceeafdb6931d111840372f25660860203aca15214bcfe83b79ab",
    ),
    (
        6,
        "7497aa71ab364075a82a51df1f6959f7be4b47f93aa9abdaba48b68929f7d5c8",
    ),
    (
        7,
        "bbded0089172f04519efde367d00416f89142b24517db10722fd57502902a7b6",
    ),
    (
        8,
        "e7d2c7213410227ca5b8514a1b3d8d04dd66e9f425d9265c6704ca618c369d3a",
    ),
    (
        9,
        "49c232caa3ce77e523c1de47496a448aa64f715a35ebbc94e08c6d07e496ee18",
    ),
    (
        10,
        "82c232319cf394864f6263ba23e6035c84f08a2132e38830f569e606b2d3d085",
    ),
    (
        11,
        "096747211f4fca767dfdfa111c0500e0c5e7901a8f3dcaad78652ba242739787",
    ),
    (
        12,
        "07da11edc05c118d2e9ed79212ea8601d980914f921210b24f567dda651407ae",
    ),
    (
        13,
        "a6bb9f687cb5a843e20db18f4748a8168bb4bb7c849fb157a0ac292cf363be5a",
    ),
    (
        14,
        "5de5204a7eb935904d3f313eee5bee9ee16aa49d87aea316fab3215a135862e6",
    ),
    (
        15,
        "89798039883f19c912912d9f67d35e253c37b39f39c36f630c8c1b28462c0533",
    ),
    (
        16,
        "b28b9c87c2d474f9a2599df7fca53467a4b4b5a7552afb9359f1ebe684f46b79",
    ),
    (
        17,
        "47184ae810a5b14ebee0338aee6afdf02f034c9a5ae9ae5f44057f376e2f864e",
    ),
    (
        18,
        "858fd5529caa7a75b6cab4592d14be7eeb1ae66893b1d11bd1ec44802069f3c6",
    ),
    (
        19,
        "300013ba255d73af1301ce2a8ff5dc5fc1ee166e13373fa9a897f4bed197503b",
    ),
    (
        20,
        "29818de016fbc1099d00630c7b32517ebd2f676836c15b5086142a5cd1453c5d",
    ),
    (
        21,
        "fbe99c8f364ac1252d48106683bc474ea56300e4b75536f7fb38c658dab265cf",
    ),
    (
        22,
        "fff9b4bdc9da42103794aaabe721c0e1dd76f54d082c19136f835a8bc8376940",
    ),
    (
        23,
        "874b07f2b176eeb5c787b43fda303d291841f2b7aaf92d08ea03cd58207d1e72",
    ),
    (
        24,
        "920db9fbf0d002622a1ce3610732b52bf91ff872ed32073a68ddf7604f47409b",
    ),
    (
        25,
        "820ba1fb6e6bd917e1da7310d2c5385909662a49222210cc80bca08371a23be5",
    ),
    (
        26,
        "885043fdf49816da27d184766a670c3bca00d39c9930f4644ba32546c944a754",
    ),
    (
        27,
        "21b0294577f24c4b1a39542c896ead67e1b7ab8901117613d17c3285b1060ff1",
    ),
    (
        28,
        "c3c4c74c11543de36682083604fde4dc86e552f9adb1c87fdf48a9762bd8acfb",
    ),
    (
        29,
        "145d4de413dbf75d33895b7c4ad507266967fcb531e202494f85b10c6eaca348",
    ),
    (
        30,
        "fce45de4d9d258ec894d42c136b5e67760c5fc2b3a2ad7cfa2e7780d06a0a22f",
    ),
    (
        31,
        "50a6ca0ddfc3c62e63475751b5d4c48e0e3cd3086a59a076755e67be7caf381b",
    ),
    (
        32,
        "b27b832fa8cbea968b16ae0a73e09f5f4267703c036f29f7574fe861e401dee3",
    ),
    (
        33,
        "8292d089cf8cae8421411cdff8fa19679dddde0229bde11b5bccd30859101da7",
    ),
    (
        34,
        "7a3f74f60e1d157726143085380b6da887caee8a62d2b160ebd0cd52370a37bd",
    ),
    (
        35,
        "8d9ac50dcd11c16067f02f5b33cf9f57c66f61b61f05d05ac4c23b6a42322245",
    ),
    (
        36,
        "2e25503ea37ed499fb5d9c560f464fd2b0b6a7e75f44d2a1bc440b69a51907e1",
    ),
    (
        37,
        "022ab5b02a2ea4e228a0c79c143d9f5468fb126fb278d3a16240de8d65d5e07b",
    ),
    (
        38,
        "ace7baa796f30e898ef46394bfb69aad190be10183cdc4c5b32b09cd03981136",
    ),
    (
        39,
        "22c0d8d59ce0f6935215f94431451dd4638eb33ca6b5a952ab6c03a554d1c9bd",
    ),
];

/// TEST-100, #169: a migration is frozen once it is committed.
#[test]
fn no_migration_was_edited_or_removed() {
    for (i, (version, fingerprint)) in FROZEN.iter().enumerate() {
        assert_eq!(*version as usize, i + 1, "a line of FROZEN is missing");
        let m = MIGRATIONS
            .get(i)
            .unwrap_or_else(|| panic!("migration {version} was removed; put it back"));
        assert_eq!(
            m.fingerprint(),
            *fingerprint,
            "migration {version} ({}) was edited. Books have already gone through it as it \
             was: undo the edit and add a new migration. Do not update FROZEN.",
            m.description
        );
    }
    if let Some(m) = MIGRATIONS.get(FROZEN.len()) {
        panic!(
            "migration {} is not in FROZEN; if it is finished, add ({}, \"{}\")",
            m.version,
            m.version,
            m.fingerprint()
        );
    }
}

/// TEST-100: a new migration needs a test named `migration_NNNN_…` here.
#[test]
fn every_migration_has_a_test() {
    let here = include_str!("migrations.rs");
    for m in MIGRATIONS {
        assert!(
            here.contains(&format!("\nfn migration_{:04}_", m.version)),
            "migration {} ({}) has no test",
            m.version,
            m.description
        );
    }
}
