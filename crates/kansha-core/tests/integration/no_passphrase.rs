//! Books without a passphrase (SECU-015): made, opened, backed up,
//! verified, and restored; the passphrase removed and set again.

use std::path::{Path, PathBuf};

use kansha_core::backup::{self, BackupKind};
use kansha_core::book::{self, BookFiles, BookState, OpenBook, Recovery};
use kansha_core::security::Passphrase;
use kansha_core::{Db, Origin, settings};

use crate::encryption::{fingerprint, sample_db};
use crate::fixture::clock;

fn pass(s: &str) -> Passphrase {
    Passphrase::for_tests(s)
}

/// `path` with `suffix` appended.
fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// The sample data in a book of either kind.
fn sample_book(dir: &Path, passphrase: Option<&str>) -> (BookFiles, OpenBook) {
    let files = BookFiles::in_folder(dir);
    drop(sample_db(Some(&files.db)));
    let open = match passphrase {
        Some(p) => book::convert(&files, &pass(p), &clock()).unwrap(),
        None => {
            let mut open = book::unlock(&files, None).unwrap();
            settings::record_no_passphrase(&mut open.db, true, &clock()).unwrap();
            open
        }
    };
    (files, open)
}

fn backup_of(open: &mut OpenBook, folder: &Path) -> PathBuf {
    backup::write(
        &mut open.db,
        open.key_file.as_ref(),
        folder,
        "kansha",
        BackupKind::Manual,
        "0.1.0",
        &clock(),
    )
    .unwrap()
    .path
}

fn chosen(db: &Db) -> bool {
    settings::no_passphrase(db.conn()).unwrap()
}

/// Only the database and the lock are there: no key file, nothing staged.
fn assert_no_leftovers(files: &BookFiles, with_key: bool) {
    assert_eq!(files.key.exists(), with_key);
    for p in [
        with_suffix(&files.db, ".new"),
        with_suffix(&files.key, ".new"),
        with_suffix(&files.key, ".remove"),
    ] {
        assert!(!p.exists(), "{}", p.display());
    }
}

#[cfg(unix)]
fn mode(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_book_made_without_a_passphrase_opens_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    let open = book::create(&files, None, &clock()).unwrap();
    assert!(open.key_file.is_none());
    assert!(open.keys().is_err());
    assert!(chosen(&open.db));
    #[cfg(unix)]
    assert_eq!(mode(&files.db), 0o600);
    drop(open);
    assert_no_leftovers(&files, false);
    assert!(
        std::fs::read(&files.db)
            .unwrap()
            .starts_with(b"SQLite format 3")
    );
    assert_eq!(book::state(&files).unwrap(), BookState::Unencrypted);
    assert!(book::no_passphrase_chosen(&files).unwrap());

    // A passphrase is refused rather than ignored.
    assert!(book::unlock(&files, Some(&pass("x"))).is_err());
    let open = book::unlock(&files, None).unwrap();
    // Open here: as for a book open in another window.
    assert!(book::no_passphrase_chosen(&files).unwrap());
    drop(open);
}

/// Empty fields are not the choice of no passphrase.
#[test]
fn an_empty_passphrase_is_still_refused() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    assert!(book::create(&files, Some(&pass("")), &clock()).is_err());
    assert!(!files.db.exists());
}

#[test]
fn an_encrypted_book_never_opens_without_its_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let (files, open) = sample_book(dir.path(), Some("secret"));
    assert!(!chosen(&open.db));
    drop(open);
    assert!(!book::no_passphrase_chosen(&files).unwrap());
    assert!(book::unlock(&files, None).is_err());

    // Without its key file it is not a book without a passphrase either.
    std::fs::remove_file(&files.key).unwrap();
    assert_eq!(book::state(&files).unwrap(), BookState::KeyMissing);
    assert!(!book::no_passphrase_chosen(&files).unwrap());
    assert!(book::unlock(&files, None).is_err());
}

