//! A book's files and their lifecycle: first-run setup, conversion of the
//! unencrypted prototype database, unlocking, and installing a restore
//! (SECU-010, SECU-020, SECU-080, SECU-090, BAK-070).
//!
//! A book is two files side by side: the SQLCipher database and its key
//! file (`barton2026.db`, `barton2026.key`). The book's name is the
//! database's file name without `.db`; it names the book's backups
//! (BAK-035). The first book is `kansha`.
//!
//! A book without a passphrase (SECU-015) is the database alone, not
//! encrypted. The user chose that, and the book says so: see
//! [`settings::no_passphrase`].
//!
//! A third file, `barton2026.lock`, is empty: the copy of Kansha that has
//! the book open holds an operating-system lock on it (UI-080).

use std::fs::{File, TryLockError};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;

use crate::backup;
use crate::date::Clock;
use crate::error::{Error, Result};
use crate::newbook;
use crate::persistence::{Db, Origin};
use crate::security::{DbKey, KeyFile, Passphrase, PublicKey, sync_folder, write_atomic};
use crate::settings;

/// Longest book name.
const NAME_MAX: usize = 40;

/// Check a name for a new or renamed book: 1 to 40 letters, digits, `-`,
/// and `_`, starting with a letter or digit. Safe as a file name on every
/// platform and inside backup file names.
pub fn validate_name(name: &str) -> Result<()> {
    let ok_char = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    let starts_ok = name
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphanumeric());
    if name.is_empty() || name.len() > NAME_MAX || !starts_ok || !name.chars().all(ok_char) {
        return Err(Error::Invalid(format!(
            "a book name is 1 to {NAME_MAX} letters, digits, - or _, starting with a letter \
             or digit (not {name:?})"
        )));
    }
    Ok(())
}

/// The database file and its key file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BookFiles {
    pub db: PathBuf,
    pub key: PathBuf,
}

impl BookFiles {
    /// `kansha.db` and `kansha.key` in `folder`.
    pub fn in_folder(folder: &Path) -> BookFiles {
        BookFiles::at(folder.join("kansha.db"))
    }

    /// The database at `db`; the key file beside it, same name, `.key`.
    pub fn at(db: PathBuf) -> BookFiles {
        BookFiles {
            key: db.with_extension("key"),
            db,
        }
    }

    /// The book `name` in `folder`: `<name>.db` and `<name>.key`.
    pub fn named(folder: &Path, name: &str) -> Result<BookFiles> {
        validate_name(name)?;
        Ok(BookFiles::at(folder.join(format!("{name}.db"))))
    }

    /// The book's name: the database's file name without `.db`.
    pub fn name(&self) -> String {
        self.db
            .file_stem()
            .map_or_else(|| "kansha".to_owned(), |s| s.to_string_lossy().into_owned())
    }

    /// The folder the book's files are in.
    pub fn folder(&self) -> PathBuf {
        self.db
            .parent()
            .map_or_else(PathBuf::new, Path::to_path_buf)
    }

    /// Marks a rename to this book in progress; holds the old name.
    fn rename_marker(&self) -> PathBuf {
        self.db.with_extension("rename")
    }

    /// The file [`lock`] locks: beside the database itself, so a book
    /// reached through a link has one lock.
    fn lock_path(&self) -> PathBuf {
        self.db
            .canonicalize()
            .unwrap_or_else(|_| self.db.clone())
            .with_extension("lock")
    }
}

/// This copy of Kansha has the book to itself while it holds this
/// (UI-080). The operating system lets go when the last clone is dropped,
/// or the program ends in any way.
#[derive(Debug, Clone)]
pub struct BookLock {
    /// `None` where the folder cannot lock files.
    _file: Option<Arc<File>>,
}

/// Take the book's lock; refused while another copy of Kansha has the
/// book open. The database file itself is never locked or opened here:
/// closing it again would drop SQLite's own locks on it. A folder that
/// cannot lock files (some network mounts) is used without.
pub fn lock(files: &BookFiles) -> Result<BookLock> {
    try_lock(files)?
        .ok_or_else(|| Error::Invalid("this book is already open in another Kansha window".into()))
}

/// [`lock`]; `None` when another copy holds it.
fn try_lock(files: &BookFiles) -> Result<Option<BookLock>> {
    let path = files.lock_path();
    if !path.parent().is_some_and(Path::is_dir) && !files.folder().as_os_str().is_empty() {
        return Err(Error::Io(format!(
            "there is no folder {}",
            files.folder().display()
        )));
    }
    let without = |e: &std::io::Error| {
        eprintln!("{} cannot be locked: {e}", path.display());
        Ok(Some(BookLock { _file: None }))
    };
    let file = match File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
    {
        Ok(f) => f,
        Err(e) => return without(&e),
    };
    match file.try_lock() {
        Ok(()) => Ok(Some(BookLock {
            _file: Some(Arc::new(file)),
        })),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => without(&e),
    }
}

