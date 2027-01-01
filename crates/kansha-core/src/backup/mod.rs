//! Backups and restore (BAK-010 … BAK-080).
//!
//! A backup is one `.zip` (BAK-035):
//! - `manifest.json`: time, app version, schema version, kind. Nothing
//!   financial; it is readable without the passphrase.
//! - `database.gz.age`: an in-memory snapshot of the database (BAK-050),
//!   gzip-compressed, then encrypted to the backup public key (BAK-060).
//! - `private-key.age`: the private key locked with the backup
//!   passphrase, so a restore needs only this file and the passphrase.
//!
//! The backup of a book without a passphrase (SECU-015) is the same with
//! `database.gz` in place of the last two: anyone can read it, and the
//! manifest says so.
//!
//! Writing needs no passphrase. Each backup's snapshot is integrity-
//! checked before encryption, and the written file is read back and
//! compared (BAK-080). Opening one (restore, Verify backup…) needs the
//! passphrase it was made with, if it has one.

mod compare;
mod retention;
mod timer;

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use compare::{AccountSide, Comparison, ComparisonRow, compare};
pub use retention::{prune, prune_plan};
pub use timer::BackupTimer;

use crate::date::{Clock, Timestamp};
use crate::error::{Error, Result};
use crate::files;
use crate::integrity::{self, IntegrityReport};
use crate::persistence::migrate::LATEST_VERSION;
use crate::persistence::{Db, Origin};
use crate::security::{KeyFile, LockedPrivateKey, Passphrase, PrivateKey, create_new, sync_folder};
use crate::settings;
use crate::text_enum::text_enum;

pub const MANIFEST: &str = "manifest.json";
pub const DATABASE: &str = "database.gz.age";
pub const PRIVATE_KEY: &str = "private-key.age";
/// The database in the backup of a book without a passphrase.
pub const PLAIN_DATABASE: &str = "database.gz";

/// The largest manifest and locked key read; real ones are under 10 KB.
const MAX_SMALL: u64 = 1024 * 1024;
/// The largest backup file and unpacked database read: some twenty times
/// a book of 200,000 transactions.
const MAX_BACKUP: u64 = 4 * 1024 * 1024 * 1024;

/// Backup file format version.
const FORMAT: u32 = 1;
/// File names from before 0.7.0: `kansha-backup-2026-09-29T18-30-12Z-close.zip`.
/// Only the book named `kansha` made them (books had no other name).
const OLD_PREFIX: &str = "kansha-backup-";
const OLD_BOOK: &str = "kansha";
/// What every backup's file name starts with, since 0.118.0.
const NAME_PREFIX: &str = "Kansha-";

text_enum! {
    /// Why a backup was made. Only automatic ones are pruned (BAK-040).
    pub enum BackupKind {
        /// "Back up now" (BAK-030).
        Manual = "manual",
        /// On closing the app (BAK-020).
        Close = "close",
        /// Before a schema migration.
        Migration = "migration",
        /// Before a merge or other bulk change.
        Bulk = "bulk",
        /// Before an import.
        Import = "import",
        /// Of the current database, before a restore replaces it (BAK-070).
        Restore = "restore",
        /// A few minutes after a change (SET-050). Temporary: deleted once
        /// a backup of any other kind, or a newer timeout, exists.
        Timeout = "timeout",
    }
}

impl BackupKind {
    pub fn is_automatic(self) -> bool {
        self != BackupKind::Manual
    }
}

/// `manifest.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Manifest {
    pub format: u32,
    /// The book's name (its database file name); `None` in backups from
    /// before books were named.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book: Option<String>,
    /// The book's ID ([`crate::book::identify`]), which tells books of the
    /// same name apart; `None` in backups from before books had one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub book_id: Option<String>,
    /// UTC.
    pub created_at: Timestamp,
    /// The Kansha that wrote the backup.
    pub app_version: String,
    /// Of a backup made before an upgrade: the Kansha that opened the book
    /// last, whose data this is. `None` in other backups, and when the
    /// book did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upgraded_from: Option<String>,
    pub schema_version: u32,
    pub kind: BackupKind,
    /// Whether opening it needs a passphrase (SECU-015). Every backup from
    /// before 0.118.0, which do not say, does.
    #[serde(default = "yes")]
    pub encrypted: bool,
}