/// An unencrypted database nobody decided about is asked about.
#[test]
fn an_unencrypted_database_is_asked_about_until_the_choice_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    drop(sample_db(Some(&files.db)));
    assert!(!book::no_passphrase_chosen(&files).unwrap());
    let mut open = book::unlock(&files, None).unwrap();
    settings::record_no_passphrase(&mut open.db, true, &clock()).unwrap();
    drop(open);
    assert!(book::no_passphrase_chosen(&files).unwrap());
}

/// SECU-095: a database others could read is closed to them on opening.
#[cfg(unix)]
#[test]
fn opening_a_book_closes_its_database_to_others() {
    use std::os::unix::fs::PermissionsExt;
    for passphrase in [None, Some("secret")] {
        let dir = tempfile::tempdir().unwrap();
        let (files, open) = sample_book(dir.path(), passphrase);
        drop(open);
        std::fs::set_permissions(&files.db, std::fs::Permissions::from_mode(0o644)).unwrap();
        let p = passphrase.map(pass);
        let mut open = book::unlock(&files, p.as_ref()).unwrap();
        settings::record_opened_by(&mut open.db, "x", &clock()).unwrap();
        assert_eq!(mode(&files.db), 0o600);
        assert_eq!(mode(&with_suffix(&files.db, "-wal")), 0o600);
    }
}

#[test]
fn a_backup_without_a_passphrase_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path(), None);
    let path = backup_of(&mut open, out.path());
    assert!(!backup::read_manifest(&path).unwrap().encrypted);
    #[cfg(unix)]
    assert_eq!(mode(&path), 0o600);
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    assert!(zip.by_name(backup::PRIVATE_KEY).is_err());
    drop(zip);

    // Any passphrase given is not needed, and ignored.
    for p in [None, Some(pass("x"))] {
        let opened = backup::open(&path, p.as_ref(), &clock()).unwrap();
        assert!(opened.keys.is_none());
        assert!(opened.integrity.is_clean());
        assert_eq!(fingerprint(&opened.db), fingerprint(&open.db));
        assert_eq!(backup::verify(&path, p.as_ref(), &clock()).error, None);
    }

    // One flipped byte anywhere in the database is found.
    let mut bytes = std::fs::read(&path).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 1;
    let bad = out.path().join("bad.zip");
    std::fs::write(&bad, bytes).unwrap();
    assert!(backup::read_manifest(&bad).is_err());
    assert!(backup::verify(&bad, None, &clock()).error.is_some());
}

#[test]
fn an_encrypted_backup_asks_for_its_passphrase() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path(), Some("secret"));
    let path = backup_of(&mut open, out.path());
    assert!(backup::read_manifest(&path).unwrap().encrypted);
    let e = backup::open(&path, None, &clock()).unwrap_err();
    assert!(e.to_string().contains("needs the passphrase"), "{e}");
    let failed = backup::verify(&path, None, &clock()).error.unwrap();
    assert!(failed.contains("needs the passphrase"), "{failed}");
}