/// What is on disk (SECU-080, SECU-090).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum BookState {
    /// No database: first-run setup (create or restore).
    New,
    /// An unencrypted database: a book without a passphrase when
    /// [`no_passphrase_chosen`], otherwise setup asks once.
    Unencrypted,
    /// An encrypted database and its key file: ask for the passphrase.
    Locked,
    /// An encrypted database without its key file: only a restore helps.
    KeyMissing,
}

const SQLITE_HEADER: &[u8; 16] = b"SQLite format 3\0";

/// Look at the files, without opening anything.
pub fn state(files: &BookFiles) -> Result<BookState> {
    if !files.db.is_file() {
        return Ok(BookState::New);
    }
    let mut header = Vec::with_capacity(16);
    std::fs::File::open(&files.db)?
        .take(16)
        .read_to_end(&mut header)?;
    Ok(if header.is_empty() {
        BookState::New
    } else if header == SQLITE_HEADER {
        BookState::Unencrypted
    } else if files.key.is_file() {
        BookState::Locked
    } else {
        BookState::KeyMissing
    })
}

/// Whether a closed, unencrypted book is one the user chose to have
/// without a passphrase (SECU-015), so that it opens without asking.
/// `true` as well when opening it is what will tell what is wrong: it is
/// open in another copy of Kansha, or a newer one made it.
pub fn no_passphrase_chosen(files: &BookFiles) -> Result<bool> {
    if state(files)? != BookState::Unencrypted {
        return Ok(false);
    }
    let Some(_lock) = try_lock(files)? else {
        return Ok(true);
    };
    let chosen =
        Db::open_existing(&files.db, None).and_then(|db| settings::no_passphrase(db.conn()));
    Ok(match chosen {
        Ok(chosen) => chosen,
        Err(e) => matches!(e, Error::SchemaTooNew { .. }),
    })
}

/// An open book.
#[derive(Debug)]
pub struct OpenBook {
    pub db: Db,
    /// `None`: a book without a passphrase (SECU-015).
    pub key_file: Option<KeyFile>,
    /// Declared last, so the database is closed before the lock goes.
    lock: BookLock,
}

impl OpenBook {
    /// The key file, for what only a book with a passphrase has.
    pub fn keys(&self) -> Result<&KeyFile> {
        self.key_file
            .as_ref()
            .ok_or_else(|| Error::Invalid("this book has no passphrase".into()))
    }

    /// The public key import files are archived to (MIG-170); `None` for a
    /// book without a passphrase.
    pub fn public_key(&self) -> Result<Option<PublicKey>> {
        self.key_file.as_ref().map(KeyFile::public_key).transpose()
    }

    /// The database key; `None` for a book without a passphrase, which
    /// ignores any given.
    fn db_key(&self, passphrase: Option<&Passphrase>) -> Result<Option<DbKey>> {
        self.key_file
            .as_ref()
            .map(|k| Ok(k.unlock(passphrase.ok_or_else(needs_passphrase)?)?.db_key))
            .transpose()
    }
}

fn needs_passphrase() -> Error {
    Error::Invalid("this book needs its passphrase".into())
}

/// The key file and database key of a new or replaced book; `None` for
/// one without a passphrase.
type NewKeys = Option<(KeyFile, DbKey)>;

fn new_keys(passphrase: Option<&Passphrase>) -> Result<NewKeys> {
    passphrase.map(KeyFile::create).transpose()
}

/// `path` with `suffix` appended to its name.
fn sidecar(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

fn remove_if_present(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(Error::Io(format!("cannot remove {}: {e}", path.display()))),
    }
}

/// Make the renames and removals beside `path` durable before the next
/// step (see [`sync_folder`]).
fn synced(path: &Path) -> Result<()> {
    sync_folder(path).map_err(|e| {
        Error::Io(format!(
            "cannot save the changes to the folder of {}: {e}",
            path.display()
        ))
    })
}

/// SQLite's journal files beside a database.
fn remove_journals(db: &Path) -> Result<()> {
    remove_if_present(&sidecar(db, "-wal"))?;
    remove_if_present(&sidecar(db, "-shm"))
}