fn yes() -> bool {
    true
}

/// A backup just written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Written {
    pub path: PathBuf,
    pub manifest: Manifest,
    /// Problems the integrity check found in the snapshot. The backup is
    /// written anyway: a backup of a damaged book beats none, and the
    /// problems are reported (INT-040).
    pub integrity_issues: usize,
}

/// The file name for a backup of `book`:
/// `Kansha-0.118.0-barton2026-1790706612-close.zip`, with the time in
/// Unix seconds. `version` is only for people to read: whatever in it is
/// not a letter, digit, or dot becomes a dot, so that the name is one
/// file's and its parts can be told apart.
pub fn file_name(version: &str, book: &str, created_at: Timestamp, kind: BackupKind) -> String {
    let version = version.replace(|c: char| !c.is_ascii_alphanumeric(), ".");
    format!(
        "{NAME_PREFIX}{version}-{book}-{:010}-{}.zip",
        created_at.unix(),
        kind.as_str()
    )
}

/// The time and kind in a file name, if it is a backup of `book`.
pub fn parse_file_name(book: &str, name: &str) -> Option<(Timestamp, BackupKind)> {
    parse_parts(book, name).map(|(t, k, _)| (t, k))
}

/// Time, kind, and sequence of a backup of `book`: sequence 1, or `n`
/// for a `-n` suffix added when the name was taken (a later backup in the
/// same second). Reads the current name style, the one from before
/// 0.118.0 (`barton2026-20260929-183012Z-close.zip`) and, for the book
/// named `kansha`, the one from before 0.7.0. The time is strict, so book
/// `barton` never reads a backup of `barton-2026` as its own.
pub(crate) fn parse_parts(book: &str, name: &str) -> Option<(Timestamp, BackupKind, u32)> {
    let (at, rest) = split_current(book, name)
        .or_else(|| split_dated(book, name))
        .or_else(|| split_oldest(book, name))?;
    let rest = rest.strip_suffix(".zip")?.strip_prefix('-')?;
    let (kind, seq) = match rest.split_once('-') {
        Some((k, n)) if all_digits(n) => (k, n.parse().ok()?),
        Some(_) => return None,
        None => (rest, 1),
    };
    Some((at, kind.parse().ok()?, seq))
}

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

/// `Kansha-<version>-<book>-<10 digits>`, and what follows it.
fn split_current<'a>(book: &str, name: &'a str) -> Option<(Timestamp, &'a str)> {
    let (_version, rest) = name.strip_prefix(NAME_PREFIX)?.split_once('-')?;
    let (seconds, rest) = rest
        .strip_prefix(book)?
        .strip_prefix('-')?
        .split_at_checked(10)?;
    if !all_digits(seconds) {
        return None;
    }
    Some((Timestamp::from_unix(seconds.parse().ok()?)?, rest))
}

/// `<book>-20260929-183012Z`, and what follows it.
fn split_dated<'a>(book: &str, name: &'a str) -> Option<(Timestamp, &'a str)> {
    let (stamp, rest) = name
        .strip_prefix(book)?
        .strip_prefix('-')?
        .split_at_checked(16)?;
    let (date, time) = stamp.strip_suffix('Z')?.split_once('-')?;
    if date.len() != 8 || !all_digits(date) || !all_digits(time) {
        return None;
    }
    let iso = format!(
        "{}-{}-{}T{}:{}:{}Z",
        &date[..4],
        &date[4..6],
        &date[6..],
        &time[..2],
        &time[2..4],
        &time[4..]
    );
    Some((iso.parse().ok()?, rest))
}

/// `kansha-backup-2026-09-29T18-30-12Z`, and what follows it.
fn split_oldest<'a>(book: &str, name: &'a str) -> Option<(Timestamp, &'a str)> {
    if book != OLD_BOOK {
        return None;
    }
    let (stamp, rest) = name.strip_prefix(OLD_PREFIX)?.split_at_checked(20)?;
    let (date, time) = stamp.split_once('T')?;
    Some((
        format!("{date}T{}", time.replace('-', ":")).parse().ok()?,
        rest,
    ))
}

