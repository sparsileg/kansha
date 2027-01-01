//! Opening the book, first-run setup, backups, restore, and settings
//! (SECU, BAK, SET). The routines live in `kansha-core` (`book`,
//! `backup`, `settings`); these handlers pass paths and passphrases.

use std::path::{Path, PathBuf};

use kansha_core::backup::{self, BackupKind, Comparison, Manifest};
use kansha_core::book::{self, BookFiles, BookState, Contents};
use kansha_core::integrity::IntegrityReport;
use kansha_core::newbook::NewBookContents;
use kansha_core::security::Passphrase;
use kansha_core::settings::{self, BackupStatus, Settings};
use kansha_core::{Clock, Origin, Timestamp};
use serde::Serialize;
use specta::Type;
use tauri::State;

use crate::state::{AppState, CmdResult, IpcError, guarded, locked};

/// What the start screen shows (SECU-020, SECU-080, SECU-090).
#[derive(Debug, Clone, Serialize, Type)]
pub struct BookStatus {
    pub state: BookState,
    /// The book, open or closed, is one the user chose to have without a
    /// passphrase (SECU-015).
    pub no_passphrase: bool,
    /// A book is unlocked and open.
    pub open: bool,
    /// The book's name: its database file name without `.db`.
    pub name: String,
    pub db_path: String,
    /// The folder the book's files are in.
    pub folder: String,
    /// The default backup folder (BAK-030).
    pub downloads: Option<String>,
}

#[tauri::command]
pub fn book_status(state: State<'_, AppState>) -> CmdResult<BookStatus> {
    status(&state)
}

fn status(state: &AppState) -> CmdResult<BookStatus> {
    let files = state.files();
    let (open, no_passphrase) = match state.book()?.as_ref() {
        Some(b) => (true, b.key_file.is_none()),
        None => (false, book::no_passphrase_chosen(&files)?),
    };
    Ok(BookStatus {
        no_passphrase,
        state: book::state(&files)?,
        open,
        name: files.name(),
        db_path: files.db.display().to_string(),
        folder: files.folder().display().to_string(),
        downloads: state.downloads.as_ref().map(|d| d.display().to_string()),
    })
}

/// The book is open in this version of Kansha: its next backup before an
/// upgrade then says which it was upgraded from (BAK-035). A failure is
/// no reason to keep the book closed.
fn note_version(state: &AppState, open: &mut book::OpenBook) {
    if let Err(e) = settings::record_opened_by(&mut open.db, &state.app_version, state.clock()) {
        eprintln!("could not record the version in the book: {e}");
    }
}

fn remember_book(state: &AppState) {
    let mut cfg = state.load_config();
    cfg.touch_book(&state.files().db.display().to_string());
    if let Err(e) = state.save_config(&cfg) {
        eprintln!("could not save the config file: {}", e.message);
    }
}

/// Store the backup folder in a newly created book.
fn set_backup_folder(
    state: &AppState,
    open: &mut book::OpenBook,
    folder: Option<String>,
) -> CmdResult<()> {
    open.db.write(state.clock(), Origin::Ui, |tx| {
        let mut s = settings::load(tx.conn())?;
        s.backup_folder = folder;
        settings::save(tx, &s)
    })?;
    Ok(())
}

/// A backup or book folder typed or picked at setup or for a new book:
/// must be an existing folder (BAK-030).
fn check_folder(folder: Option<&str>) -> CmdResult<Option<String>> {
    Ok(settings::existing_folder(folder)?)
}

/// First-run setup (SECU-080), or a new book beside a locked one: a new
/// book named `name` (in `folder`, or the current book's folder) holding
/// `contents` (Empty or Standard, UI-085), or the unencrypted database
/// that is there, converted under its own name; then the backup folder is
/// stored in it. No passphrase is the user's explicit choice (SECU-015):
/// the new book is not encrypted, or the unencrypted database stays so.
#[tauri::command]
pub fn book_setup(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    backup_folder: Option<String>,
    name: String,
    folder: Option<String>,
    contents: NewBookContents,
) -> CmdResult<()> {
    setup(&state, passphrase, backup_folder, &name, folder, contents)
}

