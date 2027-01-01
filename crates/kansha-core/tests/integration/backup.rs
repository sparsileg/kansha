//! Backup, restore, first-run setup, and the restore drill (BAK-010 …
//! BAK-080, SECU-010 … SECU-090, §20.3).

use std::io::Read;
use std::path::Path;

use kansha_core::accounts::{AccountFields, AccountType};
use kansha_core::backup::{self, BackupKind};
use kansha_core::book::{self, BookFiles, BookState};
use kansha_core::categories::SystemCategory;
use kansha_core::ledger::{self, Entry, Target};
use kansha_core::persistence::{accounts, categories};
use kansha_core::security::Passphrase;
use kansha_core::{Db, Error, Origin};

use crate::encryption::{fingerprint, sample_db};
use crate::fixture::{clock, date};

fn pass(s: &str) -> Passphrase {
    Passphrase::for_tests(s)
}

/// A new encrypted book in `dir` filled with the sample data.
fn sample_book(dir: &Path) -> (BookFiles, book::OpenBook) {
    let files = BookFiles::in_folder(dir);
    // Build the sample unencrypted, then convert: the same path setup
    // takes for the prototype database.
    drop(sample_db(Some(&files.db)));
    assert_eq!(book::state(&files).unwrap(), BookState::Unencrypted);
    let open = book::convert(&files, &pass("secret"), &clock()).unwrap();
    (files, open)
}

fn backup_now(open: &mut book::OpenBook, folder: &Path, kind: BackupKind) -> backup::Written {
    backup::write(
        &mut open.db,
        open.key_file.as_ref(),
        folder,
        "kansha",
        kind,
        "0.1.0",
        &clock(),
    )
    .unwrap()
}

/// One more transaction in the first account.
fn add_txn(db: &mut Db) {
    let clock = clock();
    let first = accounts::list(db.conn()).unwrap()[0].id;
    let opening = categories::system(db.conn(), SystemCategory::OpeningBalance)
        .unwrap()
        .id;
    let amount = "12.34".parse().unwrap();
    let entry =
        Entry::new(first, date("2026-06-29"), amount).line(Target::Category(opening), amount);
    db.write(&clock, Origin::Ui, |tx| ledger::create_entry(tx, &entry))
        .unwrap();
}

#[test]
fn setup_creates_an_encrypted_empty_book() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    assert_eq!(book::state(&files).unwrap(), BookState::New);
    let open = book::create(&files, Some(&pass("p")), &clock()).unwrap();
    assert!(!open.db.needs_migration().unwrap());
    drop(open);
    assert_eq!(book::state(&files).unwrap(), BookState::Locked);
    assert!(
        !std::fs::read(&files.db)
            .unwrap()
            .starts_with(b"SQLite format 3")
    );
    assert_eq!(
        book::unlock(&files, Some(&pass("wrong"))).unwrap_err(),
        Error::WrongPassphrase
    );
    book::unlock(&files, Some(&pass("p"))).unwrap();
    // Setup never runs over an existing book.
    assert!(book::create(&files, Some(&pass("p")), &clock()).is_err());
}

#[test]
fn convert_keeps_every_row_and_removes_the_plain_file() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    let expected = fingerprint(&sample_db(Some(&files.db)));
    let open = book::convert(&files, &pass("secret"), &clock()).unwrap();
    assert_eq!(fingerprint(&open.db), expected);
    drop(open);
    assert_eq!(book::state(&files).unwrap(), BookState::Locked);
    let raw = std::fs::read(&files.db).unwrap();
    assert!(!raw.starts_with(b"SQLite format 3"));
    assert!(!String::from_utf8_lossy(&raw).contains("Later Parent"));
    let names: Vec<String> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| !n.ends_with("-wal") && !n.ends_with("-shm"))
        .collect();
    let mut names = names;
    names.sort();
    assert_eq!(names, vec!["kansha.db", "kansha.key", "kansha.lock"]);
    let again = book::unlock(&files, Some(&pass("secret"))).unwrap();
    assert_eq!(fingerprint(&again.db), expected);
}

#[test]
fn key_missing_is_its_own_state() {
    let dir = tempfile::tempdir().unwrap();
    let (files, open) = sample_book(dir.path());
    drop(open);
    std::fs::remove_file(&files.key).unwrap();
    assert_eq!(book::state(&files).unwrap(), BookState::KeyMissing);
    assert!(matches!(
        book::unlock(&files, Some(&pass("secret"))),
        Err(Error::Io(_))
    ));
}

#[test]
fn backup_round_trips_and_needs_the_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    assert_eq!(w.integrity_issues, 0);
    assert_eq!(w.path.parent(), Some(out.path()));
    assert_eq!(
        backup::parse_file_name("kansha", &w.path.file_name().unwrap().to_string_lossy()),
        Some((clock_now(), BackupKind::Manual))
    );
    assert_eq!(backup::read_manifest(&w.path).unwrap(), w.manifest);

    // Nothing financial readable in the file.
    let raw = std::fs::read(&w.path).unwrap();
    let text = String::from_utf8_lossy(&raw);
    assert!(!text.contains("Later Parent"));
    assert!(!text.contains("SQLite format 3"));
    assert!(!text.contains("AGE-SECRET-KEY"));

    assert_eq!(
        backup::open(&w.path, Some(&pass("nope")), &clock()).unwrap_err(),
        Error::WrongPassphrase
    );
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    assert!(opened.integrity.is_clean());
    assert_eq!(fingerprint(&opened.db), fingerprint(&open.db));
}