/// Write a backup of `db` into `folder` (BAK-030 … BAK-050, BAK-080).
///
/// `folder` must be an existing folder; nothing is ever created in its
/// place. An existing file is never overwritten: a taken name gets `-2`,
/// `-3`, … before `.zip`. Without a key file, for a book without a
/// passphrase, the backup is not encrypted.
pub fn write(
    db: &mut Db,
    key_file: Option<&KeyFile>,
    folder: &Path,
    book: &str,
    kind: BackupKind,
    app_version: &str,
    clock: &dyn Clock,
) -> Result<Written> {
    check_folder(folder)?;
    let image = Image::take(db)?;
    write_image(image, key_file, folder, book, kind, app_version, clock)
}

fn check_folder(folder: &Path) -> Result<()> {
    if folder.is_dir() {
        return Ok(());
    }
    Err(Error::Io(format!(
        "the backup folder {} does not exist",
        folder.display()
    )))
}

/// A consistent image of the database (BAK-050): the only part of a
/// backup that needs the book.
struct Image {
    bytes: Vec<u8>,
    book_id: Option<String>,
    schema_version: u32,
    /// The Kansha that opened the book last.
    opened_by: Option<String>,
}

impl Image {
    fn take(db: &mut Db) -> Result<Image> {
        Ok(Image {
            bytes: db.snapshot()?,
            book_id: settings::book_identity(db.conn())?.map(|b| b.id),
            schema_version: db.schema_version()?,
            opened_by: settings::opened_by(db.conn())?,
        })
    }
}

/// [`write`] after the snapshot: check the image, compress, encrypt,
/// write, read back. Needs no database connection.
fn write_image(
    image: Image,
    key_file: Option<&KeyFile>,
    folder: &Path,
    book: &str,
    kind: BackupKind,
    app_version: &str,
    clock: &dyn Clock,
) -> Result<Written> {
    check_folder(folder)?;
    let snapshot = Db::from_snapshot(&image.bytes, clock)?;
    let integrity_issues = integrity::check(snapshot.conn())?.issues.len();
    drop(snapshot);

    let manifest = Manifest {
        format: FORMAT,
        book: Some(book.to_owned()),
        book_id: image.book_id,
        created_at: clock.now(),
        app_version: app_version.to_owned(),
        upgraded_from: image
            .opened_by
            .filter(|v| kind == BackupKind::Migration && v != app_version),
        schema_version: image.schema_version,
        kind,
        encrypted: key_file.is_some(),
    };
    let mut payload = gzip(&image.bytes)?;
    drop(image.bytes);
    if let Some(k) = key_file {
        payload = k.public_key()?.encrypt(&payload)?;
    }
    let bytes = build_zip(
        &manifest,
        &payload,
        key_file.map(KeyFile::locked_private_key),
    )?;

    // The version whose data it is: what someone looks for after an
    // upgrade.
    let version = manifest.upgraded_from.as_deref().unwrap_or(app_version);
    let path = free_path(folder, &file_name(version, book, manifest.created_at, kind));
    write_new(&path, &bytes, key_file.is_none())?;

    // Read it back: the same bytes, and a sound structure (BAK-080).
    let back = std::fs::read(&path)?;
    if back != bytes || inspect(&back)? != manifest {
        return Err(Error::Io(format!(
            "the backup {} did not read back correctly",
            path.display()
        )));
    }
    Ok(Written {
        path,
        manifest,
        integrity_issues,
    })
}

/// A backup made by [`back_up`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Done {
    pub written: Written,
    /// The chosen backup folder was missing; the backup went to
    /// Downloads (BAK-030).
    pub folder_missing: bool,
    /// Old automatic backups deleted (BAK-040).
    pub pruned: usize,
}

/// Where backups go (BAK-030): the chosen folder when it is an existing
/// folder; otherwise Downloads, with `true` when a chosen folder is
/// missing. Nothing is created at a missing path.
pub fn target_folder(chosen: Option<&Path>, downloads: Option<&Path>) -> Result<(PathBuf, bool)> {
    if let Some(p) = chosen.filter(|p| p.is_dir()) {
        return Ok((p.to_path_buf(), false));
    }
    let d = downloads
        .filter(|d| d.is_dir())
        .ok_or(Error::NoBackupFolder)?;
    Ok((d.to_path_buf(), chosen.is_some()))
}

