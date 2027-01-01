//! Integration tests against a real SQLite database (TEST-040, TEST-100).
//!
//! Every test starts from `fixture::db()`: a fresh in-memory database with
//! all migrations applied and a fixed clock.

// Test helpers outside #[test] fns panic on setup failure by design.
#![allow(clippy::unwrap_used)]

mod attention;
mod backup;
mod bank_import;
mod bank_statements;
mod budgets;
mod cash_between_investments;
mod cash_payee;
mod compare;
mod copy_carry;
mod encryption;
mod entries;
mod export;
mod fidelity_import;
mod find_replace;
mod fixture;
mod fx;
mod import;
mod input_checks;
mod insights;
mod integrity;
mod invest;
mod ipc_json;
mod ledger;
mod loans;
mod migrations;
mod move_txn;
mod new_book;
mod no_passphrase;
mod older_versions;
mod perf;
mod performance;
mod qcd;
mod qfx_import;
mod reconcile;
mod register;
mod report_snapshots;
mod reports;
mod repositories;
mod roth_conversion;
mod schedule;
mod schema;
mod sheltered_income;
mod standard_categories;
mod true_up;
mod undo;
mod vanguard_import;