/// A backup in steps (the app holds the book's lock only to take and to
/// record): it holds the book as it was when taken, and a change made
/// meanwhile is kept in the book but not in the backup.
#[test]
fn a_backup_in_steps_holds_the_book_as_taken() {
    use kansha_core::settings;
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let before = fingerprint(&open.db);
    let taken =
        backup::Taken::take(&mut open.db, open.key_file.as_ref(), Some(out.path())).unwrap();
    add_txn(&mut open.db);
    let done = taken
        .finish("kansha", BackupKind::Timeout, "0.1.0", &clock())
        .unwrap();
    assert_eq!(done.written.integrity_issues, 0);
    assert_eq!(done.written.path.parent(), Some(out.path()));
    assert_eq!(
        settings::backup_status(open.db.conn()).unwrap().last_at,
        None
    );
    backup::record(&mut open.db, &done, &clock()).unwrap();
    assert_eq!(
        settings::backup_status(open.db.conn()).unwrap().last_at,
        Some(done.written.manifest.created_at)
    );

    let opened = backup::open(&done.written.path, Some(&pass("secret")), &clock()).unwrap();
    assert_eq!(fingerprint(&opened.db), before);
    assert_ne!(fingerprint(&open.db), before);
}

fn clock_now() -> kansha_core::Timestamp {
    use kansha_core::Clock;
    clock().now()
}

#[test]
fn backups_never_overwrite() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let a = backup_now(&mut open, out.path(), BackupKind::Close);
    let b = backup_now(&mut open, out.path(), BackupKind::Close);
    assert_ne!(a.path, b.path);
    assert!(a.path.exists() && b.path.exists());
}

#[test]
fn missing_backup_folder_is_refused_and_nothing_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let missing = dir.path().join("gone");
    let err = backup::write(
        &mut open.db,
        open.key_file.as_ref(),
        &missing,
        "kansha",
        BackupKind::Close,
        "0.1.0",
        &clock(),
    )
    .unwrap_err();
    assert!(matches!(err, Error::Io(_)));
    assert!(!missing.exists());
}

#[test]
fn damaged_backup_is_detected_without_the_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    let mut raw = std::fs::read(&w.path).unwrap();
    // Flip a byte in the middle: inside the encrypted database entry.
    let mid = raw.len() / 2;
    raw[mid] ^= 0xff;
    std::fs::write(&w.path, &raw).unwrap();
    assert!(matches!(
        backup::read_manifest(&w.path),
        Err(Error::Invalid(_))
    ));
    std::fs::write(&w.path, b"not a zip").unwrap();
    assert!(matches!(
        backup::read_manifest(&w.path),
        Err(Error::Invalid(_))
    ));
}

/// The restore drill (§20.3, BAK-070): back up, change the book, compare,
/// restore, and get exactly the backed-up data under the backup's
/// passphrase.
#[test]
fn restore_drill() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    let backed_up = fingerprint(&open.db);

    // Newer data in the current book: one more transaction, a renamed
    // account, and a new account.
    add_txn(&mut open.db);
    let first = accounts::list(open.db.conn()).unwrap()[0].clone();
    let mut renamed = first.fields.clone();
    renamed.name = "Renamed".into();
    open.db
        .write(&clock(), Origin::Ui, |tx| {
            accounts::update(tx, first.id, &renamed)?;
            accounts::insert(tx, &AccountFields::new("Newer", AccountType::Savings))
        })
        .unwrap();

    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    let cmp = backup::compare(&opened.db, opened.manifest.created_at, Some(&open.db)).unwrap();
    assert_eq!(cmp.backup_created_at, w.manifest.created_at);
    let row = cmp.rows.iter().find(|r| r.account == first.id).unwrap();
    let (b, c) = (row.backup.as_ref().unwrap(), row.current.as_ref().unwrap());
    assert!(row.differs);
    assert_eq!(c.txns, b.txns + 1);
    assert_eq!(
        c.value,
        b.value.checked_add("12.34".parse().unwrap()).unwrap()
    );
    assert_eq!(c.name, "Renamed");
    let last = cmp.rows.last().unwrap();
    assert!(last.backup.is_none());
    assert_eq!(last.current.as_ref().unwrap().name, "Newer");
    let unchanged = cmp.rows.iter().filter(|r| !r.differs).count();
    assert_eq!(unchanged, cmp.rows.len() - 2);

    // Restore: back up the current book first, close it, install.
    let before = backup_now(&mut open, out.path(), BackupKind::Restore);
    let current = fingerprint(&open.db);
    let mut book = Some(open);
    let aside = book::restore(&files, &mut book, &opened, &clock()).unwrap();
    assert_eq!(aside, None, "an open book has its backup");
    assert_eq!(fingerprint(&book.as_ref().unwrap().db), backed_up);
    drop(book);
    let again = book::unlock(&files, Some(&pass("secret"))).unwrap();
    assert_eq!(fingerprint(&again.db), backed_up);
    drop(again);

    // The pre-restore backup holds the newer data.
    let undo = backup::open(&before.path, Some(&pass("secret")), &clock()).unwrap();
    assert_eq!(fingerprint(&undo.db), current);
}

#[test]
fn restore_on_another_computer_with_no_book() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Close);
    let expected = fingerprint(&open.db);

    let elsewhere = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(elsewhere.path());
    assert_eq!(book::state(&files).unwrap(), BookState::New);
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    let cmp = backup::compare(&opened.db, opened.manifest.created_at, None).unwrap();
    assert!(cmp.rows.iter().all(|r| r.current.is_none() && r.differs));
    assert_eq!(cmp.current_last_change, None);
    let mut restored = None;
    book::restore(&files, &mut restored, &opened, &clock()).unwrap();
    assert_eq!(fingerprint(&restored.unwrap().db), expected);
}

#[test]
fn restore_gives_a_new_database_key() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    let old_key = book::show_key(open.keys().unwrap(), &pass("secret")).unwrap();
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    drop(open);
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    let mut restored = None;
    book::restore(&files, &mut restored, &opened, &clock()).unwrap();
    let new_key = book::show_key(restored.unwrap().keys().unwrap(), &pass("secret")).unwrap();
    assert_ne!(old_key, new_key);
    assert!(new_key.starts_with("0x") && new_key.len() == 66);
}