fn setup(
    state: &AppState,
    passphrase: Option<String>,
    backup_folder: Option<String>,
    name: &str,
    folder: Option<String>,
    contents: NewBookContents,
) -> CmdResult<()> {
    let backups = check_folder(backup_folder.as_deref())?;
    let contents = match contents {
        NewBookContents::Empty => Contents::Empty,
        NewBookContents::Standard => Contents::Standard,
        NewBookContents::Copy(_) => {
            return Err(IpcError::invalid("no book is open to copy"));
        }
    };
    let mut guard = state.book()?;
    if guard.is_some() {
        return Err(kansha_core::Error::Invalid("a book is already open".into()).into());
    }
    let pass = passphrase.map(Passphrase::new);
    let current = state.files();
    let mut open = match book::state(&current)? {
        // A locked or key-less book is no bar to making another beside it.
        BookState::New | BookState::Locked | BookState::KeyMissing => {
            let place = match check_folder(folder.as_deref())? {
                Some(f) => PathBuf::from(f),
                None => current.folder(),
            };
            let files = BookFiles::named(&place, name.trim())?;
            if files.db.is_file() && book::state(&files)? != BookState::New {
                return Err(kansha_core::Error::Invalid(format!(
                    "a book named {} is already in {}; choose another name or folder",
                    files.name(),
                    place.display()
                ))
                .into());
            }
            let open = book::create_with(&files, pass.as_ref(), state.clock(), contents)?;
            state.set_files(files);
            open
        }
        BookState::Unencrypted => match &pass {
            Some(pass) => book::convert(&current, pass, state.clock())?,
            None => {
                let mut open = open_current(state, &current, None, backups.as_deref())?;
                settings::record_no_passphrase(&mut open.db, true, state.clock())?;
                open
            }
        },
    };
    set_backup_folder(state, &mut open, backups)?;
    note_version(state, &mut open);
    *guard = Some(open);
    state.forget_session();
    state.start_session(false);
    drop(guard);
    remember_book(state);
    Ok(())
}

/// Unlock the book with the backup passphrase (SECU-020), or open one
/// that has none (SECU-015). A book from an
/// older Kansha is backed up, then migrated (BAK-020). `backup_folder` is
/// chosen on the start screen after that backup had nowhere to go
/// (`no_backup_folder`); it is then stored as the book's.
#[tauri::command(async)]
pub fn book_unlock(
    state: State<'_, AppState>,
    passphrase: Option<String>,
    backup_folder: Option<String>,
) -> CmdResult<()> {
    guarded(|| unlock(&state, passphrase, backup_folder))
}

fn unlock(
    state: &AppState,
    passphrase: Option<String>,
    backup_folder: Option<String>,
) -> CmdResult<()> {
    let guard = state.book()?;
    if guard.is_some() {
        return Ok(());
    }
    let pass = passphrase.map(Passphrase::new);
    let open = open_current(
        state,
        &state.files(),
        pass.as_ref(),
        backup_folder.as_deref(),
    )?;
    start_with(state, guard, open);
    Ok(())
}

/// `open` is the book now.
fn start_with(
    state: &AppState,
    mut guard: std::sync::MutexGuard<'_, Option<book::OpenBook>>,
    mut open: book::OpenBook,
) {
    note_version(state, &mut open);
    *guard = Some(open);
    state.forget_session();
    state.start_session(true);
    drop(guard);
    remember_book(state);
}

/// Open the book's files, backed up and migrated when an older Kansha
/// made them.
fn open_current(
    state: &AppState,
    files: &BookFiles,
    passphrase: Option<&Passphrase>,
    backup_folder: Option<&str>,
) -> CmdResult<book::OpenBook> {
    let mut open = book::unlock(files, passphrase)?;
    book::identify_or_warn(&mut open, files, state.clock());
    if open.db.needs_migration()? {
        let chosen = check_folder(backup_folder)?;
        let fallback = chosen
            .as_ref()
            .map(PathBuf::from)
            .or(state.downloads.clone());
        backup::back_up(
            &mut open.db,
            open.key_file.as_ref(),
            &files.name(),
            fallback.as_deref(),
            BackupKind::Migration,
            &state.app_version,
            state.clock(),
        )?;
        open.db.migrate(state.clock())?;
        if chosen.is_some() {
            set_backup_folder(state, &mut open, chosen)?;
        }
    }
    Ok(open)
}

/// A backup just made.
#[derive(Debug, Clone, Serialize, Type)]
pub struct BackupResult {
    pub path: String,
    pub created_at: Timestamp,
    pub integrity_issues: i64,
    /// The backup folder was missing; the backup went to Downloads.
    pub folder_missing: bool,
    pub pruned: i64,
}

fn backup_result(d: backup::Done) -> BackupResult {
    BackupResult {
        path: d.written.path.display().to_string(),
        created_at: d.written.manifest.created_at,
        integrity_issues: i64::try_from(d.written.integrity_issues).unwrap_or(i64::MAX),
        folder_missing: d.folder_missing,
        pruned: i64::try_from(d.pruned).unwrap_or(i64::MAX),
    }
}