/// Back up the book named `book` now, the whole routine (BAK-020 …
/// BAK-080): pick the folder from the book's settings, write and check
/// the backup, prune this book's old automatic ones, and record the
/// backup in the book.
pub fn back_up(
    db: &mut Db,
    key_file: Option<&KeyFile>,
    book: &str,
    downloads: Option<&Path>,
    kind: BackupKind,
    app_version: &str,
    clock: &dyn Clock,
) -> Result<Done> {
    let taken = Taken::take(db, key_file, downloads)?;
    let done = taken.finish(book, kind, app_version, clock)?;
    record(db, &done, clock)?;
    Ok(done)
}

/// What a backup needs from the open book: its image, key, and backup
/// settings. [`back_up`] in three steps, so a caller holding a lock on
/// the book holds it only for [`Taken::take`] and [`record`]; the slow
/// part, [`Taken::finish`], needs no book.
pub struct Taken {
    image: Image,
    key_file: Option<KeyFile>,
    folder: PathBuf,
    folder_missing: bool,
    keep_last: u32,
    keep_months: u32,
}

impl Taken {
    /// Pick the folder (BAK-030) and take the image (BAK-050).
    pub fn take(
        db: &mut Db,
        key_file: Option<&KeyFile>,
        downloads: Option<&Path>,
    ) -> Result<Taken> {
        let s = settings::load(db.conn())?;
        let (folder, folder_missing) =
            target_folder(s.backup_folder.as_deref().map(Path::new), downloads)?;
        Ok(Taken {
            image: Image::take(db)?,
            key_file: key_file.cloned(),
            folder,
            folder_missing,
            keep_last: u32::try_from(s.backup_keep_last).unwrap_or(u32::MAX),
            keep_months: u32::try_from(s.backup_keep_months).unwrap_or(0),
        })
    }

    /// Write and check the backup, then prune this book's old automatic
    /// ones (BAK-040). Nothing is recorded in the book yet.
    pub fn finish(
        self,
        book: &str,
        kind: BackupKind,
        app_version: &str,
        clock: &dyn Clock,
    ) -> Result<Done> {
        let book_id = self.image.book_id.clone();
        let written = write_image(
            self.image,
            self.key_file.as_ref(),
            &self.folder,
            book,
            kind,
            app_version,
            clock,
        )?;
        // Pruning is housekeeping: a failure never fails the backup.
        let pruned = prune(
            &self.folder,
            book,
            book_id.as_deref(),
            clock.now(),
            self.keep_last,
            self.keep_months,
        )
        .map_or(0, |d| d.len());
        Ok(Done {
            written,
            folder_missing: self.folder_missing,
            pruned,
        })
    }
}

/// Record a finished backup in the book (BAK-030, BAK-080).
pub fn record(db: &mut Db, done: &Done, clock: &dyn Clock) -> Result<()> {
    db.write(clock, Origin::System, |tx| {
        settings::record_backup(
            tx,
            done.written.manifest.created_at,
            &done.written.path.to_string_lossy(),
            done.written.integrity_issues,
            done.folder_missing,
        )
    })
}

/// Check a backup file without the passphrase: a zip with exactly our
/// entries, every entry's checksum good, a readable manifest, and `age`
/// headers on the encrypted parts, or a gzip header on the database of a
/// backup without a passphrase. Returns the manifest (shown before
/// the passphrase is asked for, BAK-070).
pub fn read_manifest(path: &Path) -> Result<Manifest> {
    let bytes = files::read(path, MAX_BACKUP)?;
    inspect(&bytes)
}

/// A backup opened, with its passphrase if it has one (BAK-070, BAK-080).
#[derive(Debug)]
pub struct Opened {
    pub manifest: Manifest,
    /// The backup's database, in memory, migrated to this build's schema.
    pub db: Db,
    /// The integrity check of the backup's database.
    pub integrity: IntegrityReport,
    /// `None` for a backup without a passphrase.
    pub keys: Option<BackupKeys>,
}