#[test]
fn change_passphrase_keeps_old_backups_on_the_old_one() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    let old_backup = backup_now(&mut open, out.path(), BackupKind::Manual);
    let changed = book::change_passphrase(
        &files,
        open.keys().unwrap(),
        &pass("secret"),
        &pass("new one"),
    )
    .unwrap();
    open.key_file = Some(changed);
    let new_backup = backup_now(&mut open, out.path(), BackupKind::Manual);
    drop(open);

    assert_eq!(
        book::unlock(&files, Some(&pass("secret"))).unwrap_err(),
        Error::WrongPassphrase
    );
    book::unlock(&files, Some(&pass("new one"))).unwrap();
    backup::open(&old_backup.path, Some(&pass("secret")), &clock()).unwrap();
    assert_eq!(
        backup::open(&old_backup.path, Some(&pass("new one")), &clock()).unwrap_err(),
        Error::WrongPassphrase
    );
    backup::open(&new_backup.path, Some(&pass("new one")), &clock()).unwrap();
}

#[test]
fn backup_integrity_problems_are_counted_not_fatal() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    // An unbalanced transaction, as an external edit could leave.
    open.db
        .conn()
        .execute(
            "UPDATE posting SET amount = amount + 1 WHERE id = (SELECT min(id) FROM posting)",
            [],
        )
        .unwrap();
    let w = backup_now(&mut open, out.path(), BackupKind::Close);
    assert!(w.integrity_issues > 0);
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    assert!(!opened.integrity.is_clean());
}

/// BAK-030, BAK-040: the whole routine. A missing chosen folder sends the
/// backup to Downloads, creates nothing at the missing path, and is
/// recorded for the Needs attention card; choosing a folder clears it. Retention
/// prunes old automatic backups only.
#[test]
fn back_up_falls_back_to_downloads_and_records_status() {
    use kansha_core::settings;
    let dir = tempfile::tempdir().unwrap();
    let downloads = tempfile::tempdir().unwrap();
    let chosen = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let gone = dir.path().join("usb-drive");
    let set_folder = |db: &mut Db, folder: Option<String>| {
        db.write(&clock(), Origin::Ui, |tx| {
            let mut s = settings::load(tx.conn())?;
            s.backup_folder = folder;
            s.backup_keep_last = 1;
            s.backup_keep_months = 0;
            settings::save(tx, &s)
        })
        .unwrap();
    };

    set_folder(&mut open.db, Some(gone.display().to_string()));
    let done = backup::back_up(
        &mut open.db,
        open.key_file.as_ref(),
        "kansha",
        Some(downloads.path()),
        BackupKind::Close,
        "0.1.0",
        &clock(),
    )
    .unwrap();
    assert!(done.folder_missing);
    assert_eq!(done.written.path.parent(), Some(downloads.path()));
    assert!(!gone.exists(), "nothing created at the missing path");
    let status = settings::backup_status(open.db.conn()).unwrap();
    assert!(status.folder_missing);
    assert_eq!(status.last_at, Some(done.written.manifest.created_at));

    set_folder(&mut open.db, Some(chosen.path().display().to_string()));
    let manual = backup::back_up(
        &mut open.db,
        open.key_file.as_ref(),
        "kansha",
        Some(downloads.path()),
        BackupKind::Manual,
        "0.1.0",
        &clock(),
    )
    .unwrap();
    let a = backup::back_up(
        &mut open.db,
        open.key_file.as_ref(),
        "kansha",
        Some(downloads.path()),
        BackupKind::Close,
        "0.1.0",
        &clock(),
    )
    .unwrap();
    let b = backup::back_up(
        &mut open.db,
        open.key_file.as_ref(),
        "kansha",
        Some(downloads.path()),
        BackupKind::Close,
        "0.1.0",
        &clock(),
    )
    .unwrap();
    assert!(!b.folder_missing);
    assert!(
        !settings::backup_status(open.db.conn())
            .unwrap()
            .folder_missing
    );
    // Keep 1 automatic: the older close backup is pruned, the manual one
    // stays.
    assert_eq!(b.pruned, 1);
    assert!(manual.written.path.exists());
    assert!(!a.written.path.exists());
    assert!(b.written.path.exists());

    // No folder and no Downloads: an error, nothing written.
    set_folder(&mut open.db, None);
    assert!(
        backup::back_up(
            &mut open.db,
            open.key_file.as_ref(),
            "kansha",
            None,
            BackupKind::Close,
            "0.1.0",
            &clock()
        )
        .is_err()
    );
}

/// SET-050, BAK-040: a timeout backup is temporary. Only the newest is
/// kept, and it goes as soon as any backup of another kind is newer; the
/// backups made in the old name style still count.
/// BAK-030, SET-070: with the stored backup folder missing, other
/// settings still save and the warning stays; a newly chosen folder must
/// exist; choosing one that does clears the warning.
#[test]
fn settings_save_while_the_stored_backup_folder_is_missing() {
    use kansha_core::settings;
    let dir = tempfile::tempdir().unwrap();
    let downloads = tempfile::tempdir().unwrap();
    let chosen = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let gone = dir.path().join("usb-drive").display().to_string();
    let store = |db: &mut Db, change: &dyn Fn(&mut settings::Settings)| {
        db.write(&clock(), Origin::Ui, |tx| {
            let mut s = settings::load(tx.conn())?;
            change(&mut s);
            settings::store(tx, s)
        })
    };
    let missing = |db: &Db| settings::backup_status(db.conn()).unwrap().folder_missing;

    open.db
        .write(&clock(), Origin::Ui, |tx| {
            let mut s = settings::load(tx.conn())?;
            s.backup_folder = Some(gone.clone());
            settings::save(tx, &s)
        })
        .unwrap();
    backup::back_up(
        &mut open.db,
        open.key_file.as_ref(),
        "kansha",
        Some(downloads.path()),
        BackupKind::Close,
        "0.1.0",
        &clock(),
    )
    .unwrap();
    assert!(missing(&open.db));

    // Another setting changes; the missing folder stays, and so does the
    // warning.
    let saved = store(&mut open.db, &|s| s.upcoming_days = 30).unwrap();
    assert_eq!(saved.upcoming_days, 30);
    assert_eq!(saved.backup_folder.as_deref(), Some(gone.as_str()));
    assert!(missing(&open.db));
    // The same folder with spaces round it is unchanged too.
    let padded = format!("  {gone} ");
    store(&mut open.db, &|s| s.backup_folder = Some(padded.clone())).unwrap();
    assert!(missing(&open.db));

    // A new folder that is not there is refused, and nothing is stored.
    let other = dir.path().join("elsewhere").display().to_string();
    let refused = store(&mut open.db, &|s| {
        s.backup_folder = Some(other.clone());
        s.upcoming_days = 45;
    });
    assert!(matches!(refused, Err(Error::Invalid(_))), "{refused:?}");
    let now = settings::load(open.db.conn()).unwrap();
    assert_eq!(now.upcoming_days, 30);
    assert_eq!(now.backup_folder.as_deref(), Some(gone.as_str()));

    // A folder that exists is taken, and the warning goes.
    let there = chosen.path().display().to_string();
    let saved = store(&mut open.db, &|s| s.backup_folder = Some(there.clone())).unwrap();
    assert_eq!(saved.backup_folder.as_deref(), Some(there.as_str()));
    assert!(!missing(&open.db));
    // Cleared: backups go to Downloads.
    let saved = store(&mut open.db, &|s| s.backup_folder = Some(" ".into())).unwrap();
    assert_eq!(saved.backup_folder, None);
}