/// A backup whose manifest says the wrong kind is damaged, not opened.
#[test]
fn a_manifest_that_contradicts_the_backup_is_refused() {
    use std::io::{Read, Write};
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (_files, mut open) = sample_book(dir.path(), None);
    let path = backup_of(&mut open, out.path());
    let mut zip = zip::ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
    // As written before backups said: read as encrypted.
    for (find, put) in [
        ("\"encrypted\": false", "\"encrypted\": true"),
        (",\n  \"encrypted\": false", ""),
    ] {
        let changed = out.path().join("changed.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&changed).unwrap());
        for name in [backup::MANIFEST, backup::PLAIN_DATABASE] {
            let mut bytes = Vec::new();
            zip.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
            if name == backup::MANIFEST {
                let text = String::from_utf8(bytes).unwrap();
                assert!(text.contains(find), "{text}");
                bytes = text.replace(find, put).into_bytes();
            }
            w.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            w.write_all(&bytes).unwrap();
        }
        w.finish().unwrap();
        let e = backup::read_manifest(&changed).unwrap_err();
        assert!(e.to_string().contains("does not match"), "{e}");
    }
}

/// A restore keeps the backup's kind, whatever the book it replaces is.
#[test]
fn restoring_one_kind_over_the_other() {
    for (from, over, closed) in [
        (None, Some("old"), false),
        (None, Some("old"), true),
        (None, None, false),
        (None, None, true),
        (Some("secret"), None, false),
        (Some("secret"), None, true),
    ] {
        let source = tempfile::tempdir().unwrap();
        let out = tempfile::tempdir().unwrap();
        let (_f, mut open) = sample_book(source.path(), from);
        let path = backup_of(&mut open, out.path());
        let expected = fingerprint(&open.db);
        let key = from.map(pass);
        let opened = backup::open(&path, key.as_ref(), &clock()).unwrap();

        let dir = tempfile::tempdir().unwrap();
        let files = BookFiles::in_folder(dir.path());
        let old = over.map(pass);
        let mut current = Some(book::create(&files, old.as_ref(), &clock()).unwrap());
        if closed {
            current = None;
        }
        let aside = book::restore(&files, &mut current, &opened, &clock()).unwrap();
        let now = current.unwrap();
        assert_eq!(fingerprint(&now.db), expected);
        assert_eq!(chosen(&now.db), from.is_none());
        drop(now);
        assert_no_leftovers(&files, from.is_some());
        drop(book::unlock(&files, key.as_ref()).unwrap());
        assert_eq!(aside.is_some(), closed);
        if let Some(aside) = aside {
            // The book replaced opens as before, under its new name.
            book::unlock(&BookFiles::at(aside), old.as_ref()).unwrap();
        }
    }
}

#[test]
fn a_passphrase_is_removed_and_set_with_the_data_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let (files, mut open) = sample_book(dir.path(), Some("secret"));
    book::identify(&mut open, &files, &clock()).unwrap();
    let identity = settings::book_identity(open.db.conn()).unwrap();
    let expected = fingerprint(&open.db);
    let encrypted_backup = backup_of(&mut open, out.path());
    let mut current = Some(open);

    // A wrong passphrase, or the wrong kind, changes nothing.
    assert!(book::remove_passphrase(&files, &mut current, &pass("no"), &clock()).is_err());
    assert!(book::set_passphrase(&files, &mut current, &pass("no"), &clock()).is_err());
    assert!(current.as_ref().unwrap().key_file.is_some());

    book::remove_passphrase(&files, &mut current, &pass("secret"), &clock()).unwrap();
    let open = current.as_mut().unwrap();
    assert!(open.key_file.is_none() && chosen(&open.db));
    assert_eq!(fingerprint(&open.db), expected);
    assert_eq!(settings::book_identity(open.db.conn()).unwrap(), identity);
    assert_no_leftovers(&files, false);
    let plain_backup = backup_of(open, out.path());
    assert!(book::remove_passphrase(&files, &mut current, &pass("secret"), &clock()).is_err());
    // Still this window's: no other copy may open it.
    assert!(book::unlock(&files, None).is_err());
    drop(current.take());
    current = Some(book::unlock(&files, None).unwrap());

    assert!(book::set_passphrase(&files, &mut current, &pass(""), &clock()).is_err());
    assert!(current.is_some());
    book::set_passphrase(&files, &mut current, &pass("new"), &clock()).unwrap();
    let open = current.as_ref().unwrap();
    assert!(open.key_file.is_some() && !chosen(&open.db));
    assert_eq!(fingerprint(&open.db), expected);
    assert_eq!(settings::book_identity(open.db.conn()).unwrap(), identity);
    drop(current);
    assert_no_leftovers(&files, true);
    assert_eq!(book::state(&files).unwrap(), BookState::Locked);
    assert!(
        !std::fs::read(&files.db)
            .unwrap()
            .starts_with(b"SQLite format 3")
    );
    book::unlock(&files, Some(&pass("new"))).unwrap();

    // The earlier backups are as they were.
    for (path, p) in [
        (encrypted_backup, Some(pass("secret"))),
        (plain_backup, None),
    ] {
        assert_eq!(backup::verify(&path, p.as_ref(), &clock()).error, None);
    }
}