/// The key pair in an encrypted backup, which a restore keeps.
#[derive(Debug)]
pub struct BackupKeys {
    pub private_key: PrivateKey,
    pub locked_key: LockedPrivateKey,
}

/// Decrypt a backup with the passphrase it was made with, load its
/// database in memory, and run the integrity check. A backup from a newer
/// schema is refused (§21). One without a passphrase needs none, and
/// ignores any given.
pub fn open(path: &Path, passphrase: Option<&Passphrase>, clock: &dyn Clock) -> Result<Opened> {
    let bytes = files::read(path, MAX_BACKUP)?;
    let manifest = inspect(&bytes)?;
    if manifest.schema_version > LATEST_VERSION {
        return Err(Error::SchemaTooNew {
            found: manifest.schema_version,
            supported: LATEST_VERSION,
        });
    }
    let mut zip = zip_archive(&bytes)?;
    let (packed_image, keys) = if manifest.encrypted {
        let passphrase = passphrase.ok_or_else(|| {
            Error::Invalid("this backup needs the passphrase it was made with".into())
        })?;
        let locked_text = String::from_utf8(entry(&mut zip, PRIVATE_KEY, MAX_SMALL)?)
            .map_err(|_| damaged("its private key is not text"))?;
        let locked_key = LockedPrivateKey::from_armored(locked_text);
        let private_key = locked_key.unlock(passphrase)?;
        let data = private_key.decrypt(&entry(&mut zip, DATABASE, packed(&bytes))?)?;
        let keys = BackupKeys {
            private_key,
            locked_key,
        };
        (data, Some(keys))
    } else {
        (entry(&mut zip, PLAIN_DATABASE, packed(&bytes))?, None)
    };
    let image = gunzip(&packed_image)?;
    let db = Db::from_snapshot(&image, clock)?;
    let integrity = integrity::check(db.conn())?;
    Ok(Opened {
        manifest,
        db,
        integrity,
        keys,
    })
}

/// The backup checked at startup (BAK-080): the one the book recorded
/// last, while its file is there; otherwise the newest of this book's
/// backups (named `book`, with its ID) in the backup folder (BAK-030). `None` when there is none.
pub fn latest(
    conn: &rusqlite::Connection,
    book: &str,
    downloads: Option<&Path>,
) -> Result<Option<PathBuf>> {
    let recorded = settings::backup_status(conn)?.last_path.map(PathBuf::from);
    if let Some(p) = recorded.filter(|p| p.is_file()) {
        return Ok(Some(p));
    }
    let chosen = settings::load(conn)?.backup_folder;
    let Ok((folder, _)) = target_folder(chosen.as_deref().map(Path::new), downloads) else {
        return Ok(None);
    };
    let id = settings::book_identity(conn)?.map(|b| b.id);
    let newest = own_names(&folder, book, id.as_deref())?
        .into_iter()
        .filter_map(|n| parse_parts(book, &n).map(|(at, _, seq)| ((at, seq), n)))
        .max();
    Ok(newest.map(|(_, n)| folder.join(n)))
}

/// The backups in `folder` that are this book's: named `book` and, in the
/// manifest, with the ID `id`. One with no ID, or not readable, is counted
/// as this book's by its name alone, but only while no other book of the
/// name has a backup there.
pub(crate) fn own_names(folder: &Path, book: &str, id: Option<&str>) -> Result<Vec<String>> {
    let (mut own, mut unmarked, mut others) = (Vec::new(), Vec::new(), false);
    for e in std::fs::read_dir(folder)? {
        let e = e?;
        if !e.file_type()?.is_file() {
            continue;
        }
        let Some(name) = e.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if parse_parts(book, &name).is_none() {
            continue;
        }
        match marked_id(&e.path()) {
            None => unmarked.push(name),
            Some(found) if Some(found.as_str()) == id => own.push(name),
            Some(_) => others = true,
        }
    }
    if !others {
        own.append(&mut unmarked);
    }
    Ok(own)
}

/// The book ID in a backup's manifest, read without the rest of the file.
fn marked_id(path: &Path) -> Option<String> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).ok()?).ok()?;
    let manifest = zip.by_name(MANIFEST).ok()?;
    // A manifest is a few hundred bytes.
    let manifest: Manifest = serde_json::from_reader(manifest.take(64 * 1024)).ok()?;
    manifest.book_id
}