#[test]
fn timeout_backups_are_temporary() {
    use kansha_core::{Clock, FixedClock, Timestamp};
    let dir = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let at = |h, m| {
        FixedClock::with_now(
            date("2026-06-30"),
            Timestamp::from_ymd_hms(2026, 6, 30, h, m, 0).unwrap(),
        )
    };
    let run = |db: &mut Db, key: Option<&kansha_core::security::KeyFile>, kind, c: &FixedClock| {
        backup::back_up(
            db,
            key,
            "kansha",
            Some(folder.path()),
            kind,
            "0.7.0",
            c as &dyn Clock,
        )
        .unwrap()
    };

    let first = run(
        &mut open.db,
        open.key_file.as_ref(),
        BackupKind::Timeout,
        &at(10, 0),
    );
    let second = run(
        &mut open.db,
        open.key_file.as_ref(),
        BackupKind::Timeout,
        &at(10, 5),
    );
    assert_eq!(second.pruned, 1, "the older timeout goes at once");
    assert!(!first.written.path.exists());
    assert!(second.written.path.exists());
    assert!(
        second
            .written
            .path
            .to_string_lossy()
            .ends_with("-kansha-1782813900-timeout.zip")
    );

    let close = run(
        &mut open.db,
        open.key_file.as_ref(),
        BackupKind::Close,
        &at(10, 30),
    );
    assert_eq!(
        close.pruned, 1,
        "a close backup makes the timeout redundant"
    );
    assert!(!second.written.path.exists());
    assert!(close.written.path.exists());

    let third = run(
        &mut open.db,
        open.key_file.as_ref(),
        BackupKind::Timeout,
        &at(11, 0),
    );
    let manual = run(
        &mut open.db,
        open.key_file.as_ref(),
        BackupKind::Manual,
        &at(11, 30),
    );
    assert!(!third.written.path.exists(), "so does a manual one");
    assert!(manual.written.path.exists());
}

/// SET-050: the new setting is stored, defaults to 5, and is range-checked.
#[test]
fn timed_backup_delay_is_a_setting() {
    use kansha_core::settings;
    let dir = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    assert_eq!(
        settings::load(open.db.conn())
            .unwrap()
            .backup_timeout_minutes,
        5
    );
    open.db
        .write(&clock(), Origin::Ui, |tx| {
            let mut s = settings::load(tx.conn())?;
            s.backup_timeout_minutes = 0;
            settings::save(tx, &s)
        })
        .unwrap();
    assert_eq!(
        settings::load(open.db.conn())
            .unwrap()
            .backup_timeout_minutes,
        0
    );
    let bad = open.db.write(&clock(), Origin::Ui, |tx| {
        let mut s = settings::load(tx.conn())?;
        s.backup_timeout_minutes = 1441;
        settings::save(tx, &s)
    });
    assert!(bad.is_err());
}

/// `path` with `suffix` appended to its name.
fn with_suffix(path: &Path, suffix: &str) -> std::path::PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

#[test]
fn recover_finishes_a_swap_stopped_after_the_database_was_renamed() {
    // Book A is being replaced by book B's files; the crash came after
    // the database was renamed, before the key file was.
    let dir_a = tempfile::tempdir().unwrap();
    let dir_b = tempfile::tempdir().unwrap();
    let a = BookFiles::in_folder(dir_a.path());
    let b = BookFiles::in_folder(dir_b.path());
    drop(book::create(&a, Some(&pass("old")), &clock()).unwrap());
    drop(book::create(&b, Some(&pass("new")), &clock()).unwrap());
    std::fs::copy(&b.db, &a.db).unwrap();
    std::fs::copy(&b.key, with_suffix(&a.key, ".new")).unwrap();

    assert_eq!(book::recover(&a).unwrap(), book::Recovery::Finished);
    assert!(!with_suffix(&a.key, ".new").exists());
    assert!(book::unlock(&a, Some(&pass("old"))).is_err());
    book::unlock(&a, Some(&pass("new"))).unwrap();
    assert_eq!(book::recover(&a).unwrap(), book::Recovery::Nothing);
}