/// Changes still in the `-wal` file are not lost.
#[test]
fn recent_changes_survive_the_change() {
    let dir = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    let mut current = Some(book::create(&files, None, &clock()).unwrap());
    let add = |db: &mut Db, version: &str| {
        db.write(&clock(), Origin::Ui, |tx| {
            let mut s = settings::load(tx.conn())?;
            s.backup_folder = Some(version.to_owned());
            settings::save(tx, &s)
        })
        .unwrap();
    };
    let folder = |db: &Db| settings::load(db.conn()).unwrap().backup_folder;
    add(&mut current.as_mut().unwrap().db, "/one");
    book::set_passphrase(&files, &mut current, &pass("p"), &clock()).unwrap();
    assert_eq!(folder(&current.as_ref().unwrap().db).unwrap(), "/one");
    add(&mut current.as_mut().unwrap().db, "/two");
    book::remove_passphrase(&files, &mut current, &pass("p"), &clock()).unwrap();
    drop(current);
    let open = book::unlock(&files, None).unwrap();
    assert_eq!(folder(&open.db).unwrap(), "/two");
}

/// The files of one book as both kinds: `(encrypted db, key, plain db)`.
fn both_kinds(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let (files, open) = sample_book(dir, Some("secret"));
    let mut current = Some(open);
    current.as_ref().unwrap().db.checkpoint().unwrap();
    let kept = [dir.join("enc"), dir.join("enc-key"), dir.join("plain")];
    std::fs::copy(&files.db, &kept[0]).unwrap();
    std::fs::copy(&files.key, &kept[1]).unwrap();
    book::remove_passphrase(&files, &mut current, &pass("secret"), &clock()).unwrap();
    drop(current);
    std::fs::copy(&files.db, &kept[2]).unwrap();
    let [enc, key, plain] = kept;
    (enc, key, plain)
}

/// A crash at every step of either change leaves a book that opens: as it
/// was until the new database is in place, and changed from then on.
#[test]
fn a_change_stopped_at_any_step_leaves_a_book_that_opens() {
    let made = tempfile::tempdir().unwrap();
    let (enc, key, plain) = both_kinds(made.path());
    let enc = Some(&enc);
    let key = Some(&key);
    let plain = Some(&plain);
    let empty = made.path().join("empty");
    std::fs::write(&empty, b"").unwrap();
    let marker = Some(&empty);
    let half = made.path().join("half");
    std::fs::write(&half, b"half a database").unwrap();
    let half = Some(&half);

    // What is on disk: db, key, db.new, key.new, key.remove; then what
    // recovery does, and whether the book has a passphrase after it.
    let steps = [
        // Removing.
        ([enc, key, half, None, None], Recovery::Discarded, true),
        ([enc, key, plain, None, None], Recovery::Discarded, true),
        ([enc, key, plain, None, marker], Recovery::Discarded, true),
        ([plain, key, None, None, marker], Recovery::Finished, false),
        ([plain, None, None, None, marker], Recovery::Finished, false),
        ([plain, None, None, None, None], Recovery::Nothing, false),
        // Setting.
        ([plain, None, half, None, None], Recovery::Discarded, false),
        ([plain, None, enc, None, None], Recovery::Discarded, false),
        ([plain, None, enc, key, None], Recovery::Discarded, false),
        ([enc, None, None, key, None], Recovery::Finished, true),
        ([enc, key, None, None, None], Recovery::Nothing, true),
    ];
    for (n, (on_disk, recovery, encrypted)) in steps.into_iter().enumerate() {
        let dir = tempfile::tempdir().unwrap();
        let files = BookFiles::in_folder(dir.path());
        let places = [
            files.db.clone(),
            files.key.clone(),
            with_suffix(&files.db, ".new"),
            with_suffix(&files.key, ".new"),
            with_suffix(&files.key, ".remove"),
        ];
        for (from, to) in on_disk.iter().zip(&places) {
            if let Some(from) = from {
                std::fs::copy(from, to).unwrap();
            }
        }
        assert_eq!(book::recover(&files).unwrap(), recovery, "step {n}");
        assert_no_leftovers(&files, encrypted);
        let p = encrypted.then(|| pass("secret"));
        let open = book::unlock(&files, p.as_ref()).unwrap();
        assert_eq!(chosen(&open.db), !encrypted, "step {n}");
    }
}