fn expect_state(files: &BookFiles, want: BookState) -> Result<()> {
    let found = state(files)?;
    if found != want {
        return Err(Error::Invalid(format!(
            "expected the book to be {want:?}, found {found:?}"
        )));
    }
    Ok(())
}

/// Marks that the key file goes once the database without a passphrase
/// is in place. A key file is never removed without it.
fn remove_marker(files: &BookFiles) -> PathBuf {
    sidecar(&files.key, ".remove")
}

/// What [`commit`] does with the key file, after the database.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyStep {
    /// The staged key file takes its place.
    Replace,
    /// The book has no passphrase any more: the key file goes.
    Remove,
    /// Neither the old book nor the new one has a passphrase. A key file
    /// that is there is another database's.
    Leave,
}

/// Write `db` beside the book's files (`.new`), ready for [`commit`]:
/// under its key, with the key file; or without a passphrase, with the
/// marker that removes the key file. `over_plain`: the book there now has
/// no passphrase.
/// The caller holds the book's lock. What an earlier replacement left is
/// finished or cleared first: a staged key file from it must never be
/// taken for this one's.
fn stage(
    files: &BookFiles,
    db: &Db,
    keys: &NewKeys,
    over_plain: bool,
    clock: &dyn Clock,
) -> Result<KeyStep> {
    recover_locked(files)?;
    if over_plain && keys.is_some() && files.key.exists() {
        return Err(Error::Invalid(format!(
            "{} is not this book's, which has no passphrase; move it to another folder first",
            files.key.display()
        )));
    }
    let db_tmp = sidecar(&files.db, ".new");
    remove_if_present(&db_tmp)?;
    remove_journals(&db_tmp)?;
    let key = keys.as_ref().map(|(_, key)| key);
    db.export(&db_tmp, key)?;
    // The book says which kind it is before it is in place.
    if settings::no_passphrase(db.conn())? != keys.is_none() {
        let mut staged = Db::open_existing(&db_tmp, key)?;
        settings::record_no_passphrase(&mut staged, keys.is_none(), clock)?;
        staged.checkpoint()?;
    }
    match keys {
        Some((key_file, _)) => {
            key_file.write(&sidecar(&files.key, ".new"))?;
            Ok(KeyStep::Replace)
        }
        None if over_plain => Ok(KeyStep::Leave),
        None => {
            write_atomic(&remove_marker(files), b"")?;
            Ok(KeyStep::Remove)
        }
    }
}

/// Whether changes may still be waiting in `db`'s `-wal` file.
fn has_wal(db: &Path) -> bool {
    std::fs::metadata(sidecar(db, "-wal")).is_ok_and(|m| m.len() > 0)
}

/// Rename the staged files into place: the database, then the key file,
/// or remove that one.
/// No connection to `files.db` may be open. The folder is synced after
/// each rename: [`recover`] relies on the database's rename reaching the
/// disk before the key file's. Refused while the old database has changes
/// in its `-wal` file, which would be lost, unless `kept` says a copy of
/// both is kept.
fn commit(files: &BookFiles, step: KeyStep, kept: bool) -> Result<()> {
    if !kept && files.db.is_file() && has_wal(&files.db) {
        return Err(Error::Io(format!(
            "{} has changes not yet written to the database; open the book and close it, \
             then try again",
            sidecar(&files.db, "-wal").display()
        )));
    }
    remove_journals(&files.db)?;
    std::fs::rename(sidecar(&files.db, ".new"), &files.db)
        .map_err(|e| Error::Io(format!("cannot replace {}: {e}", files.db.display())))?;
    synced(&files.db)?;
    match step {
        KeyStep::Replace => replace_key(files),
        KeyStep::Remove => remove_key(files),
        KeyStep::Leave => Ok(()),
    }
}

/// Put the staged key file in place.
fn replace_key(files: &BookFiles) -> Result<()> {
    std::fs::rename(sidecar(&files.key, ".new"), &files.key)
        .map_err(|e| Error::Io(format!("cannot replace {}: {e}", files.key.display())))?;
    synced(&files.key)
}

/// Remove the key file, then the marker that says to.
fn remove_key(files: &BookFiles) -> Result<()> {
    remove_if_present(&files.key)?;
    synced(&files.key)?;
    remove_if_present(&remove_marker(files))?;
    synced(&files.key)
}

/// What [`recover`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Recovery {
    /// No replacement was interrupted.
    Nothing,
    /// The database had been renamed into place: the key file now is too,
    /// or is gone from a book that has no passphrase any more.
    Finished,
    /// The swap had not started: the staged files are gone and the old
    /// book stays.
    Discarded,
}