#[test]
fn recover_drops_staged_files_when_the_swap_never_started() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    drop(book::create(&files, Some(&pass("p")), &clock()).unwrap());
    let db_new = with_suffix(&files.db, ".new");
    let key_new = with_suffix(&files.key, ".new");

    // Both staged: the old book stays.
    std::fs::write(&db_new, b"staged database").unwrap();
    std::fs::write(&key_new, b"staged key").unwrap();
    assert_eq!(book::recover(&files).unwrap(), book::Recovery::Discarded);
    assert!(!db_new.exists() && !key_new.exists());
    book::unlock(&files, Some(&pass("p"))).unwrap();

    // Staging stopped after the database: likewise.
    std::fs::write(&db_new, b"staged database").unwrap();
    assert_eq!(book::recover(&files).unwrap(), book::Recovery::Discarded);
    assert!(!db_new.exists());
    book::unlock(&files, Some(&pass("p"))).unwrap();
}

#[test]
fn book_names_are_safe_file_names() {
    for good in [
        "kansha",
        "barton2026",
        "carol",
        "barton-2026",
        "a_b",
        "9lives",
    ] {
        book::validate_name(good).unwrap();
    }
    let long = "x".repeat(41);
    for bad in [
        "",
        "-x",
        "_x",
        "a b",
        "a.b",
        "a/b",
        "a:b",
        "ä",
        long.as_str(),
    ] {
        assert!(book::validate_name(bad).is_err(), "{bad:?}");
    }
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::named(dir.path(), "carol").unwrap();
    assert_eq!(files.db, dir.path().join("carol.db"));
    assert_eq!(files.key, dir.path().join("carol.key"));
    assert_eq!(files.name(), "carol");
    assert!(BookFiles::named(dir.path(), "a b").is_err());
}

#[test]
fn a_new_book_never_takes_over_an_existing_key_file() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::named(dir.path(), "carol").unwrap();
    std::fs::write(&files.key, b"someone's key").unwrap();
    assert!(book::create(&files, Some(&pass("p")), &clock()).is_err());
    assert_eq!(std::fs::read(&files.key).unwrap(), b"someone's key");
}

#[test]
fn backups_carry_the_book_name() {
    let dir = tempfile::tempdir().unwrap();
    let backups = tempfile::tempdir().unwrap();
    let files = BookFiles::named(dir.path(), "carol").unwrap();
    let mut open = book::create(&files, Some(&pass("p")), &clock()).unwrap();
    let done = backup::back_up(
        &mut open.db,
        open.key_file.as_ref(),
        &files.name(),
        Some(backups.path()),
        BackupKind::Manual,
        "0.8.0",
        &clock(),
    )
    .unwrap();
    let name = done
        .written
        .path
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(name.starts_with("Kansha-0.8.0-carol-"), "{name}");
    assert_eq!(done.written.manifest.book.as_deref(), Some("carol"));
    assert_eq!(
        backup::read_manifest(&done.written.path)
            .unwrap()
            .book
            .as_deref(),
        Some("carol")
    );
    // A manifest from before books had names still reads.
    let old: backup::Manifest = serde_json::from_str(
        r#"{"format":1,"created_at":"2026-09-29T18:30:12Z","app_version":"0.7.0",
            "schema_version":4,"kind":"close"}"#,
    )
    .unwrap();
    assert_eq!(old.book, None);
    assert_eq!(old.upgraded_from, None);
}

#[test]
fn renaming_a_book_moves_both_files() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    drop(book::create(&files, Some(&pass("p")), &clock()).unwrap());
    let renamed = book::rename(&files, "barton2026").unwrap();
    assert_eq!(renamed, BookFiles::named(dir.path(), "barton2026").unwrap());
    assert!(!files.db.exists() && !files.key.exists());
    assert!(!dir.path().join("barton2026.rename").exists());
    book::unlock(&renamed, Some(&pass("p"))).unwrap();

    // Taken names and bad names are refused; nothing moves.
    let other = BookFiles::named(dir.path(), "carol").unwrap();
    drop(book::create(&other, Some(&pass("q")), &clock()).unwrap());
    assert!(book::rename(&renamed, "carol").is_err());
    assert!(book::rename(&renamed, "bad name").is_err());
    assert!(book::rename(&renamed, "barton2026").is_err());
    book::unlock(&renamed, Some(&pass("p"))).unwrap();
}

#[test]
fn recover_finishes_an_interrupted_rename() {
    // The crash came after the marker and the database's rename.
    let dir = tempfile::tempdir().unwrap();
    let old = BookFiles::in_folder(dir.path());
    drop(book::create(&old, Some(&pass("p")), &clock()).unwrap());
    let new = BookFiles::named(dir.path(), "barton2026").unwrap();
    std::fs::write(dir.path().join("barton2026.rename"), "kansha").unwrap();
    std::fs::rename(&old.db, &new.db).unwrap();

    assert_eq!(book::recover(&new).unwrap(), book::Recovery::Finished);
    assert!(!old.key.exists());
    assert!(!dir.path().join("barton2026.rename").exists());
    book::unlock(&new, Some(&pass("p"))).unwrap();

    // Before either file moved: both move.
    let dir = tempfile::tempdir().unwrap();
    let old = BookFiles::in_folder(dir.path());
    drop(book::create(&old, Some(&pass("p")), &clock()).unwrap());
    let new = BookFiles::named(dir.path(), "carol").unwrap();
    std::fs::write(dir.path().join("carol.rename"), "kansha").unwrap();
    assert_eq!(book::recover(&new).unwrap(), book::Recovery::Finished);
    book::unlock(&new, Some(&pass("p"))).unwrap();
}

