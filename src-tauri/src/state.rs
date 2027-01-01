//! Application state: the open book (if unlocked), its files, and the
//! real clock. Handlers get them through Tauri's managed state and never
//! touch SQL themselves.
//!
//! Kansha starts locked: no database is open until the backup passphrase
//! is typed (SECU-020) or first-run setup finishes (SECU-080). Every book
//! command fails with `locked` until then.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, MutexGuard};

use crate::inbox_watch::InboxWatch;
use kansha_core::backup::{self, BackupKind, BackupTimer};
use kansha_core::book::{BookFiles, OpenBook};
use kansha_core::import::Staged;
use kansha_core::import::bank::BankFile;
use kansha_core::import::vanguard::VanguardFiles;
use kansha_core::integrity::{self, IntegrityStatus};
use kansha_core::ledger::TxnId;
use kansha_core::local_config::LocalConfig;
use kansha_core::reports::Session;
use kansha_core::undo::{self, Undo};
use kansha_core::{Clock, Db, Origin, SystemClock, Tx};
use serde::Serialize;
use specta::Type;

/// Why a command failed, in a shape the UI can act on. `kind` picks the
/// reaction (e.g. `confirmation_required` opens a confirm dialog);
/// `message` is display text.
#[derive(Debug, Clone, Serialize, Type)]
pub struct IpcError {
    pub kind: ErrorKind,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Serialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ErrorKind {
    /// The request broke a domain rule; show the message.
    Invalid,
    NotFound,
    /// The row is used elsewhere; hide or close it instead.
    InUse,
    /// Repeat the call with `confirmed = true` after the user agrees.
    ConfirmationRequired,
    /// Malformed input (a bad amount or date).
    BadInput,
    /// The backup passphrase is wrong; ask again (SECU-020).
    WrongPassphrase,
    /// A backup has nowhere to go: no backup folder and no Downloads
    /// folder (BAK-030). The start screen asks for one.
    NoBackupFolder,
    /// No book is open yet (the passphrase screen or setup is showing).
    Locked,
    /// Anything else: a database, file, or internal failure.
    Internal,
}

impl From<kansha_core::Error> for IpcError {
    fn from(e: kansha_core::Error) -> Self {
        use kansha_core::Error as E;
        let kind = match &e {
            E::Invalid(_) | E::Constraint(_) | E::SchemaTooNew { .. } => ErrorKind::Invalid,
            E::NotFound { .. } => ErrorKind::NotFound,
            E::InUse { .. } => ErrorKind::InUse,
            E::ConfirmationRequired(_) => ErrorKind::ConfirmationRequired,
            E::Parse { .. } => ErrorKind::BadInput,
            E::WrongPassphrase => ErrorKind::WrongPassphrase,
            E::NoBackupFolder => ErrorKind::NoBackupFolder,
            _ => ErrorKind::Internal,
        };
        if let E::Constraint(why) = &e {
            // The message says none of this; whoever looks into it needs it.
            eprintln!("the database refused a change: {why}");
        }
        IpcError {
            kind,
            message: e.to_string(),
        }
    }
}

impl IpcError {
    pub fn invalid(message: impl Into<String>) -> IpcError {
        IpcError {
            kind: ErrorKind::Invalid,
            message: message.into(),
        }
    }

    pub fn internal(message: impl Into<String>) -> IpcError {
        IpcError {
            kind: ErrorKind::Internal,
            message: message.into(),
        }
    }
}

pub type CmdResult<T> = Result<T, IpcError>;

/// Run a command's work. A panic in it (a fault in Kansha) becomes an
/// error the window can show; otherwise it would wait for an answer
/// without end (NFR-060).
pub fn guarded<T>(f: impl FnOnce() -> CmdResult<T>) -> CmdResult<T> {
    // What `f` leaves half done is given back as it unwinds: a write rolls
    // back, and a lock held outside `f` is not poisoned.
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(failed()))
}