/// Finish or undo a replacement of the book's files (setup's conversion,
/// restore, a passphrase set or removed) that a crash interrupted. Call it before anything looks at or
/// opens the book. [`stage`] writes the database, then the key file or
/// the marker to remove it; [`commit`] deals with them in that order. So:
/// - only the staged key file or the marker is left: the database was
///   renamed, finish;
/// - the staged database is there: the swap never started, delete what
///   was staged, the key file and marker first: one left alone would
///   read as the case above, and replace or remove the good key file.
///
/// Nothing is done while another copy of Kansha has the book open: what
/// looks interrupted is its work under way.
pub fn recover(files: &BookFiles) -> Result<Recovery> {
    let left = [
        files.rename_marker(),
        sidecar(&files.db, ".new"),
        sidecar(&files.key, ".new"),
        remove_marker(files),
    ];
    if !left.iter().any(|p| p.exists()) {
        return Ok(Recovery::Nothing);
    }
    match try_lock(files)? {
        Some(_lock) => recover_locked(files),
        None => Ok(Recovery::Nothing),
    }
}

/// [`recover`] for a caller that holds the book's lock.
fn recover_locked(files: &BookFiles) -> Result<Recovery> {
    if let Some(old) = marked_rename(files)? {
        // Another copy may have the book open under its old name.
        let Some(_old_lock) = try_lock(&old)? else {
            return Ok(Recovery::Nothing);
        };
        finish_rename(&old, files)?;
        return Ok(Recovery::Finished);
    }
    let db_new = sidecar(&files.db, ".new");
    let key_new = sidecar(&files.key, ".new");
    if db_new.exists() {
        remove_if_present(&key_new)?;
        remove_if_present(&remove_marker(files))?;
        synced(&files.key)?;
        remove_if_present(&db_new)?;
        remove_journals(&db_new)?;
        synced(&files.db)?;
        return Ok(Recovery::Discarded);
    }
    // Only a file: Windows would put a folder of that name in the key
    // file's place.
    if key_new.is_file() {
        replace_key(files)?;
        return Ok(Recovery::Finished);
    }
    if remove_marker(files).is_file() {
        remove_key(files)?;
        return Ok(Recovery::Finished);
    }
    Ok(Recovery::Nothing)
}

/// Rename a closed book to `name` in its folder (both files, its inbox
/// and its names copy; its backups then carry the new name). Refused when
/// a book of that name is there, or this one is open. See [`rename_open`].
pub fn rename(files: &BookFiles, name: &str) -> Result<BookFiles> {
    let lock = lock(files)?;
    rename_locked(files, name, lock).map(|(renamed, _)| renamed)
}

/// Rename the open book to `name` (UI-080): close it, rename, open it
/// again. The other copies of Kansha are kept out throughout. When the
/// rename fails, the book is open again under its old name, or `current`
/// is `None` if that failed too. A book without a passphrase needs none.
pub fn rename_open(
    files: &BookFiles,
    current: &mut Option<OpenBook>,
    name: &str,
    passphrase: Option<&Passphrase>,
    clock: &dyn Clock,
) -> Result<BookFiles> {
    let open = open_book(current)?;
    // A wrong passphrase changes nothing.
    let key = open.db_key(passphrase)?;
    open.db.checkpoint()?;
    let (key_file, lock) = (open.key_file.clone(), open.lock.clone());
    *current = None;
    match rename_locked(files, name, lock.clone()) {
        Ok((renamed, lock)) => {
            let mut open = open_with(&renamed, key.as_ref(), key_file, lock)?;
            identify_or_warn(&mut open, &renamed, clock);
            *current = Some(open);
            Ok(renamed)
        }
        Err(e) => {
            *current = open_with(files, key.as_ref(), key_file, lock).ok();
            Err(e)
        }
    }
}

/// [`rename`] for a caller that holds the book's lock; returns the lock
/// on the new name. A marker beside the new files holds the old name
/// until both renames are done, so [`recover`] can finish one a crash
/// interrupted.
fn rename_locked(files: &BookFiles, name: &str, held: BookLock) -> Result<(BookFiles, BookLock)> {
    let target = BookFiles::named(&files.folder(), name)?;
    if target == *files {
        return Err(Error::Invalid(format!("the book is already named {name}")));
    }
    if target.db.exists() || target.key.exists() {
        return Err(Error::Invalid(format!(
            "a book named {name} is already in {}",
            files.folder().display()
        )));
    }
    if !files.db.is_file() {
        return Err(Error::Invalid(format!(
            "no database at {}",
            files.db.display()
        )));
    }
    let old_lock_path = files.lock_path();
    let lock = lock(&target)?;
    // Left by a book that is gone: never read as this one's.
    remove_journals(&target.db)?;
    write_atomic(&target.rename_marker(), files.name().as_bytes())?;
    finish_rename(files, &target)?;
    // The old name's lock file has no book now.
    drop(held);
    let _ = std::fs::remove_file(old_lock_path);
    Ok((target, lock))
}

