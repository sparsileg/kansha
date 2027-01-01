//! Books and backups made by earlier releases still open (D-110, BAK-070,
//! #128). An update of SQLCipher, `age` or the zip crates must not lock
//! anyone out, and a round trip with the new version alone cannot show it.
//!
//! `fixtures/book-0.108.0` was written by that release's versions (rusqlite
//! 0.40, age 0.12, zip 7): the sample data under the passphrase "secret".
//! Never write it again with newer ones.

use std::path::{Path, PathBuf};

use kansha_core::backup;
use kansha_core::book::{self, BookFiles, BookState};
use kansha_core::persistence::migrate::LATEST_VERSION;
use kansha_core::security::Passphrase;
use kansha_core::{Db, integrity};

use crate::fixture::clock;

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/book-0.108.0")
}

/// A copy of the book, so the test never writes to the fixture.
fn book_copy(dir: &Path) -> BookFiles {
    let files = BookFiles::in_folder(dir);
    std::fs::copy(fixture().join("book.bin"), &files.db).unwrap();
    std::fs::copy(fixture().join("book.key"), &files.key).unwrap();
    files
}

/// Transactions, postings, and the postings' absolute sum in cents.
fn totals(db: &Db) -> (i64, i64, i64) {
    db.conn()
        .query_row(
            "SELECT (SELECT count(*) FROM txn), count(*), sum(abs(amount)) FROM posting",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap()
}

const TOTALS: (i64, i64, i64) = (269, 546, 51_966_532);

#[test]
fn a_book_made_by_0_108_0_opens() {
    let dir = tempfile::tempdir().unwrap();
    let files = book_copy(dir.path());
    assert_eq!(book::state(&files).unwrap(), BookState::Locked);
    let mut open = book::unlock(&files, Some(&Passphrase::for_tests("secret"))).unwrap();
    open.db.migrate(&clock()).unwrap();
    assert!(integrity::check(open.db.conn()).unwrap().is_clean());
    assert_eq!(totals(&open.db), TOTALS);
}

/// FA-41: a book that came through the migrations from any version has
/// the schema of a new one, so the check says nothing about it.
#[test]
fn a_book_upgraded_from_any_version_passes_the_schema_check() {
    for version in 1..=LATEST_VERSION {
        let mut db = Db::open_in_memory_at(&clock(), version).unwrap();
        // Before the upgrade too: its backup is checked as it is opened.
        assert_eq!(schema_issues(&db), Vec::<String>::new(), "at {version}");
        db.migrate(&clock()).unwrap();
        assert_eq!(schema_issues(&db), Vec::<String>::new(), "from {version}");
    }
}

fn schema_issues(db: &Db) -> Vec<String> {
    integrity::schema_differences(db.conn())
        .unwrap()
        .into_iter()
        .map(|i| i.detail)
        .collect()
}

#[test]
fn a_backup_made_by_0_108_0_restores() {
    let dir = tempfile::tempdir().unwrap();
    let files = book_copy(dir.path());
    let pass = Passphrase::for_tests("secret");
    let opened = backup::open(&fixture().join("backup.zip"), Some(&pass), &clock()).unwrap();
    assert!(opened.integrity.is_clean());
    book::restore(&files, &mut None, &opened, &clock()).unwrap();
    let restored = book::unlock(&files, Some(&pass)).unwrap();
    assert_eq!(totals(&restored.db), TOTALS);
}