/// UI-080: the inbox and the names copy follow the book's name; the
/// import archive stays, since its rows record where each file is.
#[test]
fn renaming_a_book_moves_its_inbox_and_names_copy() {
    use kansha_core::entries::sidecar::{inbox_folder, names_copy_path};
    let write = |path: &Path, text: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let dir = tempfile::tempdir().unwrap();
    let old = BookFiles::in_folder(dir.path());
    drop(book::create(&old, Some(&pass("p")), &clock()).unwrap());
    write(&inbox_folder(&old).join("a.txt"), "a");
    write(&inbox_folder(&old).join(".b.txt"), "b");
    write(&names_copy_path(&old), "names");
    let archived = dir.path().join("kansha-imports").join("c.txt");
    write(&archived, "c");

    let new = book::rename(&old, "barton2026").unwrap();
    let read = |path: std::path::PathBuf| std::fs::read_to_string(path).unwrap();
    assert_eq!(read(inbox_folder(&new).join("a.txt")), "a");
    assert_eq!(read(inbox_folder(&new).join(".b.txt")), "b");
    assert_eq!(read(names_copy_path(&new)), "names");
    assert!(!inbox_folder(&old).exists() && !names_copy_path(&old).exists());
    assert_eq!(read(archived), "c");

    // The new inbox already has a file: one of the same name stays in
    // the old inbox, the others move; nothing is overwritten.
    write(&inbox_folder(&old).join("a.txt"), "old a");
    write(&inbox_folder(&old).join("b.txt"), "old b");
    write(&names_copy_path(&old), "old names");
    let back = book::rename(&new, "kansha").unwrap();
    assert_eq!(back, old);
    assert_eq!(read(inbox_folder(&old).join("a.txt")), "old a");
    assert_eq!(read(inbox_folder(&old).join("b.txt")), "old b");
    assert_eq!(read(inbox_folder(&old).join(".b.txt")), "b");
    assert_eq!(read(inbox_folder(&new).join("a.txt")), "a");
    assert!(!inbox_folder(&new).join(".b.txt").exists());
    assert_eq!(read(names_copy_path(&old)), "old names");
    assert_eq!(read(names_copy_path(&new)), "names");
    book::unlock(&old, Some(&pass("p"))).unwrap();

    // A crash after the marker: recovery moves them too.
    let dir = tempfile::tempdir().unwrap();
    let old = BookFiles::in_folder(dir.path());
    drop(book::create(&old, Some(&pass("p")), &clock()).unwrap());
    write(&inbox_folder(&old).join("a.txt"), "a");
    write(&names_copy_path(&old), "names");
    let new = BookFiles::named(dir.path(), "carol").unwrap();
    std::fs::write(dir.path().join("carol.rename"), "kansha").unwrap();
    assert_eq!(book::recover(&new).unwrap(), book::Recovery::Finished);
    assert_eq!(read(inbox_folder(&new).join("a.txt")), "a");
    assert_eq!(read(names_copy_path(&new)), "names");
    assert!(!inbox_folder(&old).exists());
}

/// BAK-080: the check at startup finds the last backup (the one the book
/// recorded, else the newest of this book's in the backup folder) and
/// fully checks it with the passphrase.
#[test]
fn the_last_backup_is_found_and_fully_checked() {
    use kansha_core::settings;
    let dir = tempfile::tempdir().unwrap();
    let downloads = tempfile::tempdir().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path());
    let latest = |db: &Db| backup::latest(db.conn(), "kansha", Some(downloads.path())).unwrap();
    assert_eq!(latest(&open.db), None);

    open.db
        .write(&clock(), Origin::Ui, |tx| {
            let mut s = settings::load(tx.conn())?;
            s.backup_folder = Some(folder.path().display().to_string());
            settings::save(tx, &s)
        })
        .unwrap();
    let back_up = |open: &mut book::OpenBook, kind| {
        backup::back_up(
            &mut open.db,
            open.key_file.as_ref(),
            "kansha",
            Some(downloads.path()),
            kind,
            "0.1.0",
            &clock(),
        )
        .unwrap()
        .written
        .path
    };
    let first = back_up(&mut open, BackupKind::Manual);
    let second = back_up(&mut open, BackupKind::Close);
    assert_eq!(latest(&open.db), Some(second.clone()));

    // The recorded file is gone: the newest of this book's left in the
    // folder; other books' backups and other files are not candidates.
    std::fs::remove_file(&second).unwrap();
    std::fs::write(folder.path().join("other-20990101-000000Z-close.zip"), b"x").unwrap();
    std::fs::write(folder.path().join("notes.txt"), b"x").unwrap();
    assert_eq!(latest(&open.db), Some(first.clone()));

    let v = backup::verify(&first, Some(&pass("secret")), &clock());
    assert_eq!(v.error, None);
    assert_eq!(v.at, clock_now());
    assert_eq!(v.path, first);

    let v = backup::verify(&first, Some(&pass("wrong")), &clock());
    assert!(v.error.unwrap().contains("passphrase does not open it"));

    // A backup of a damaged book opens but fails the check.
    open.db
        .conn()
        .execute(
            "UPDATE posting SET amount = amount + 1 WHERE id = (SELECT min(id) FROM posting)",
            [],
        )
        .unwrap();
    let damaged = back_up(&mut open, BackupKind::Manual);
    let v = backup::verify(&damaged, Some(&pass("secret")), &clock());
    assert!(v.error.unwrap().contains("integrity problem"));

    // A file that is not a backup fails.
    std::fs::write(&first, b"not a zip").unwrap();
    assert!(
        backup::verify(&first, Some(&pass("secret")), &clock())
            .error
            .is_some()
    );
}

/// The `-wal` file beside a database.
fn wal(files: &BookFiles) -> std::path::PathBuf {
    with_suffix(&files.db, "-wal")
}

/// The book's files as a crash leaves them: copied while it is open, with
/// changes still in the `-wal` file.
fn crashed_copy(files: &BookFiles, to: &Path) -> BookFiles {
    assert!(std::fs::metadata(wal(files)).unwrap().len() > 0);
    let copy = BookFiles::in_folder(to);
    std::fs::copy(&files.db, &copy.db).unwrap();
    std::fs::copy(wal(files), wal(&copy)).unwrap();
    std::fs::copy(&files.key, &copy.key).unwrap();
    copy
}