/// Whether a backup is of the book named `book` with the ID `id`: by the
/// ID, or by the name when the backup has none (BAK-080).
pub fn is_of(manifest: &Manifest, book: &str, id: Option<&str>) -> bool {
    match &manifest.book_id {
        Some(found) => Some(found.as_str()) == id,
        None => manifest.book.as_deref().unwrap_or(OLD_BOOK) == book,
    }
}

/// A full check of one backup file (BAK-080).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verification {
    pub path: PathBuf,
    pub at: Timestamp,
    /// Why it failed; `None` when it passed.
    pub error: Option<String>,
}

/// Decrypt `path` with the passphrase (none for a backup without one),
/// load its database, and run the integrity check (BAK-080). It passes only when it opens and the check
/// finds nothing.
pub fn verify(path: &Path, passphrase: Option<&Passphrase>, clock: &dyn Clock) -> Verification {
    let error = match open(path, passphrase, clock) {
        Ok(o) if o.integrity.is_clean() => None,
        Ok(o) => {
            let n = o.integrity.issues.len();
            Some(format!(
                "its database has {n} integrity problem{}",
                if n == 1 { "" } else { "s" }
            ))
        }
        Err(Error::WrongPassphrase) => Some(
            "the passphrase does not open it (was it made before the passphrase changed?)".into(),
        ),
        Err(e) => Some(e.to_string()),
    };
    Verification {
        path: path.to_path_buf(),
        at: clock.now(),
        error,
    }
}

fn damaged(why: &str) -> Error {
    Error::Invalid(format!("not a usable Kansha backup: {why}"))
}

/// How gzipped data starts.
const GZIP_MAGIC: [u8; 2] = [0x1f, 0x8b];

fn gzip(data: &[u8]) -> Result<Vec<u8>> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(data)?;
    Ok(enc.finish()?)
}

fn gunzip(data: &[u8]) -> Result<Vec<u8>> {
    files::up_to(flate2::read::GzDecoder::new(data), MAX_BACKUP)
        .map_err(|_| damaged("its database does not decompress"))?
        .ok_or_else(|| damaged("its database is too large"))
}

fn build_zip(
    manifest: &Manifest,
    payload: &[u8],
    locked_key: Option<&LockedPrivateKey>,
) -> Result<Vec<u8>> {
    use zip::write::SimpleFileOptions;
    let fail = |e: zip::result::ZipError| Error::Io(format!("cannot build the backup: {e}"));
    let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let deflated = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600);
    // Encrypted and gzipped data does not compress.
    let stored = deflated.compression_method(zip::CompressionMethod::Stored);
    w.start_file(MANIFEST, deflated).map_err(fail)?;
    w.write_all(serde_json::to_string_pretty(manifest)?.as_bytes())?;
    let mut database = PLAIN_DATABASE;
    if let Some(locked) = locked_key {
        w.start_file(PRIVATE_KEY, stored).map_err(fail)?;
        w.write_all(locked.armored().as_bytes())?;
        database = DATABASE;
    }
    w.start_file(database, stored).map_err(fail)?;
    w.write_all(payload)?;
    Ok(w.finish().map_err(fail)?.into_inner())
}

fn zip_archive(bytes: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>> {
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|_| damaged("it is not a zip file"))
}

/// One entry of at most `limit` bytes, read in full (which checks its
/// CRC).
fn entry(zip: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let f = zip
        .by_name(name)
        .map_err(|_| damaged(&format!("{name} is missing")))?;
    files::up_to(f, limit)
        .map_err(|_| damaged(&format!("{name} is damaged (checksum)")))?
        .ok_or_else(|| damaged(&format!("{name} is too large")))
}

/// The most a backup's packed database can hold: it is stored as it
/// is, so no more than the file; twice that, for one packed again by a
/// zip program.
fn packed(bytes: &[u8]) -> u64 {
    2 * bytes.len() as u64
}