/// File > Back Up Now (BAK-030).
#[tauri::command(async)]
pub fn backup_now(state: State<'_, AppState>) -> CmdResult<BackupResult> {
    state.backup(BackupKind::Manual).map(backup_result)
}

/// Whether a timed backup is due (SET-050). The UI asks every so often.
#[tauri::command]
pub fn backup_timed_due(state: State<'_, AppState>) -> CmdResult<bool> {
    state.timed_backup_due()
}

/// The timed backup (SET-050), kind `timeout`.
#[tauri::command(async)]
pub fn backup_timed_run(state: State<'_, AppState>) -> CmdResult<BackupResult> {
    state.backup(BackupKind::Timeout).map(backup_result)
}

/// The last backup and verification, and the folder backups go to.
#[derive(Debug, Clone, Serialize, Type)]
pub struct BackupInfo {
    pub status: BackupStatus,
    /// Where the next backup goes.
    pub folder: Option<String>,
    /// The chosen folder does not exist now.
    pub folder_missing_now: bool,
}

#[tauri::command]
pub fn backup_info(state: State<'_, AppState>) -> CmdResult<BackupInfo> {
    let downloads = state.downloads.clone();
    state.read(|db, _| {
        let status = settings::backup_status(db.conn())?;
        let chosen = settings::load(db.conn())?.backup_folder;
        let target = backup::target_folder(chosen.as_deref().map(Path::new), downloads.as_deref());
        let (folder, missing) = match target {
            Ok((f, m)) => (Some(f.display().to_string()), m),
            Err(_) => (None, chosen.is_some()),
        };
        Ok(BackupInfo {
            status,
            folder,
            folder_missing_now: missing,
        })
    })
}

/// A backup's manifest, read without the passphrase (BAK-070).
#[tauri::command]
pub fn backup_manifest(path: String) -> CmdResult<Manifest> {
    Ok(backup::read_manifest(Path::new(&path))?)
}

/// Verify backup… (BAK-080): decrypt with the passphrase, if it has one,
/// and run the
/// integrity check. A clean result is recorded in the open book when the
/// backup is one of its own.
#[derive(Debug, Clone, Serialize, Type)]
pub struct VerifyResult {
    pub manifest: Manifest,
    pub integrity: IntegrityReport,
}

#[tauri::command]
pub async fn backup_verify(
    state: State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
) -> CmdResult<VerifyResult> {
    guarded(|| {
        let pass = passphrase.map(Passphrase::new);
        let opened = backup::open(Path::new(&path), pass.as_ref(), state.clock())?;
        if opened.integrity.is_clean() {
            let now = state.clock().now();
            let name = state.files().name();
            state.write_as(Origin::System, |tx| {
                let id = settings::book_identity(tx.conn())?.map(|b| b.id);
                if backup::is_of(&opened.manifest, &name, id.as_deref()) {
                    settings::record_verified(tx, now)?;
                }
                Ok(())
            })?;
        }
        Ok(VerifyResult {
            manifest: opened.manifest,
            integrity: opened.integrity,
        })
    })
}

/// The check of the last backup at startup (BAK-080).
#[derive(Debug, Clone, Serialize, Type)]
pub struct LatestCheck {
    pub path: String,
    /// Why it failed; `None` when it passed.
    pub error: Option<String>,
}

/// Right after the book is unlocked, while the start screen still has
/// the passphrase: fully check the book's last backup (decrypt, run the
/// integrity check) and record the result in the book (BAK-080). The
/// book stays usable meanwhile; it is locked only to find the file and
/// to record. `None` when there is no backup to check.
#[tauri::command]
pub async fn backup_verify_latest(
    state: State<'_, AppState>,
    passphrase: Option<String>,
) -> CmdResult<Option<LatestCheck>> {
    guarded(|| {
        let files = state.files();
        // However it ends, the check is no longer running.
        let _done = EndVerifying(&state, files.db.clone());
        let downloads = state.downloads.clone();
        let Some(path) =
            state.read(|db, _| backup::latest(db.conn(), &files.name(), downloads.as_deref()))?
        else {
            return Ok(None);
        };
        let pass = passphrase.map(Passphrase::new);
        let v = backup::verify(&path, pass.as_ref(), state.clock());
        let shown = v.path.display().to_string();
        // Recorded only in the book it was checked for. Not a change the
        // timed backup waits for.
        if state.files().db == files.db {
            let clock = state.clock();
            state.with_book(|b| {
                b.db.write(clock, Origin::System, |tx| {
                    settings::record_startup_check(tx, v.at, &shown, v.error.as_deref())
                })
            })?;
        }
        Ok(Some(LatestCheck {
            path: shown,
            error: v.error,
        }))
    })
}