/// UI-080: one copy of Kansha at a time has a book open. Everything a
/// second one could do to the files is refused.
#[test]
fn an_open_book_is_refused_to_a_second_copy() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    add_txn(&mut open.db);
    let expected = fingerprint(&open.db);

    let refused = |e: Error| assert!(e.to_string().contains("already open"), "{e}");
    refused(book::unlock(&files, Some(&pass("secret"))).unwrap_err());
    refused(book::rename(&files, "carol").unwrap_err());
    refused(book::restore(&files, &mut None, &opened, &clock()).unwrap_err());
    // Its staged files are its own work under way, not a crash's.
    let staged = with_suffix(&files.db, ".new");
    std::fs::write(&staged, b"staged").unwrap();
    assert_eq!(book::recover(&files).unwrap(), book::Recovery::Nothing);
    assert!(staged.exists());
    std::fs::remove_file(&staged).unwrap();

    drop(open);
    let again = book::unlock(&files, Some(&pass("secret"))).unwrap();
    assert_eq!(fingerprint(&again.db), expected);
}

/// The lock is kept through a rename, and goes with the new name.
#[test]
fn renaming_an_open_book_keeps_its_changes_and_its_lock() {
    let dir = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    add_txn(&mut open.db);
    let expected = fingerprint(&open.db);
    let mut book = Some(open);
    assert_eq!(
        book::rename_open(&files, &mut book, "carol", Some(&pass("wrong")), &clock()).unwrap_err(),
        Error::WrongPassphrase
    );
    assert!(book.is_some());
    let renamed =
        book::rename_open(&files, &mut book, "carol", Some(&pass("secret")), &clock()).unwrap();
    assert_eq!(fingerprint(&book.as_ref().unwrap().db), expected);
    assert!(book::unlock(&renamed, Some(&pass("secret"))).is_err());
    assert!(!dir.path().join("kansha.lock").exists());

    // Refused: the book is open under its name as before.
    drop(book::create(&files, Some(&pass("p")), &clock()).unwrap());
    assert!(
        book::rename_open(
            &renamed,
            &mut book,
            "kansha",
            Some(&pass("secret")),
            &clock()
        )
        .is_err()
    );
    assert_eq!(fingerprint(&book.as_ref().unwrap().db), expected);
}

/// Changes only in the `-wal` file go with a rename, and stop a
/// replacement that keeps no copy of them.
#[test]
fn changes_in_the_wal_file_are_never_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    add_txn(&mut open.db);
    let expected = fingerprint(&open.db);

    let elsewhere = tempfile::tempdir().unwrap();
    let copy = crashed_copy(&files, elsewhere.path());
    let renamed = book::rename(&copy, "carol").unwrap();
    let again = book::unlock(&renamed, Some(&pass("secret"))).unwrap();
    assert_eq!(fingerprint(&again.db), expected);
}

/// BAK-070: no pair of stops during restores may leave a key file that
/// does not belong to the database.
#[test]
fn two_stops_leave_an_openable_book() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    drop(book::create(&files, Some(&pass("p")), &clock()).unwrap());
    let (db_new, key_new) = (
        with_suffix(&files.db, ".new"),
        with_suffix(&files.key, ".new"),
    );
    // Clearing stops at its second removal: a folder that is not empty
    // cannot be removed as a file.
    std::fs::create_dir(&db_new).unwrap();
    std::fs::write(&key_new, b"staged key").unwrap();
    assert!(book::recover(&files).is_err());
    assert!(!key_new.exists(), "the staged key file goes first");
    std::fs::remove_dir(&db_new).unwrap();
    assert_eq!(book::recover(&files).unwrap(), book::Recovery::Nothing);
    book::unlock(&files, Some(&pass("p"))).unwrap();

    // A restore that put the database in place but not its key, and is
    // tried again in the same window: the key is brought in first.
    let out = tempfile::tempdir().unwrap();
    let mut open = book::unlock(&files, Some(&pass("p"))).unwrap();
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    drop(open);
    let opened = backup::open(&w.path, Some(&pass("p")), &clock()).unwrap();
    std::fs::rename(&files.key, &key_new).unwrap();
    let mut book = None;
    book::restore(&files, &mut book, &opened, &clock()).unwrap();
    drop(book);
    book::unlock(&files, Some(&pass("p"))).unwrap();
    let kept = kept_aside(dir.path());
    book::unlock(&kept, Some(&pass("p"))).unwrap();
}

/// The one book kept aside in `dir`.
fn kept_aside(dir: &Path) -> BookFiles {
    let mut found: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.to_string_lossy().contains("-before-restore-")
                && p.extension().is_some_and(|e| e == "db")
        })
        .collect();
    assert_eq!(found.len(), 1, "{found:?}");
    BookFiles::at(found.remove(0))
}

/// BAK-070: a restore that cannot be written leaves the open book open.
#[test]
fn a_failed_restore_leaves_the_book_open() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    add_txn(&mut open.db);
    let expected = fingerprint(&open.db);
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    let mut book = Some(open);

    // The staged key file cannot be written.
    let blocked = with_suffix(&files.key, ".new");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(blocked.join("x"), b"x").unwrap();
    assert!(book::restore(&files, &mut book, &opened, &clock()).is_err());
    assert_eq!(fingerprint(&book.as_ref().unwrap().db), expected);

    std::fs::remove_dir_all(&blocked).unwrap();
    book::restore(&files, &mut book, &opened, &clock()).unwrap();
    assert_ne!(fingerprint(&book.unwrap().db), expected);
}

/// BAK-070: a book that is there but not open cannot be backed up; its
/// files are kept, with the changes a crash left in the `-wal` file.
#[test]
fn a_restore_over_a_closed_book_keeps_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path());
    let w = backup_now(&mut open, out.path(), BackupKind::Manual);
    let backed_up = fingerprint(&open.db);
    add_txn(&mut open.db);
    let newer = fingerprint(&open.db);
    let elsewhere = tempfile::tempdir().unwrap();
    let copy = crashed_copy(&files, elsewhere.path());

    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    let mut book = None;
    let aside = book::restore(&copy, &mut book, &opened, &clock())
        .unwrap()
        .unwrap();
    assert_eq!(fingerprint(&book.unwrap().db), backed_up);
    let kept = BookFiles::at(aside);
    assert_eq!(kept, kept_aside(elsewhere.path()));
    let kept = book::unlock(&kept, Some(&pass("secret"))).unwrap();
    assert_eq!(fingerprint(&kept.db), newer);
}