/// The book being renamed to `target`, under its old name; `None` when no
/// rename is marked.
fn marked_rename(target: &BookFiles) -> Result<Option<BookFiles>> {
    let marker = target.rename_marker();
    match std::fs::read_to_string(&marker) {
        Ok(n) => Ok(Some(BookFiles::at(
            target.folder().join(format!("{}.db", n.trim())),
        ))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::Io(format!("cannot read {}: {e}", marker.display()))),
    }
}

/// Move whichever of the old book's files is still under its old name to
/// `target`, then drop the marker. The database goes first: from then on
/// the book opens only under its new name, where [`recover`] brings the
/// rest. Its `-wal` file, when there is one, holds changes the database
/// does not have yet, and goes with it.
fn finish_rename(old: &BookFiles, target: &BookFiles) -> Result<()> {
    let marker = target.rename_marker();
    let (old_wal, new_wal) = (sidecar(&old.db, "-wal"), sidecar(&target.db, "-wal"));
    let moves = [
        (&old.db, &target.db),
        (&old_wal, &new_wal),
        (&old.key, &target.key),
    ];
    for (from, to) in moves {
        if from.is_file() && !to.exists() {
            std::fs::rename(from, to)
                .map_err(|e| Error::Io(format!("cannot rename {}: {e}", from.display())))?;
        }
    }
    remove_if_present(&sidecar(&old.db, "-shm"))?;
    // The inbox and names copy follow the name (CLI-030, CLI-080). The
    // import archive stays: its rows record where each file is. A failed
    // move does not fail the rename.
    if let Err(e) = move_sidecars(old, target) {
        eprintln!("the book was renamed, but {e}");
    }
    // The files are under the new name on disk before the marker goes.
    synced(&marker)?;
    remove_if_present(&marker)?;
    synced(&marker)
}

/// Move `<old>-inbox/`'s files into `<new>-inbox/` (the whole folder
/// when there is none) and `<old>-names.txt` to `<new>-names.txt`. No
/// file is overwritten: one whose name is taken stays where it is.
fn move_sidecars(old: &BookFiles, new: &BookFiles) -> Result<()> {
    use crate::entries::sidecar::{inbox_folder, names_copy_path};
    let io =
        |what: &Path, e: std::io::Error| Error::Io(format!("cannot move {}: {e}", what.display()));
    let (from, to) = (inbox_folder(old), inbox_folder(new));
    if from.is_dir() {
        if !to.exists() {
            std::fs::rename(&from, &to).map_err(|e| io(&from, e))?;
        } else {
            for entry in std::fs::read_dir(&from).map_err(|e| io(&from, e))? {
                let path = entry.map_err(|e| io(&from, e))?.path();
                let Some(name) = path.file_name() else {
                    continue;
                };
                let dest = to.join(name);
                if path.is_file() && !dest.exists() {
                    std::fs::rename(&path, &dest).map_err(|e| io(&path, e))?;
                }
            }
            // Only when empty: a file whose name was taken stays.
            let _ = std::fs::remove_dir(&from);
        }
    }
    let (from, to) = (names_copy_path(old), names_copy_path(new));
    if from.is_file() && !to.exists() {
        std::fs::rename(&from, &to).map_err(|e| io(&from, e))?;
    }
    Ok(())
}

/// Open the book's database with its key, if it has one, under a lock
/// already held.
fn open_with(
    files: &BookFiles,
    key: Option<&DbKey>,
    key_file: Option<KeyFile>,
    lock: BookLock,
) -> Result<OpenBook> {
    Ok(OpenBook {
        db: Db::open_existing(&files.db, key)?,
        key_file,
        lock,
    })
}

/// Which book this is (BAK-040). A book's ID is random and in its
/// database, with the place the book was last opened from, so that its
/// backups are told from those of another book of the same name. Call it
/// when a book is opened, before anything is backed up. A book with no ID
/// gets one, and so does a copy: a book opened from a new place while the
/// one it was copied from is still where it was.
pub fn identify(open: &mut OpenBook, files: &BookFiles, clock: &dyn Clock) -> Result<()> {
    let place = files
        .db
        .canonicalize()
        .unwrap_or_else(|_| files.db.clone())
        .to_string_lossy()
        .into_owned();
    let known = settings::book_identity(open.db.conn())?;
    let id = match &known {
        Some(k) if k.place == place => return Ok(()),
        Some(k) if !Path::new(&k.place).is_file() => k.id.clone(),
        _ => new_id()?,
    };
    open.db.write(clock, Origin::System, |tx| {
        settings::set_book_identity(tx, &settings::BookIdentity { id, place })
    })
}