/// Marks the startup check finished when dropped, if the same book is
/// still open.
struct EndVerifying<'a>(&'a AppState, PathBuf);

impl Drop for EndVerifying<'_> {
    fn drop(&mut self) {
        if self.0.files().db == self.1 {
            self.0.end_verifying();
        }
    }
}

/// Restore, step 1 (BAK-070, BAK-075): open the backup with its
/// passphrase and compare it with the current book. Nothing changes until
/// [`restore_apply`].
#[tauri::command]
pub async fn restore_open(
    state: State<'_, AppState>,
    path: String,
    passphrase: Option<String>,
) -> CmdResult<RestorePreview> {
    guarded(|| {
        let pass = passphrase.map(Passphrase::new);
        let opened = backup::open(Path::new(&path), pass.as_ref(), state.clock())?;
        let comparison = {
            let guard = state.book()?;
            backup::compare(
                &opened.db,
                opened.manifest.created_at,
                guard.as_ref().map(|b| &b.db),
            )?
        };
        let preview = RestorePreview {
            manifest: opened.manifest.clone(),
            integrity: opened.integrity.clone(),
            comparison,
        };
        *state.pending_restore()? = Some(opened);
        Ok(preview)
    })
}

#[derive(Debug, Clone, Serialize, Type)]
pub struct RestorePreview {
    pub manifest: Manifest,
    pub integrity: IntegrityReport,
    pub comparison: Comparison,
}

/// Restore, step 2: back up the current book, then replace it with the
/// backup under a new database key, and open it. From now on the
/// backup's passphrase opens the book. A current book that is not open
/// cannot be backed up; copies of its files are kept beside it instead.
/// After a failure the current book is still open where possible, and the
/// restore can be tried again.
#[tauri::command(async)]
pub fn restore_apply(state: State<'_, AppState>) -> CmdResult<()> {
    guarded(|| {
        let mut guard = state.book()?;
        let mut pending = state.pending_restore()?;
        let opened = pending
            .as_ref()
            .ok_or_else(|| IpcError::internal("no restore is waiting"))?;
        let files = state.files();
        let was_open = guard.is_some();
        if let Some(b) = guard.as_mut() {
            backup::back_up(
                &mut b.db,
                b.key_file.as_ref(),
                &files.name(),
                state.downloads.as_deref(),
                BackupKind::Restore,
                &state.app_version,
                state.clock(),
            )?;
        }
        if let Err(e) = book::restore(&files, &mut guard, opened, state.clock()) {
            if was_open && guard.is_none() {
                // The start screen asks for the passphrase again.
                state.forget_session();
                state.start_session(false);
            }
            return Err(e.into());
        }
        if let Some(b) = guard.as_mut() {
            note_version(&state, b);
        }
        *pending = None;
        state.forget_session();
        state.start_session(false);
        drop(pending);
        drop(guard);
        remember_book(&state);
        Ok(())
    })
}

#[tauri::command]
pub fn restore_cancel(state: State<'_, AppState>) -> CmdResult<()> {
    *state.pending_restore()? = None;
    Ok(())
}

/// Change backup passphrase (SECU-040).
#[tauri::command]
pub async fn passphrase_change(
    state: State<'_, AppState>,
    old_passphrase: String,
    new_passphrase: String,
) -> CmdResult<()> {
    guarded(|| {
        let (old, new) = (
            Passphrase::new(old_passphrase),
            Passphrase::new(new_passphrase),
        );
        let mut guard = state.book()?;
        let b = guard.as_mut().ok_or_else(locked)?;
        b.key_file = Some(book::change_passphrase(
            &state.files(),
            b.keys()?,
            &old,
            &new,
        )?);
        Ok(())
    })
}

/// Set a passphrase… (SECU-015): encrypt the open book, which has none.
/// The book is backed up first, not encrypted, as it was.
#[tauri::command]
pub async fn passphrase_set(state: State<'_, AppState>, passphrase: String) -> CmdResult<()> {
    guarded(|| {
        let pass = Passphrase::new(passphrase);
        replace_keys(&state, |files, current| {
            book::set_passphrase(files, current, &pass, state.clock())
        })
    })
}

/// Remove passphrase… (SECU-015): the open book is not encrypted any
/// more. The current passphrase is checked first, and the book backed up,
/// encrypted, as it was.
#[tauri::command]
pub async fn passphrase_remove(state: State<'_, AppState>, passphrase: String) -> CmdResult<()> {
    guarded(|| {
        let pass = Passphrase::new(passphrase);
        {
            let guard = state.book()?;
            guard.as_ref().ok_or_else(locked)?.keys()?.unlock(&pass)?;
        }
        replace_keys(&state, |files, current| {
            book::remove_passphrase(files, current, &pass, state.clock())
        })
    })
}