/// The answer to a command that panicked.
pub fn failed() -> IpcError {
    IpcError::internal(
        "Kansha failed at this step: a fault in the program. If it happens again, close Kansha \
         and start it again.",
    )
}

/// A lock was held when something panicked.
fn poisoned<T>(_: T) -> IpcError {
    IpcError::internal(
        "Kansha failed at an earlier step and cannot go on. Close Kansha and start it again; an \
         open book is backed up as it closes.",
    )
}

/// Which book a read came from ([`AppState::read_to_write`]).
#[derive(Debug, Clone, Copy)]
pub struct BookMark(u64);

pub struct AppState {
    book: Mutex<Option<OpenBook>>,
    /// A backup opened for restore, waiting for Restore or Cancel
    /// (BAK-075).
    pending_restore: Mutex<Option<backup::Opened>>,
    /// When a timed backup is due (SET-050).
    timer: Mutex<BackupTimer>,
    /// Held for a whole backup made by [`AppState::backup`]: one at a
    /// time, and closing waits for one under way.
    backing_up: Mutex<()>,
    /// Counts the times another book was opened, or none, or the book's
    /// data replaced, so a backup finished without the book's lock is
    /// recorded only in the book it was taken from.
    generation: AtomicU64,
    /// The last register change, while it can be undone (UI-060).
    undo: Mutex<Option<Undo>>,
    /// The last integrity check of the open book, for the Needs attention
    /// card (CARD-030): run when the card first needs it, then taken from
    /// each backup's snapshot check and from File > Integrity Check.
    integrity: Mutex<Option<IntegrityStatus>>,
    /// When the open book was opened, and whether the check of its last
    /// backup is still running (CARD-030, BAK-080).
    session: Mutex<Option<Session>>,
    /// A Quicken file read and waiting to be imported (MIG-040).
    pending_import: Mutex<Option<Staged>>,
    /// Vanguard files read and waiting to be imported (MIG-205).
    pending_vanguard: Mutex<Option<VanguardFiles>>,
    /// A bank or card download read and waiting to be imported (MIG-207).
    pending_bank: Mutex<Option<BankFile>>,
    /// The watch on the open book's inbox (CLI-040).
    inbox_watch: Mutex<Option<InboxWatch>>,
    /// The book's files: the open book's, or the one the passphrase
    /// screen or setup is for. Changes when another book is opened.
    files: Mutex<BookFiles>,
    /// The per-computer config file (SET-070).
    pub config_path: PathBuf,
    /// The system Downloads folder, the default backup folder (BAK-030).
    pub downloads: Option<PathBuf>,
    pub app_version: String,
    /// The main window's size, saved per screen (SET-070).
    pub window: crate::window::WindowTracker,
    /// Wakes the holdings file writer after a saved change or when
    /// a book opens (INV-085); `None` until it is started.
    sheet_wake: Mutex<Option<Sender<()>>>,
    clock: SystemClock,
}

impl AppState {
    pub fn new(
        files: BookFiles,
        config_path: PathBuf,
        downloads: Option<PathBuf>,
        app_version: String,
    ) -> AppState {
        AppState {
            book: Mutex::new(None),
            pending_restore: Mutex::new(None),
            timer: Mutex::new(BackupTimer::default()),
            backing_up: Mutex::new(()),
            generation: AtomicU64::new(0),
            undo: Mutex::new(None),
            integrity: Mutex::new(None),
            session: Mutex::new(None),
            pending_import: Mutex::new(None),
            pending_vanguard: Mutex::new(None),
            pending_bank: Mutex::new(None),
            inbox_watch: Mutex::new(None),
            files: Mutex::new(files),
            config_path,
            downloads,
            app_version,
            window: Default::default(),
            sheet_wake: Mutex::new(None),
            clock: SystemClock,
        }
    }