/// [`identify`]; a failure does not keep the book from opening.
pub fn identify_or_warn(open: &mut OpenBook, files: &BookFiles, clock: &dyn Clock) {
    if let Err(e) = identify(open, files, clock) {
        eprintln!("could not store the book's ID: {e}");
    }
}

/// 16 random bytes in hex.
fn new_id() -> Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|e| Error::Io(format!("no random numbers: {e}")))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// First-run setup, new database (SECU-080): a key pair for the backup
/// passphrase, a random database key, and an empty encrypted database.
/// Without a passphrase, which only the user's explicit choice may ask for
/// (SECU-015): an empty database that is not encrypted, and no key file.
pub fn create(
    files: &BookFiles,
    passphrase: Option<&Passphrase>,
    clock: &dyn Clock,
) -> Result<OpenBook> {
    create_with(files, passphrase, clock, Contents::Empty)
}

/// Open a book just written with `keys`.
fn open_new(files: &BookFiles, keys: NewKeys, held: BookLock) -> Result<OpenBook> {
    match keys {
        Some((key_file, key)) => open_with(files, Some(&key), Some(key_file), held),
        None => open_with(files, None, None, held),
    }
}

/// What a new book starts with (UI-085).
#[derive(Clone, Copy)]
pub enum Contents<'a> {
    /// The built-in categories only.
    Empty,
    /// The built-in categories and the Standard list (P-06).
    Standard,
    /// A copy of the open book `Db` without its transactions.
    Copy(&'a Db, &'a newbook::CopyOptions),
}

/// A new book, as [`create`], starting with `contents` (UI-085). Nothing
/// is left behind if it cannot be made; a copy's source is only read.
pub fn create_with(
    files: &BookFiles,
    passphrase: Option<&Passphrase>,
    clock: &dyn Clock,
    contents: Contents<'_>,
) -> Result<OpenBook> {
    let held = lock(files)?;
    let made = create_locked(files, passphrase, clock, contents, held);
    if made.is_err() && !files.db.exists() {
        // The lock file is all there is of the book.
        let _ = std::fs::remove_file(files.lock_path());
    }
    made
}

fn create_locked(
    files: &BookFiles,
    passphrase: Option<&Passphrase>,
    clock: &dyn Clock,
    contents: Contents<'_>,
    held: BookLock,
) -> Result<OpenBook> {
    recover_locked(files)?;
    expect_state(files, BookState::New)?;
    if files.key.exists() {
        return Err(Error::Invalid(format!(
            "{} already exists; choose another name or folder",
            files.key.display()
        )));
    }
    remove_if_present(&files.db)?;
    let keys = new_keys(passphrase)?;
    let step = match contents {
        Contents::Empty | Contents::Standard => {
            let mut fresh = Db::open_in_memory(clock)?;
            if let Contents::Standard = contents {
                fresh.write(clock, Origin::System, newbook::add_standard_categories)?;
            }
            stage(files, &fresh, &keys, false, clock)?
        }
        Contents::Copy(source, opts) => {
            let step = stage(files, source, &keys, false, clock)?;
            let staged = sidecar(&files.db, ".new");
            let prepared =
                Db::open_existing(&staged, keys.as_ref().map(|(_, key)| key)).and_then(|mut db| {
                    newbook::prepare_copy(&mut db, clock, opts)?;
                    // The copy's own kind: its source's went with the rest
                    // of what belongs to that book.
                    if keys.is_none() {
                        settings::record_no_passphrase(&mut db, true, clock)?;
                    }
                    db.checkpoint()
                });
            if let Err(e) = prepared {
                recover_locked(files)?;
                return Err(e);
            }
            step
        }
    };
    commit(files, step, false)?;
    let mut open = open_new(files, keys, held)?;
    identify_or_warn(&mut open, files, clock);
    Ok(open)
}