/// Back up the open book, then replace it by `change`, as a restore does.
fn replace_keys(
    state: &AppState,
    change: impl FnOnce(&BookFiles, &mut Option<book::OpenBook>) -> kansha_core::Result<()>,
) -> CmdResult<()> {
    let mut guard = state.book()?;
    let files = state.files();
    let b = guard.as_mut().ok_or_else(locked)?;
    backup::back_up(
        &mut b.db,
        b.key_file.as_ref(),
        &files.name(),
        state.downloads.as_deref(),
        BackupKind::Bulk,
        &state.app_version,
        state.clock(),
    )?;
    let changed = change(&files, &mut guard);
    if changed.is_ok() || guard.is_none() {
        state.forget_session();
        state.start_session(false);
    }
    Ok(changed?)
}

/// Show database key (SECU-020), after the passphrase.
#[tauri::command]
pub async fn database_key_show(
    state: State<'_, AppState>,
    passphrase: String,
) -> CmdResult<String> {
    let pass = Passphrase::new(passphrase);
    state.with_book(|b| book::show_key(b.keys()?, &pass))
}

#[tauri::command]
pub fn settings_get(state: State<'_, AppState>) -> CmdResult<Settings> {
    state.read(|db, _| settings::load(db.conn()))
}

/// Store the book's settings (SET-070). A newly chosen backup folder must
/// exist; the stored one may be missing (BAK-030).
#[tauri::command]
pub fn settings_set(state: State<'_, AppState>, settings: Settings) -> CmdResult<Settings> {
    state.write(|tx| settings::store(tx, settings))
}

/// A book on the recent list (File menu).
#[derive(Debug, Clone, Serialize, Type)]
pub struct RecentBook {
    pub name: String,
    pub path: String,
    /// Its database file is still there.
    pub exists: bool,
    /// The book open (or waiting for its passphrase) now.
    pub current: bool,
}

/// The recent books, most recent first (SET-070).
#[tauri::command]
pub fn book_recent(state: State<'_, AppState>) -> Vec<RecentBook> {
    let current = state.files().db;
    state
        .load_config()
        .recent_books
        .into_iter()
        .map(|path| {
            let files = BookFiles::at(PathBuf::from(&path));
            RecentBook {
                name: files.name(),
                exists: files.db.is_file(),
                current: files.db == current,
                path,
            }
        })
        .collect()
}

/// File > New: create the book `name` in `folder` with its passphrase,
/// backup folder, and `contents` (UI-085: empty, Standard categories, or
/// a copy of the open book), then close the current book (backed up)
/// and open the new one. Nothing is closed if the new book cannot be
/// made.
#[tauri::command]
pub async fn book_new(
    state: State<'_, AppState>,
    folder: String,
    name: String,
    passphrase: Option<String>,
    backup_folder: Option<String>,
    contents: NewBookContents,
) -> CmdResult<()> {
    guarded(|| {
        let backups = check_folder(backup_folder.as_deref())?;
        let place = check_folder(Some(&folder))?
            .map(PathBuf::from)
            .unwrap_or_default();
        let files = BookFiles::named(&place, name.trim())?;
        if files.db.exists() {
            return Err(IpcError::invalid(format!(
                "{} already exists; open it, or choose another name",
                files.db.display()
            )));
        }
        let pass = passphrase.map(Passphrase::new);
        let mut open = match &contents {
            NewBookContents::Empty => {
                book::create_with(&files, pass.as_ref(), state.clock(), Contents::Empty)?
            }
            NewBookContents::Standard => {
                book::create_with(&files, pass.as_ref(), state.clock(), Contents::Standard)?
            }
            NewBookContents::Copy(opts) => {
                let guard = state.book()?;
                let source = guard.as_ref().ok_or_else(locked)?;
                book::create_with(
                    &files,
                    pass.as_ref(),
                    state.clock(),
                    Contents::Copy(&source.db, opts),
                )?
            }
        };
        set_backup_folder(&state, &mut open, backups)?;
        note_version(&state, &mut open);
        state.close_book();
        state.set_files(files);
        *state.book()? = Some(open);
        state.start_session(false);
        remember_book(&state);
        Ok(())
    })
}