/// BAK-040: books of the same name that share a backup folder leave each
/// other's backups alone, and are not taken for each other's.
#[test]
fn books_of_the_same_name_keep_their_own_backups() {
    use kansha_core::{Clock, FixedClock, Timestamp};
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let folder = tempfile::tempdir().unwrap();
    let mut a = book::create(
        &BookFiles::in_folder(a_dir.path()),
        Some(&pass("a")),
        &clock(),
    )
    .unwrap();
    let mut b = book::create(
        &BookFiles::in_folder(b_dir.path()),
        Some(&pass("b")),
        &clock(),
    )
    .unwrap();
    let id = |o: &book::OpenBook| {
        kansha_core::settings::book_identity(o.db.conn())
            .unwrap()
            .unwrap()
            .id
    };
    assert_ne!(id(&a), id(&b));
    let run = |o: &mut book::OpenBook, minute| {
        let c = FixedClock::with_now(
            date("2026-06-30"),
            Timestamp::from_ymd_hms(2026, 6, 30, 10, minute, 0).unwrap(),
        );
        backup::back_up(
            &mut o.db,
            o.key_file.as_ref(),
            "kansha",
            Some(folder.path()),
            BackupKind::Close,
            "0.1.0",
            &c as &dyn Clock,
        )
        .unwrap()
        .written
    };
    let of_a: Vec<_> = (0..3).map(|m| run(&mut a, m)).collect();
    let of_b: Vec<_> = (10..24).map(|m| run(&mut b, m)).collect();
    assert!(of_a.iter().all(|w| w.path.exists()));
    let left = of_b.iter().filter(|w| w.path.exists()).count();
    assert!((10..14).contains(&left), "{left}");
    assert_eq!(of_a[0].manifest.book_id, Some(id(&a)));

    // With no recorded path the newest of a's own is found, not b's.
    a.db.write(&clock(), Origin::System, |tx| {
        kansha_core::persistence::settings::remove(tx, "backup.last_path")
    })
    .unwrap();
    assert_eq!(
        backup::latest(a.db.conn(), "kansha", Some(folder.path())).unwrap(),
        Some(of_a[2].path.clone())
    );

    // BAK-080: whose backup a checked one is.
    let a_id = id(&a);
    assert!(backup::is_of(&of_a[0].manifest, "kansha", Some(&a_id)));
    assert!(!backup::is_of(&of_b[0].manifest, "kansha", Some(&a_id)));
    let mut old = of_a[0].manifest.clone();
    old.book_id = None;
    assert!(backup::is_of(&old, "kansha", Some(&a_id)));
    assert!(!backup::is_of(&old, "carol", Some(&a_id)));
}

/// BAK-040: a copied book is another book; a moved one is the same.
#[test]
fn a_copy_gets_its_own_id_and_a_moved_book_keeps_it() {
    let id = |files: &BookFiles| {
        let mut open = book::unlock(files, Some(&pass("p"))).unwrap();
        book::identify(&mut open, files, &clock()).unwrap();
        kansha_core::settings::book_identity(open.db.conn())
            .unwrap()
            .unwrap()
            .id
    };
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    drop(book::create(&files, Some(&pass("p")), &clock()).unwrap());
    let first = id(&files);
    assert_eq!(id(&files), first);

    let other = tempfile::tempdir().unwrap();
    let copy = BookFiles::in_folder(other.path());
    std::fs::copy(&files.db, &copy.db).unwrap();
    std::fs::copy(&files.key, &copy.key).unwrap();
    assert_ne!(id(&copy), first);
    assert_eq!(id(&files), first);

    let renamed = book::rename(&files, "carol").unwrap();
    assert_eq!(id(&renamed), first);
}

/// FA-34: a small file whose manifest unpacks to a very large one is
/// refused after its first megabyte.
#[test]
fn a_manifest_that_unpacks_to_too_much_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("crafted.zip");
    let mut w = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    let packed = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    w.start_file(backup::MANIFEST, packed).unwrap();
    std::io::copy(&mut std::io::repeat(b' ').take(64 * 1024 * 1024), &mut w).unwrap();
    for name in [backup::PRIVATE_KEY, backup::DATABASE] {
        w.start_file(name, packed).unwrap();
    }
    w.finish().unwrap();
    assert!(std::fs::metadata(&path).unwrap().len() < 1024 * 1024);
    let e = backup::read_manifest(&path).unwrap_err().to_string();
    assert!(e.contains("too large"), "{e}");
}

/// FA-41: a trigger or view put into a book from outside goes along into
/// its backup; checking the backup and opening it to restore say so.
#[test]
fn a_backup_with_a_changed_schema_does_not_pass() {
    let dir = tempfile::tempdir().unwrap();
    let (_, mut open) = sample_book(dir.path());
    open.db
        .conn()
        .execute_batch(
            "CREATE TRIGGER doubled AFTER INSERT ON payee BEGIN
                 UPDATE posting SET amount = amount * 2; END",
        )
        .unwrap();
    let w = backup_now(&mut open, dir.path(), BackupKind::Manual);
    assert_eq!(w.integrity_issues, 1);
    let v = backup::verify(&w.path, Some(&pass("secret")), &clock());
    assert_eq!(
        v.error.as_deref(),
        Some("its database has 1 integrity problem")
    );
    let opened = backup::open(&w.path, Some(&pass("secret")), &clock()).unwrap();
    assert_eq!(
        opened.integrity.issues[0].detail,
        "the trigger doubled was not made by Kansha"
    );
}

/// FA-26: which failure it is, so the start screen can ask for a folder.
#[test]
fn no_backup_folder_and_no_downloads_is_an_error_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("gone");
    assert_eq!(
        backup::target_folder(Some(&gone), None),
        Err(Error::NoBackupFolder)
    );
    assert_eq!(
        backup::target_folder(None, Some(&gone)),
        Err(Error::NoBackupFolder)
    );
}