/// First-run setup over an unencrypted database (SECU-080):
/// the same keys as [`create`]; the data is copied into the encrypted
/// database, which then replaces the unencrypted file. To keep it without
/// a passphrase, [`unlock`] it and [`settings::record_no_passphrase`].
pub fn convert(files: &BookFiles, passphrase: &Passphrase, clock: &dyn Clock) -> Result<OpenBook> {
    let held = lock(files)?;
    recover_locked(files)?;
    expect_state(files, BookState::Unencrypted)?;
    let keys = new_keys(Some(passphrase))?;
    // Brought up to date first, so the copy is at the latest schema.
    let plain = Db::open(&files.db, clock)?;
    let step = stage(files, &plain, &keys, true, clock)?;
    plain.checkpoint()?;
    drop(plain);
    commit(files, step, false)?;
    let mut open = open_new(files, keys, held)?;
    identify_or_warn(&mut open, files, clock);
    Ok(open)
}

/// Unlock with the backup passphrase (SECU-020), or open a book that has
/// none (SECU-015). Refused while another
/// copy of Kansha has the book open (UI-080). The database is **not**
/// migrated: back up first when [`Db::needs_migration`] (BAK-020); and
/// call [`identify`] before that.
pub fn unlock(files: &BookFiles, passphrase: Option<&Passphrase>) -> Result<OpenBook> {
    let held = lock(files)?;
    recover_locked(files)?;
    let plain = state(files)? == BookState::Unencrypted;
    let Some(passphrase) = passphrase else {
        if !plain {
            return Err(needs_passphrase());
        }
        return open_with(files, None, None, held);
    };
    if plain {
        return Err(Error::Invalid("this book has no passphrase".into()));
    }
    let key_file = KeyFile::read(&files.key)?;
    let key = key_file.unlock(passphrase)?.db_key;
    open_with(files, Some(&key), Some(key_file), held)
}

/// Give the open book, which has none, a passphrase (SECU-015): the same
/// data in a new encrypted database, with a key file. Back up first. When
/// it cannot be done the book is open as it was, or `current` is `None` if
/// that failed too.
pub fn set_passphrase(
    files: &BookFiles,
    current: &mut Option<OpenBook>,
    passphrase: &Passphrase,
    clock: &dyn Clock,
) -> Result<()> {
    if open_book(current)?.key_file.is_some() {
        return Err(Error::Invalid("this book already has a passphrase".into()));
    }
    replace_keys(files, current, None, new_keys(Some(passphrase))?, clock)
}

/// Remove the open book's passphrase (SECU-015), after checking it: the
/// same data in a database that is not encrypted, and no key file. As
/// [`set_passphrase`] otherwise.
pub fn remove_passphrase(
    files: &BookFiles,
    current: &mut Option<OpenBook>,
    passphrase: &Passphrase,
    clock: &dyn Clock,
) -> Result<()> {
    let old = open_book(current)?.keys()?.unlock(passphrase)?.db_key;
    replace_keys(files, current, Some(old), None, clock)
}

fn open_book(current: &Option<OpenBook>) -> Result<&OpenBook> {
    current
        .as_ref()
        .ok_or_else(|| Error::Invalid("no book is open".into()))
}

/// Write the open book again under `keys` and open that; `old` is its
/// database key now.
fn replace_keys(
    files: &BookFiles,
    current: &mut Option<OpenBook>,
    old: Option<DbKey>,
    keys: NewKeys,
    clock: &dyn Clock,
) -> Result<()> {
    let open = open_book(current)?;
    let (key_file, held) = (open.key_file.clone(), open.lock.clone());
    let staged = stage(files, &open.db, &keys, old.is_none(), clock)
        .and_then(|step| open.db.checkpoint().map(|()| step));
    let step = match staged {
        Ok(step) => step,
        Err(e) => {
            if let Err(again) = recover_locked(files) {
                eprintln!("could not clear the unfinished change: {again}");
            }
            return Err(e);
        }
    };
    *current = None;
    if let Err(e) = commit(files, step, false)
        && !matches!(recover_locked(files), Ok(Recovery::Finished))
    {
        *current = open_with(files, old.as_ref(), key_file, held).ok();
        return Err(e);
    }
    *current = Some(open_new(files, keys, held)?);
    Ok(())
}