/// File > Open and the recent list: close the current book (backed up)
/// and point at the book whose database is `path`. The start screen then
/// asks for its passphrase.
#[tauri::command]
pub fn book_open(state: State<'_, AppState>, path: String) -> CmdResult<BookStatus> {
    let files = BookFiles::at(PathBuf::from(&path));
    if files.db == state.files().db && state.book()?.is_some() {
        return status(&state);
    }
    if !files.db.is_file() {
        let mut cfg = state.load_config();
        cfg.forget_book(&path);
        if let Err(e) = state.save_config(&cfg) {
            eprintln!("could not save the config file: {}", e.message);
        }
        return Err(IpcError::invalid(format!("there is no book at {path}")));
    }
    book::recover(&files)?;
    if book::state(&files)? == BookState::New {
        return Err(IpcError::invalid(format!("{path} is not a Kansha book")));
    }
    // Refused before anything closes when another copy of Kansha has it
    // open; unlocking takes the lock for good.
    drop(book::lock(&files)?);
    state.close_book();
    state.set_files(files);
    status(&state)
}

/// File > Rename Book: rename the open book's files to `name` (its
/// backups then carry the new name). The passphrase is asked because the
/// book is closed for the rename and opened again; not for a book without
/// one.
#[tauri::command]
pub async fn book_rename(
    state: State<'_, AppState>,
    name: String,
    passphrase: Option<String>,
) -> CmdResult<BookStatus> {
    guarded(|| {
        let pass = passphrase.map(Passphrase::new);
        let files = state.files();
        let name = name.trim();
        let target = BookFiles::named(&files.folder(), name)?;
        {
            let mut guard = state.book()?;
            let b = guard.as_ref().ok_or_else(locked)?;
            // A wrong passphrase changes nothing.
            if let Some(k) = &b.key_file {
                let pass = pass
                    .as_ref()
                    .ok_or_else(|| IpcError::invalid("enter the book's passphrase"))?;
                k.unlock(pass)?;
            }
            // The new path goes on the recent list first, so a crash during
            // the rename is finished at the next start (`book::recover`).
            let mut cfg = state.load_config();
            cfg.touch_book(&target.db.display().to_string());
            state.save_config(&cfg)?;
            let renamed = book::rename_open(&files, &mut guard, name, pass.as_ref(), state.clock());
            // After a failure part way the database may be under the new name
            // already; the start screen then finishes it there.
            let moved = !files.db.is_file() && target.db.is_file();
            let (gone, now) = if renamed.is_ok() || moved {
                (&files, &target)
            } else {
                (&target, &files)
            };
            state.set_files(now.clone());
            cfg.touch_book(&now.db.display().to_string());
            cfg.forget_book(&gone.db.display().to_string());
            let saved = state.save_config(&cfg);
            renamed?;
            saved?;
            // `kansha add` checks names against the copy under the new name
            // (CLI-080).
            if let Some(open) = guard.as_ref()
                && let Err(e) =
                    kansha_core::entries::sidecar::write_names_copy(open.db.conn(), &target)
            {
                eprintln!("could not write the names copy: {e}");
            }
        }
        state.forget_session();
        status(&state)
    })
}

/// The system file picker for a book's database (File > Open).
#[tauri::command]
pub async fn pick_book_file(app: tauri::AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app
        .dialog()
        .file()
        .set_title("Open a Kansha book")
        .add_filter("Kansha book", &["db"]);
    if let Some(s) = start.filter(|s| Path::new(s).is_dir()) {
        d = d.set_directory(s);
    }
    picked(d.blocking_pick_file())
}

/// Theme, font, and font size (per computer, SET-070).
#[derive(Debug, Clone, Serialize, serde::Deserialize, Type)]
pub struct Appearance {
    pub theme: Option<String>,
    pub font: Option<String>,
    pub font_size: Option<i64>,
}

#[tauri::command]
pub fn appearance_get(state: State<'_, AppState>) -> Appearance {
    let cfg = state.load_config();
    Appearance {
        theme: cfg.theme,
        font: cfg.font,
        font_size: cfg.font_size,
    }
}

#[tauri::command]
pub fn appearance_set(state: State<'_, AppState>, appearance: Appearance) -> CmdResult<()> {
    let mut cfg = state.load_config();
    cfg.theme = appearance.theme;
    cfg.font = appearance.font;
    cfg.font_size = appearance
        .font_size
        .filter(|s| kansha_core::local_config::FONT_SIZES.contains(s));
    state.save_config(&cfg)
}

/// Where an import or export picker opens: the folder asked for, else
/// the Downloads folder, where downloads and saved attachments land.
/// Without a folder the system picker opens on its recent files.
pub(crate) fn import_start(app: &tauri::AppHandle, start: Option<String>) -> Option<PathBuf> {
    use tauri::Manager;
    start
        .map(PathBuf::from)
        .filter(|p| p.is_dir())
        .or_else(|| app.state::<AppState>().downloads.clone())
        .filter(|p| p.is_dir())
}