fn inspect(bytes: &[u8]) -> Result<Manifest> {
    let mut zip = zip_archive(bytes)?;
    let mut names = zip
        .file_names()
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| damaged("its contents are not a Kansha backup's"))?;
    names.sort_unstable();
    // Both lists are in order.
    let encrypted = if names == [DATABASE, MANIFEST, PRIVATE_KEY] {
        true
    } else if names == [PLAIN_DATABASE, MANIFEST] {
        false
    } else {
        return Err(damaged("its contents are not a Kansha backup's"));
    };
    let manifest: Manifest = serde_json::from_slice(&entry(&mut zip, MANIFEST, MAX_SMALL)?)
        .map_err(|_| damaged("its manifest is unreadable"))?;
    if manifest.format != FORMAT {
        return Err(damaged(&format!("unknown format {}", manifest.format)));
    }
    if manifest.encrypted != encrypted {
        return Err(damaged("its manifest does not match its contents"));
    }
    if !encrypted {
        let data = entry(&mut zip, PLAIN_DATABASE, packed(bytes))?;
        if !data.starts_with(&GZIP_MAGIC) {
            return Err(damaged(&format!("{PLAIN_DATABASE} is not compressed data")));
        }
        return Ok(manifest);
    }
    for (name, limit) in [(PRIVATE_KEY, MAX_SMALL), (DATABASE, packed(bytes))] {
        let data = entry(&mut zip, name, limit)?;
        age::Decryptor::new(age::armor::ArmoredReader::new(&data[..]))
            .map_err(|_| damaged(&format!("{name} is not encrypted data")))?;
    }
    Ok(manifest)
}