/// A change that cannot be written leaves the open book open, as it was.
#[test]
fn a_change_that_fails_leaves_the_book_open() {
    let dir = tempfile::tempdir().unwrap();
    let (files, open) = sample_book(dir.path(), Some("secret"));
    let expected = fingerprint(&open.db);
    let mut current = Some(open);
    let block = |p: PathBuf| {
        std::fs::create_dir(&p).unwrap();
        std::fs::write(p.join("x"), b"x").unwrap();
        p
    };
    for suffix in [".remove", ".new"] {
        let blocked = block(with_suffix(&files.key, suffix));
        let removing = current.as_ref().unwrap().key_file.is_some();
        let changed = if removing {
            book::remove_passphrase(&files, &mut current, &pass("secret"), &clock())
        } else {
            book::set_passphrase(&files, &mut current, &pass("p"), &clock())
        };
        assert!(changed.is_err());
        let open = current.as_ref().unwrap();
        assert_eq!(open.key_file.is_some(), removing);
        assert_eq!(fingerprint(&open.db), expected);
        std::fs::remove_dir_all(&blocked).unwrap();
        if removing {
            book::remove_passphrase(&files, &mut current, &pass("secret"), &clock()).unwrap();
        }
    }
}

/// A key file beside a book without a passphrase may be the only way into
/// another database: it is never used, replaced, or removed.
#[test]
fn a_stray_key_file_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let out = tempfile::tempdir().unwrap();
    let files = BookFiles::in_folder(dir.path());
    let mut current = Some(book::create(&files, None, &clock()).unwrap());
    std::fs::write(&files.key, b"another book's").unwrap();
    let kept = |f: &BookFiles| assert_eq!(std::fs::read(&f.key).unwrap(), b"another book's");

    let e = book::set_passphrase(&files, &mut current, &pass("p"), &clock()).unwrap_err();
    assert!(e.to_string().contains("is not this book's"), "{e}");
    kept(&files);
    let path = backup_of(current.as_mut().unwrap(), out.path());
    let opened = backup::open(&path, None, &clock()).unwrap();
    book::restore(&files, &mut current, &opened, &clock()).unwrap();
    kept(&files);
    drop(current);
    drop(book::unlock(&files, None).unwrap());
    assert!(book::convert(&files, &pass("p"), &clock()).is_err());
    kept(&files);
    book::unlock(&files, None).unwrap();
}

#[test]
fn a_book_without_a_passphrase_is_renamed_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let (files, open) = sample_book(dir.path(), None);
    let expected = fingerprint(&open.db);
    let mut current = Some(open);
    let renamed = book::rename_open(&files, &mut current, "carol", None, &clock()).unwrap();
    assert_eq!(fingerprint(&current.unwrap().db), expected);
    assert!(!files.db.exists() && !renamed.key.exists());
    book::unlock(&renamed, None).unwrap();
}

/// UI-085: a copy has the passphrase chosen for it, not its source's.
#[test]
fn a_copy_of_either_kind_is_what_was_chosen_for_it() {
    use kansha_core::book::Contents;
    use kansha_core::newbook::{CopyBalances, CopyOptions};
    for (from, to) in [(None, Some("new")), (Some("secret"), None)] {
        let dir = tempfile::tempdir().unwrap();
        let (_files, source) = sample_book(dir.path(), from);
        let files = BookFiles::named(dir.path(), "copy").unwrap();
        let p = to.map(pass);
        let opts = CopyOptions {
            balances: CopyBalances::Zero,
            closed_accounts: true,
        };
        let contents = Contents::Copy(&source.db, &opts);
        let made = book::create_with(&files, p.as_ref(), &clock(), contents).unwrap();
        assert_eq!(chosen(&made.db), to.is_none());
        assert_eq!(chosen(&source.db), from.is_none());
        drop(made);
        assert_no_leftovers(&files, to.is_some());
        book::unlock(&files, p.as_ref()).unwrap();
    }
}