/// Replace the book with an opened backup (BAK-070) and open it, in
/// `current`: a new database key, the backup's key pair (so the backup's
/// passphrase now opens the book), or neither when the backup has no
/// passphrase (SECU-015). An open book must be backed up first.
/// A book that is there but not open cannot be backed up: a copy of its
/// files is kept beside it, and its database's path returned.
///
/// The backup is written in full before anything closes, so most
/// failures, a full disk among them, leave the open book open. After a
/// later one `current` is `None` and the files are the old book's, or the
/// restored one's once [`unlock`] has finished the swap.
pub fn restore(
    files: &BookFiles,
    current: &mut Option<OpenBook>,
    opened: &backup::Opened,
    clock: &dyn Clock,
) -> Result<Option<PathBuf>> {
    let held = match current.as_ref() {
        Some(open) => open.lock.clone(),
        None => {
            let held = lock(files)?;
            recover_locked(files)?;
            held
        }
    };
    let was = match current.as_ref() {
        Some(open) => settings::book_identity(open.db.conn())?,
        None => None,
    };
    // An open database's file is not opened again to look: see [`lock`].
    let over_plain = match current.as_ref() {
        Some(open) => open.key_file.is_none(),
        None => state(files)? == BookState::Unencrypted,
    };
    let keys: NewKeys = match &opened.keys {
        Some(k) => {
            let key = DbKey::generate()?;
            Some((
                KeyFile::for_restore(&k.private_key, &k.locked_key, &key)?,
                key,
            ))
        }
        None => None,
    };
    let ready = stage(files, &opened.db, &keys, over_plain, clock).and_then(|step| {
        let aside = match current.as_ref() {
            Some(open) => open.db.checkpoint().map(|()| None),
            None => keep_aside(files, clock),
        };
        Ok((step, aside?))
    });
    let (step, aside) = match ready {
        Ok(ready) => ready,
        Err(e) => {
            if let Err(again) = recover_locked(files) {
                eprintln!("could not clear the unfinished restore: {again}");
            }
            return Err(e);
        }
    };
    *current = None;
    if let Err(e) = commit(files, step, aside.is_some()) {
        // Undone, the old book is on disk; finished, the restored one is.
        if !matches!(recover_locked(files), Ok(Recovery::Finished)) {
            return Err(e);
        }
    }
    let mut open = open_new(files, keys, held)?;
    // The book stays the one it was, whichever book the backup is of.
    if let Some(was) = was {
        open.db.write(clock, Origin::System, |tx| {
            settings::set_book_identity(tx, &was)
        })?;
    }
    identify_or_warn(&mut open, files, clock);
    *current = Some(open);
    Ok(aside)
}

/// Copy a closed book's files to `<name>-before-restore-<time>` beside
/// them, a book of its own that opens with the old passphrase; `None`
/// when there are none. Copied, not moved, so that a crash leaves the
/// book as it was.
fn keep_aside(files: &BookFiles, clock: &dyn Clock) -> Result<Option<PathBuf>> {
    if !files.db.is_file() && !files.key.is_file() {
        return Ok(None);
    }
    // 2026-09-29T18:30:12Z → 20260929-183012Z
    let now = clock.now().to_string();
    let stamp = format!(
        "{}-{}Z",
        now[..10].replace('-', ""),
        now[11..19].replace(':', "")
    );
    let base = format!("{}-before-restore-{stamp}", files.name());
    let free = |f: &BookFiles| !f.db.exists() && !f.key.exists();
    let mut kept = BookFiles::at(files.folder().join(format!("{base}.db")));
    let mut n = 2;
    while !free(&kept) {
        kept = BookFiles::at(files.folder().join(format!("{base}-{n}.db")));
        n += 1;
    }
    let copies = [
        (files.db.clone(), kept.db.clone()),
        (sidecar(&files.db, "-wal"), sidecar(&kept.db, "-wal")),
        (files.key.clone(), kept.key.clone()),
    ];
    let copied = copies
        .iter()
        .filter(|(from, _)| from.is_file())
        .try_for_each(|(from, to)| {
            std::fs::copy(from, to)
                .and_then(|_| File::options().write(true).open(to)?.sync_all())
                .map_err(|e| Error::Io(format!("cannot copy {}: {e}", from.display())))
        })
        .and_then(|()| synced(&kept.db));
    if let Err(e) = copied {
        for (_, to) in &copies {
            let _ = std::fs::remove_file(to);
        }
        return Err(e);
    }
    Ok(Some(kept.db))
}

/// Change the backup passphrase (SECU-040): writes the new key file and
/// returns it.
pub fn change_passphrase(
    files: &BookFiles,
    key_file: &KeyFile,
    old: &Passphrase,
    new: &Passphrase,
) -> Result<KeyFile> {
    let changed = key_file.change_passphrase(old, new)?;
    changed.write(&files.key)?;
    Ok(changed)
}

/// The database key as shown to the user (SECU-020), after the
/// passphrase is checked.
pub fn show_key(key_file: &KeyFile, passphrase: &Passphrase) -> Result<String> {
    Ok(key_file.unlock(passphrase)?.db_key.display_value())
}