/// `folder/name`, or `name` with `-2`, `-3`, … before `.zip` when taken.
fn free_path(folder: &Path, name: &str) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let stem = name.strip_suffix(".zip").unwrap_or(name);
    (2..)
        .map(|n| folder.join(format!("{stem}-{n}.zip")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

/// Write a new file: to `<path>.partial`, then renamed, so a half-written
/// backup never carries a backup's name. Never replaces a file. With
/// `private`, only the user can read it (SECU-095).
fn write_new(path: &Path, bytes: &[u8], private: bool) -> Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let result = (|| -> std::io::Result<()> {
        let mut f = create_new(&partial, private)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if path.exists() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "file exists",
            ));
        }
        std::fs::rename(&partial, path)?;
        sync_folder(path)
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&partial);
        return Err(Error::Io(format!("cannot write {}: {e}", path.display())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: &str = "2026-09-29T18:30:12Z";

    #[test]
    fn file_names_round_trip() {
        let t: Timestamp = AT.parse().unwrap();
        let name = file_name("0.118.0", "kansha", t, BackupKind::Close);
        assert_eq!(name, "Kansha-0.118.0-kansha-1790706612-close.zip");
        assert_eq!(
            parse_file_name("kansha", &name),
            Some((t, BackupKind::Close))
        );
        assert_eq!(
            parse_parts("kansha", "Kansha-0.118.0-kansha-1790706612-manual-2.zip"),
            Some((t, BackupKind::Manual, 2))
        );
        for bad in [
            "Kansha-0.118.0-kansha-1790706612-close.zip.partial",
            "Kansha-0.118.0-kansha-1790706612-nope.zip",
            "Kansha-0.118.0-kansha-1790706612-close-x.zip",
            "Kansha-0.118.0-kansha-179070661-close.zip",
            "Kansha-0.118.0-kansha-17907066120-close.zip",
            "Kansha-0.118.0-kansha-179070661a-close.zip",
            "Kansha-0.118.0-kansha-20260929-183012Z-close.zip",
            "Kansha-0.118.0-other-1790706612-close.zip",
            "Kansha-kansha-1790706612-close.zip",
            "Kansha-0.118.0-kansha-.zip",
            "Kansha-.zip",
        ] {
            assert_eq!(parse_file_name("kansha", bad), None, "{bad}");
        }
    }

    #[test]
    fn a_version_cannot_break_the_file_name() {
        let t: Timestamp = AT.parse().unwrap();
        let name = file_name("0.118.0-beta/../x", "kansha", t, BackupKind::Close);
        assert_eq!(name, "Kansha-0.118.0.beta....x-kansha-1790706612-close.zip");
        assert!(parse_file_name("kansha", &name).is_some());
    }

    #[test]
    fn file_names_from_before_0_118_0_still_read() {
        let t: Timestamp = AT.parse().unwrap();
        assert_eq!(
            parse_file_name("barton2026", "barton2026-20260929-183012Z-timeout.zip"),
            Some((t, BackupKind::Timeout))
        );
        assert_eq!(
            parse_parts("kansha", "kansha-20260929-183012Z-manual-2.zip"),
            Some((t, BackupKind::Manual, 2))
        );
        for bad in [
            "kansha-20260929-183012Z-close.zip.partial",
            "kansha-20260929-183012Z-nope.zip",
            "kansha-20260929-183012Z-close-x.zip",
            "kansha-20261329-183012Z-close.zip",
            "kansha-20260929-253012Z-close.zip",
            "kansha-2026092a-183012Z-close.zip",
            "kansha-20260929_183012Z-close.zip",
            "kansha-20260929-183012-close.zip",
            "other-20260929-183012Z-close.zip",
            "kansha.zip",
            "kansha-.zip",
            "kansha-backup-.zip",
        ] {
            assert_eq!(parse_file_name("kansha", bad), None, "{bad}");
        }
    }

    #[test]
    fn a_backup_belongs_to_one_book_only() {
        let t: Timestamp = AT.parse().unwrap();
        // Names that are the start, or all, of another's name or of the
        // other parts of a backup's.
        let books = [
            "barton",
            "barton-2026",
            "barton-1790706612",
            "barton-20260929",
            "kansha",
            "kansha-backup",
            "Kansha",
            "Kansha-0",
            "0",
            "118",
            "close",
        ];
        for made in books {
            for name in [
                file_name("0.118.0", made, t, BackupKind::Close),
                format!("{made}-20260929-183012Z-close.zip"),
            ] {
                let readers: Vec<&str> = books
                    .into_iter()
                    .filter(|b| parse_file_name(b, &name).is_some())
                    .collect();
                assert_eq!(readers, [made], "{name}");
            }
        }
        // Names from before 0.7.0 were the kansha book's.
        let old = "kansha-backup-2026-09-29T18-30-12Z-close.zip";
        assert_eq!(parse_file_name("barton", old), None);
        assert_eq!(parse_file_name("kansha", old), Some((t, BackupKind::Close)));
    }

    #[test]
    fn file_names_from_before_0_7_0_still_read() {
        let t: Timestamp = "2026-09-29T18:30:12Z".parse().unwrap();
        assert_eq!(
            parse_file_name("kansha", "kansha-backup-2026-09-29T18-30-12Z-close.zip"),
            Some((t, BackupKind::Close))
        );
        assert_eq!(
            parse_file_name("kansha", "kansha-backup-2026-09-29T18-30-12Z-manual-2.zip"),
            Some((t, BackupKind::Manual))
        );
        for bad in [
            "kansha-backup-2026-09-29T18-30-12Z-close.zip.partial",
            "kansha-backup-2026-09-29T18-30-12Z-nope.zip",
            "kansha-backup-2026-09-29T18-30-12Z-close-x.zip",
            "kansha-backup-2026-13-29T18-30-12Z-close.zip",
        ] {
            assert_eq!(parse_file_name("kansha", bad), None, "{bad}");
        }
    }

    #[test]
    fn free_path_never_reuses_a_name() {
        let dir = tempfile::tempdir().unwrap();
        let name = "Kansha-0.118.0-kansha-1790706612-close.zip";
        assert_eq!(free_path(dir.path(), name), dir.path().join(name));
        std::fs::write(dir.path().join(name), b"x").unwrap();
        let second = free_path(dir.path(), name);
        assert_eq!(
            second,
            dir.path()
                .join("Kansha-0.118.0-kansha-1790706612-close-2.zip")
        );
    }

    #[test]
    fn write_new_refuses_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.zip");
        std::fs::write(&p, b"keep").unwrap();
        assert!(write_new(&p, b"new", true).is_err());
        assert_eq!(std::fs::read(&p).unwrap(), b"keep");
        assert!(!dir.path().join("a.zip.partial").exists());
    }
}