    /// The current book's files.
    pub fn files(&self) -> BookFiles {
        match self.files.lock() {
            Ok(f) => f.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    /// Point at another book's files. Close the open book first.
    pub fn set_files(&self, files: BookFiles) {
        match self.files.lock() {
            Ok(mut f) => *f = files,
            Err(poisoned) => *poisoned.into_inner() = files,
        }
    }

    pub fn clock(&self) -> &SystemClock {
        &self.clock
    }

    pub fn today(&self) -> kansha_core::Date {
        self.clock.today()
    }

    /// The open book, or `None` while locked.
    pub fn book(&self) -> CmdResult<MutexGuard<'_, Option<OpenBook>>> {
        self.book.lock().map_err(poisoned)
    }

    pub fn pending_restore(&self) -> CmdResult<MutexGuard<'_, Option<backup::Opened>>> {
        self.pending_restore.lock().map_err(poisoned)
    }

    pub fn pending_import(&self) -> CmdResult<MutexGuard<'_, Option<Staged>>> {
        self.pending_import.lock().map_err(poisoned)
    }

    pub fn pending_vanguard(&self) -> CmdResult<MutexGuard<'_, Option<VanguardFiles>>> {
        self.pending_vanguard.lock().map_err(poisoned)
    }

    pub fn pending_bank(&self) -> CmdResult<MutexGuard<'_, Option<BankFile>>> {
        self.pending_bank.lock().map_err(poisoned)
    }

    /// An import or rollback changed the book: a timed backup will be
    /// due, the last register change can no longer be undone, and the
    /// kept integrity result is stale.
    pub fn note_import(&self) {
        self.note_change();
        self.forget_undo_and_integrity();
    }

    /// Entries were received for review: written to the book, so a timed
    /// backup will be due, and the last change can no longer be undone
    /// (its audit mark has moved).
    pub fn note_received(&self) {
        self.note_change();
    }

    /// Run `f` with the open book; `locked` when there is none.
    pub fn with_book<T>(
        &self,
        f: impl FnOnce(&mut OpenBook) -> kansha_core::Result<T>,
    ) -> CmdResult<T> {
        let mut guard = self.book()?;
        let book = guard.as_mut().ok_or_else(locked)?;
        guarded(|| Ok(f(book)?))
    }

    /// Run a read against the database.
    pub fn read<T>(
        &self,
        f: impl FnOnce(&Db, kansha_core::Date) -> kansha_core::Result<T>,
    ) -> CmdResult<T> {
        let today = self.clock.today();
        self.with_book(|b| f(&b.db, today))
    }

    /// Run a change in one audited transaction with origin UI (INT-020).
    pub fn write<T>(&self, f: impl FnOnce(&Tx<'_>) -> kansha_core::Result<T>) -> CmdResult<T> {
        self.write_as(Origin::Ui, f)
    }

    pub fn write_as<T>(
        &self,
        origin: Origin,
        f: impl FnOnce(&Tx<'_>) -> kansha_core::Result<T>,
    ) -> CmdResult<T> {
        let clock = SystemClock;
        let done = self.with_book(|b| b.db.write(&clock, origin, f))?;
        self.note_change();
        Ok(done)
    }

    /// A read whose result is written back later, without the book's lock
    /// in between: also which book it came from, for
    /// [`AppState::write_to_same_book`].
    pub fn read_to_write<T>(
        &self,
        f: impl FnOnce(&Db, kansha_core::Date) -> kansha_core::Result<T>,
    ) -> CmdResult<(T, BookMark)> {
        let today = self.clock.today();
        self.with_book(|b| Ok((f(&b.db, today)?, BookMark(self.generation()))))
    }

    /// Write what [`AppState::read_to_write`] led to, only in the book it
    /// was read from: ids mean something else in another one.
    pub fn write_to_same_book<T>(
        &self,
        mark: BookMark,
        f: impl FnOnce(&Tx<'_>) -> kansha_core::Result<T>,
    ) -> CmdResult<T> {
        self.write(|tx| {
            // Closing a book moves the count on before another can open.
            if self.generation() != mark.0 {
                return Err(kansha_core::Error::Invalid(
                    "another book was opened meanwhile; nothing was stored".into(),
                ));
            }
            f(tx)
        })
    }

    /// A register change that can be undone (UI-060): `txn` is the
    /// transaction it changes (`None` when it creates one); `id_of` names
    /// the changed transaction from `f`'s result. It becomes the undo,
    /// replacing any earlier one.
    pub fn write_undoable<T>(
        &self,
        txn: Option<TxnId>,
        label: &str,
        f: impl FnOnce(&Tx<'_>) -> kansha_core::Result<T>,
        id_of: impl FnOnce(&T) -> TxnId,
    ) -> CmdResult<T> {
        let (out, u) = self.write(|tx| {
            let before = undo::before(tx.conn(), txn)?;
            let out = f(tx)?;
            let u = undo::after(tx.conn(), id_of(&out), before, label)?;
            Ok((out, u))
        })?;
        if let Ok(mut slot) = self.undo.lock() {
            *slot = u;
        }
        Ok(out)
    }

    /// A change to several existing transactions at once, undone as one
    /// (Find/Replace, REG-170). `f` also returns the tags, payees, and
    /// categories it created, which undo deletes. Replaces any earlier
    /// undo; when it changed none, there is nothing to undo.
    pub fn write_undoable_many<T>(
        &self,
        txns: &[TxnId],
        label: &str,
        f: impl FnOnce(&Tx<'_>) -> kansha_core::Result<(T, Vec<undo::Created>)>,
    ) -> CmdResult<T> {
        let (out, u) = self.write(|tx| {
            let befores = undo::before_many(tx.conn(), txns)?;
            let (out, created) = f(tx)?;
            let u = undo::after_many(tx.conn(), befores, label)?.map(|u| u.with_created(created));
            Ok((out, u))
        })?;
        if let Ok(mut slot) = self.undo.lock() {
            *slot = u;
        }
        Ok(out)
    }

    /// A change that builds its own undo (approving reviewed entries,
    /// CLI-040). Replaces any earlier undo.
    pub fn write_with_undo<T>(
        &self,
        f: impl FnOnce(&Tx<'_>) -> kansha_core::Result<(T, Option<Undo>)>,
    ) -> CmdResult<T> {
        let (out, u) = self.write(f)?;
        if let Ok(mut slot) = self.undo.lock() {
            *slot = u;
        }
        Ok(out)
    }

    /// The last change's label while it can still be undone.
    pub fn undo_label(&self) -> CmdResult<Option<String>> {
        let Some(u) = self.undo.lock().ok().and_then(|g| g.clone()) else {
            return Ok(None);
        };
        let ok = self.with_book(|b| undo::available(b.db.conn(), &u))?;
        Ok(ok.then(|| u.label().to_string()))
    }

    /// Undo the last change; returns the transaction it put back. Nothing
    /// to undo is an error the UI shows.
    pub fn undo(&self, confirmed: bool) -> CmdResult<TxnId> {
        let u = self
            .undo
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| IpcError::invalid("There is nothing to undo."))?;
        self.write(|tx| undo::apply(tx, &u, confirmed))?;
        if let Ok(mut slot) = self.undo.lock() {
            *slot = None;
        }
        Ok(u.txn())
    }

    /// Another book opened, or none, or the book's data replaced: its
    /// undo does not apply, and its integrity result is not kept.
    pub fn forget_session(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.forget_undo_and_integrity();
    }

    fn forget_undo_and_integrity(&self) {
        if let Ok(mut slot) = self.undo.lock() {
            *slot = None;
        }
        self.keep_integrity(None);
    }

    /// The book was just opened; `verifying` when its last backup is
    /// about to be checked (BAK-080).
    pub fn start_session(&self, verifying: bool) {
        self.set_session(Some(Session {
            started: self.clock.now(),
            verifying,
        }));
        self.wake_sheet_writer();
    }

    /// Start waking the holdings file writer (INV-085).
    pub fn set_sheet_wake(&self, wake: Sender<()>) {
        if let Ok(mut slot) = self.sheet_wake.lock() {
            *slot = Some(wake);
        }
    }

    /// Ask the holdings file writer to look again (INV-085); it writes
    /// only with the setting on, and only when the file changed.
    fn wake_sheet_writer(&self) {
        if let Ok(slot) = self.sheet_wake.lock()
            && let Some(wake) = slot.as_ref()
        {
            let _ = wake.send(());
        }
    }

    /// Write the holdings file (INV-085) to the folder the book's
    /// settings name, else Downloads, if it changed; with `auto`, only
    /// when the setting to write after changes is on. Returns the file's
    /// path; `None` when nothing was asked of it: no book open, or `auto`
    /// with the setting off.
    pub fn write_holdings_file(&self, auto: bool) -> CmdResult<Option<PathBuf>> {
        let today = self.clock.today();
        let guard = self.book()?;
        let Some(b) = guard.as_ref() else {
            return Ok(None);
        };
        let s = kansha_core::settings::load(b.db.conn())?;
        if auto && !s.holdings_export_auto {
            return Ok(None);
        }
        let folder = match s.holdings_export_folder {
            Some(f) => PathBuf::from(f),
            None => self.downloads.clone().ok_or_else(|| {
                IpcError::invalid("no Downloads folder: choose a folder in Settings > Investments")
            })?,
        };
        let text = guarded(|| Ok(kansha_core::invest::holdings_csv(b.db.conn(), today)?))?;
        // Written without the book's lock: the folder may be a slow one on
        // the network.
        drop(guard);
        kansha_core::invest::write_holdings_text(&text, &folder)?;
        Ok(Some(folder.join(kansha_core::invest::HOLDINGS_FILE)))
    }

    fn set_session(&self, session: Option<Session>) {
        if let Ok(mut slot) = self.session.lock() {
            *slot = session;
        }
    }

    /// The check of the last backup at startup has finished.
    pub fn end_verifying(&self) {
        if let Ok(mut slot) = self.session.lock()
            && let Some(s) = slot.as_mut()
        {
            s.verifying = false;
        }
    }

    /// The open book's session; one starting now if none was recorded.
    pub fn session(&self) -> Session {
        self.session
            .lock()
            .ok()
            .and_then(|g| *g)
            .unwrap_or(Session {
                started: self.clock.now(),
                verifying: false,
            })
    }

    /// Keep the result of an integrity check of the open book.
    pub fn keep_integrity(&self, status: Option<IntegrityStatus>) {
        if let Ok(mut slot) = self.integrity.lock() {
            *slot = status;
        }
    }

    /// The last integrity check of the open book; run now when there is
    /// none kept (CARD-030).
    pub fn integrity(&self) -> CmdResult<IntegrityStatus> {
        if let Some(s) = self.integrity.lock().ok().and_then(|g| *g) {
            return Ok(s);
        }
        let issues = self.read(|db, _| integrity::check(db.conn()))?.issues.len();
        let status = IntegrityStatus {
            checked_at: self.clock.now(),
            issues,
        };
        self.keep_integrity(Some(status));
        Ok(status)
    }

    /// A change was saved: a timed backup will be due (SET-050).
    fn note_change(&self) {
        if let Ok(mut t) = self.timer.lock() {
            t.changed(self.clock.now());
        }
        self.wake_sheet_writer();
    }

    /// Whether a timed backup is due now: the book's delay has passed
    /// since the first change after the last backup (SET-050).
    pub fn timed_backup_due(&self) -> CmdResult<bool> {
        let minutes = self
            .with_book(|b| Ok(kansha_core::settings::load(b.db.conn())?.backup_timeout_minutes))?;
        let now = self.clock.now();
        Ok(self.timer.lock().is_ok_and(|t| t.due(now, minutes)))
    }

    /// Enter everything auto-entry schedules owe up to today (REC-070).
    pub fn auto_enter(&self) -> CmdResult<kansha_core::schedule::AutoEnterReport> {
        let clock = SystemClock;
        let report =
            self.with_book(|b| kansha_core::schedule::auto_enter_due(&mut b.db, &clock))?;
        if !report.entered.is_empty() {
            self.note_change();
        }
        Ok(report)
    }

    /// Back up the open book now (BAK-020, BAK-030). The book's lock is
    /// held only to take the image and to record the backup; writing it
    /// (the integrity check, compression, encryption, the file) runs
    /// without, so other commands wait only for the snapshot.
    pub fn backup(&self, kind: BackupKind) -> CmdResult<backup::Done> {
        let _one = self
            .backing_up
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let clock = SystemClock;
        let downloads = self.downloads.clone();
        let (taken, name, generation) = self.with_book(|b| {
            let taken = backup::Taken::take(&mut b.db, b.key_file.as_ref(), downloads.as_deref())?;
            if let Ok(mut t) = self.timer.lock() {
                t.taken();
            }
            Ok((taken, self.files().name(), self.generation()))
        })?;
        let done = match guarded(|| Ok(taken.finish(&name, kind, &self.app_version, &clock)?)) {
            Ok(done) => done,
            Err(e) => {
                if let Ok(mut t) = self.timer.lock() {
                    t.failed();
                }
                return Err(e);
            }
        };
        // Recorded only in the book it was taken from, if still open.
        let mut guard = self.book()?;
        let same = self.generation() == generation;
        match guard.as_mut() {
            Some(b) if same => backup::record(&mut b.db, &done, &clock)?,
            _ => {
                if let Ok(mut t) = self.timer.lock() {
                    t.failed();
                }
                return Ok(done);
            }
        }
        drop(guard);
        // What was saved before the image needs no backup now.
        if let Ok(mut t) = self.timer.lock() {
            t.backed_up();
        }
        // The snapshot was just checked (BAK-080): the book's result now.
        self.keep_integrity(Some(IntegrityStatus {
            checked_at: done.written.manifest.created_at,
            issues: done.written.integrity_issues,
        }));
        Ok(done)
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Watch `folder`, the open book's inbox, unless it is watched
    /// already; `changed` runs when files arrive (CLI-040).
    pub fn watch_inbox(&self, folder: PathBuf, changed: impl Fn() + Send + 'static) {
        let Ok(mut guard) = self.inbox_watch.lock() else {
            return;
        };
        if guard.as_ref().is_none_or(|w| w.folder() != folder) {
            *guard = InboxWatch::start(folder, changed);
        }
    }

    /// Back up and close the book, if one is open (on exit, BAK-020).
    /// First the names copy beside it is brought up to date, for the
    /// command line's name check (CLI-080). Failures are reported on
    /// stderr: there is no window left to show them in.
    pub fn close_book(&self) {
        // A backup under way finishes first.
        let _one = self
            .backing_up
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let files = self.files();
        let name = files.name();
        // After a panic while a command held the book, too: what it was
        // writing has been rolled back, so the book is good to back up.
        let mut guard = self
            .book
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(b) = guard.as_ref()
            && let Err(e) = guarded(|| {
                Ok(kansha_core::entries::sidecar::write_names_copy(
                    b.db.conn(),
                    &files,
                )?)
            })
        {
            eprintln!("could not write the names copy: {}", e.message);
        }
        if let Some(b) = guard.as_mut()
            && let Err(e) = guarded(|| {
                Ok(backup::back_up(
                    &mut b.db,
                    b.key_file.as_ref(),
                    &name,
                    self.downloads.as_deref(),
                    BackupKind::Close,
                    &self.app_version,
                    &self.clock,
                )?)
            })
        {
            eprintln!("backup on close failed: {}", e.message);
        }
        *guard = None;
        drop(guard);
        // Nothing of the failure is left: another book can be opened.
        self.book.clear_poison();
        if let Ok(mut w) = self.inbox_watch.lock() {
            *w = None;
        }
        self.forget_session();
        self.set_session(None);
    }

    pub fn load_config(&self) -> LocalConfig {
        LocalConfig::load(&self.config_path)
    }

    pub fn save_config(&self, cfg: &LocalConfig) -> CmdResult<()> {
        Ok(cfg.save(&self.config_path)?)
    }
}

pub fn locked() -> IpcError {
    IpcError {
        kind: ErrorKind::Locked,
        message: "No book is open.".into(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use kansha_core::book;
    use kansha_core::security::Passphrase;

    use super::*;

    fn app(folder: &Path) -> AppState {
        AppState::new(
            BookFiles::in_folder(folder),
            folder.join("config.toml"),
            Some(folder.to_path_buf()),
            "test".into(),
        )
    }

    /// Make a new book in `folder` and open it, as setup does.
    fn open_new(state: &AppState, folder: &Path) {
        std::fs::create_dir_all(folder).unwrap();
        let files = BookFiles::in_folder(folder);
        let open = book::create(
            &files,
            Some(&Passphrase::for_tests("a test passphrase")),
            &SystemClock,
        )
        .unwrap();
        state.set_files(files);
        *state.book().unwrap() = Some(open);
    }

    fn closing_backups(folder: &Path) -> usize {
        std::fs::read_dir(folder)
            .unwrap()
            .filter(|e| {
                let name = e.as_ref().unwrap().file_name();
                name.to_string_lossy().ends_with("-close.zip")
            })
            .count()
    }

    /// FA-47: a panic in a command is an error, and the book stays usable.
    #[test]
    fn a_panic_in_a_command_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let state = app(dir.path());
        open_new(&state, &dir.path().join("one"));
        let e = state
            .read(|_, _| -> kansha_core::Result<()> { panic!("a test") })
            .unwrap_err();
        assert!(e.message.contains("failed at this step"), "{}", e.message);
        state.read(|_, _| Ok(())).unwrap();
    }

    /// FA-47: with the book's lock poisoned, closing still backs it up,
    /// and another book can then be opened.
    #[test]
    fn a_poisoned_book_is_backed_up_as_it_closes() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = dir.path().join("downloads");
        std::fs::create_dir_all(&downloads).unwrap();
        let mut state = app(dir.path());
        state.downloads = Some(downloads.clone());
        open_new(&state, &dir.path().join("one"));
        let _ = catch_unwind(AssertUnwindSafe(|| {
            let _held = state.book().unwrap();
            panic!("a test");
        }));
        let e = state.read(|_, _| Ok(())).unwrap_err();
        assert!(e.message.contains("Close Kansha"), "{}", e.message);
        state.close_book();
        assert_eq!(closing_backups(&downloads), 1);
        open_new(&state, &dir.path().join("two"));
        state.read(|_, _| Ok(())).unwrap();
    }

    /// FA-44: prices are fetched without the book's lock; the ids they
    /// carry belong to the book that was open then.
    #[test]
    fn what_was_read_from_one_book_is_not_written_to_another() {
        let dir = tempfile::tempdir().unwrap();
        let state = app(dir.path());
        open_new(&state, &dir.path().join("one"));
        let ((), mark) = state.read_to_write(|_, _| Ok(())).unwrap();
        state.write_to_same_book(mark, |_| Ok(())).unwrap();

        state.close_book();
        open_new(&state, &dir.path().join("two"));
        let mut ran = false;
        let e = state
            .write_to_same_book(mark, |_| {
                ran = true;
                Ok(())
            })
            .unwrap_err();
        assert!(!ran);
        assert!(
            e.message.contains("another book was opened"),
            "{}",
            e.message
        );
    }
}