pub(crate) fn picked(p: Option<tauri_plugin_dialog::FilePath>) -> Option<String> {
    p.and_then(|p| p.into_path().ok())
        .map(|p: PathBuf| p.display().to_string())
}

/// The system folder picker (backup folder, BAK-030).
#[tauri::command]
pub async fn pick_folder(app: tauri::AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app.dialog().file().set_title("Backup folder");
    if let Some(s) = start.filter(|s| Path::new(s).is_dir()) {
        d = d.set_directory(s);
    }
    picked(d.blocking_pick_folder())
}

/// The system file picker for a backup `.zip` (BAK-070).
#[tauri::command]
pub async fn pick_backup_file(app: tauri::AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app
        .dialog()
        .file()
        .set_title("Choose a Kansha backup")
        .add_filter("Kansha backup", &["zip"]);
    if let Some(s) = start.filter(|s| Path::new(s).is_dir()) {
        d = d.set_directory(s);
    }
    picked(d.blocking_pick_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::ErrorKind;

    /// FA-26: an older book with no backup folder, on a computer with no
    /// Downloads folder: unlocking says which it is, and with a folder
    /// chosen backs up there, upgrades, and keeps the folder.
    #[test]
    fn an_older_book_without_a_backup_folder_takes_the_one_chosen() {
        let dir = tempfile::tempdir().unwrap();
        let made_by_0_108 = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/kansha-core/tests/fixtures/book-0.108.0");
        let files = BookFiles::in_folder(dir.path());
        std::fs::copy(made_by_0_108.join("book.bin"), &files.db).unwrap();
        std::fs::copy(made_by_0_108.join("book.key"), &files.key).unwrap();
        let state = AppState::new(files, dir.path().join("config.json"), None, "test".into());

        let e = unlock(&state, Some("secret".into()), None).unwrap_err();
        assert!(matches!(e.kind, ErrorKind::NoBackupFolder), "{e:?}");
        assert!(state.book().unwrap().is_none());

        let backups = dir.path().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        let chosen = backups.display().to_string();
        unlock(&state, Some("secret".into()), Some(chosen.clone())).unwrap();
        assert_eq!(std::fs::read_dir(&backups).unwrap().count(), 1);
        let stored = state
            .read(|db, _| Ok(settings::load(db.conn())?.backup_folder))
            .unwrap();
        assert_eq!(stored, Some(chosen));
    }

    /// The 0.108.0 book in `dir`, and Kansha `version` pointed at it.
    fn old_book(dir: &Path, version: &str) -> AppState {
        let made_by_0_108 = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../crates/kansha-core/tests/fixtures/book-0.108.0");
        let files = BookFiles::in_folder(dir);
        std::fs::copy(made_by_0_108.join("book.bin"), &files.db).unwrap();
        std::fs::copy(made_by_0_108.join("book.key"), &files.key).unwrap();
        AppState::new(
            files,
            dir.join("config.json"),
            Some(dir.to_path_buf()),
            version.into(),
        )
    }

    /// Change the old book as the Kansha that made it could have.
    fn change(state: &AppState, f: impl FnOnce(&mut kansha_core::Db)) {
        let mut open =
            book::unlock(&state.files(), Some(&Passphrase::new("secret".to_owned()))).unwrap();
        assert!(open.db.needs_migration().unwrap());
        f(&mut open.db);
    }

    fn opened_by(state: &AppState) -> Option<String> {
        state.read(|db, _| settings::opened_by(db.conn())).unwrap()
    }

    fn only_backup(dir: &Path) -> Manifest {
        let zips: Vec<PathBuf> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "zip"))
            .collect();
        assert_eq!(zips.len(), 1, "{zips:?}");
        backup::read_manifest(&zips[0]).unwrap()
    }

    /// BAK-035: the backup before an upgrade names the version upgraded
    /// from, when the book knows it.
    #[test]
    fn a_backup_before_an_upgrade_names_both_versions() {
        let dir = tempfile::tempdir().unwrap();
        let state = old_book(dir.path(), "9.9.0");
        change(&state, |db| {
            settings::record_opened_by(db, "0.108.0", &kansha_core::SystemClock).unwrap();
        });
        unlock(&state, Some("secret".into()), None).unwrap();
        let m = only_backup(dir.path());
        assert_eq!(m.kind, BackupKind::Migration);
        assert_eq!(m.app_version, "9.9.0");
        assert_eq!(m.upgraded_from.as_deref(), Some("0.108.0"));
        assert_eq!(opened_by(&state).as_deref(), Some("9.9.0"));

        // Any other backup is this version's.
        let done = state.backup(BackupKind::Manual).unwrap();
        assert_eq!(done.written.manifest.upgraded_from, None);

        // The name has the version whose data it is.
        let mut names: Vec<String> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".zip"))
            .collect();
        names.sort();
        assert_eq!(names.len(), 2);
        assert!(names[0].starts_with("Kansha-0.108.0-kansha-"), "{names:?}");
        assert!(names[1].starts_with("Kansha-9.9.0-kansha-"), "{names:?}");

        // A later version without an upgrade is recorded too.
        state.close_book();
        let later = AppState::new(
            state.files(),
            dir.path().join("config.json"),
            Some(dir.path().to_path_buf()),
            "9.9.1".into(),
        );
        unlock(&later, Some("secret".into()), None).unwrap();
        assert_eq!(opened_by(&later).as_deref(), Some("9.9.1"));
    }

    #[test]
    fn a_book_that_never_recorded_a_version_does_so_when_upgraded() {
        let dir = tempfile::tempdir().unwrap();
        let state = old_book(dir.path(), "9.9.0");
        unlock(&state, Some("secret".into()), None).unwrap();
        assert_eq!(only_backup(dir.path()).upgraded_from, None);
        assert_eq!(opened_by(&state).as_deref(), Some("9.9.0"));
    }

    #[test]
    fn a_failed_upgrade_leaves_the_recorded_version() {
        let dir = tempfile::tempdir().unwrap();
        let state = old_book(dir.path(), "9.9.0");
        change(&state, |db| {
            settings::record_opened_by(db, "0.108.0", &kansha_core::SystemClock).unwrap();
            // In the way of a column a later migration adds.
            db.conn()
                .execute_batch("ALTER TABLE schema_version ADD COLUMN fingerprint TEXT")
                .unwrap();
        });
        unlock(&state, Some("secret".into()), None).unwrap_err();
        assert!(state.book().unwrap().is_none());
        change(&state, |db| {
            assert_eq!(
                settings::opened_by(db.conn()).unwrap().as_deref(),
                Some("0.108.0")
            );
        });
    }

    fn zips(dir: &Path) -> Vec<Manifest> {
        let mut found: Vec<Manifest> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "zip"))
            .map(|p| backup::read_manifest(&p).unwrap())
            .collect();
        found.sort_by_key(|m| m.encrypted);
        found
    }

    /// SECU-015: an unencrypted database is asked about once. Without a
    /// passphrase it is backed up, upgraded, and opens without asking.
    #[test]
    fn an_unencrypted_database_can_stay_without_a_passphrase() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().display().to_string();
        let files = BookFiles::in_folder(dir.path());
        kansha_core::Db::open_in_memory_at(&kansha_core::SystemClock, 30)
            .unwrap()
            .export(&files.db, None)
            .unwrap();
        let state = AppState::new(files, dir.path().join("config.json"), None, "9.9.0".into());
        let s = status(&state).unwrap();
        assert!(s.state == BookState::Unencrypted && !s.no_passphrase && !s.open);

        setup(
            &state,
            None,
            Some(folder.clone()),
            "",
            None,
            NewBookContents::Empty,
        )
        .unwrap();
        let s = status(&state).unwrap();
        assert!(s.no_passphrase && s.open);
        let backups = zips(dir.path());
        assert_eq!(backups.len(), 1);
        assert!(!backups[0].encrypted && backups[0].kind == BackupKind::Migration);

        state.close_book();
        let s = status(&state).unwrap();
        assert!(s.no_passphrase && !s.open);
        unlock(&state, None, None).unwrap();
        assert!(status(&state).unwrap().open);
    }

    /// SECU-015: each change makes a backup of the book as it was.
    #[test]
    fn a_passphrase_is_set_and_removed_after_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(
            BookFiles::in_folder(dir.path()),
            dir.path().join("config.json"),
            Some(dir.path().to_path_buf()),
            "9.9.0".into(),
        );
        setup(&state, None, None, "kansha", None, NewBookContents::Empty).unwrap();
        let set = Passphrase::for_tests("secret");
        replace_keys(&state, |f, b| {
            book::set_passphrase(f, b, &set, state.clock())
        })
        .unwrap();
        let s = status(&state).unwrap();
        assert!(!s.no_passphrase && s.open && s.state == BookState::Locked);
        assert_eq!(zips(dir.path()).len(), 1);

        replace_keys(&state, |f, b| {
            book::remove_passphrase(f, b, &set, state.clock())
        })
        .unwrap();
        assert!(status(&state).unwrap().no_passphrase);
        let made = zips(dir.path());
        assert_eq!(made.len(), 2);
        assert!(!made[0].encrypted && made[1].encrypted);
        assert!(made.iter().all(|m| m.kind == BackupKind::Bulk));
    }
}
