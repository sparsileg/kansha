//! Quicken import commands (MIG): pick a file, stage and preview it, map,
//! try or run the import, list and roll back batches. The staged file
//! waits in `AppState` until it is imported or cancelled (MIG-040).
//! Vanguard and Fidelity transaction downloads (MIG-205, MIG-206) the
//! same way, and bank and card downloads into Review entries (MIG-207).

use std::path::Path;

use kansha_core::backup::BackupKind;
use kansha_core::import::bank::{BankFile, BankOptions, BankPreview, BankResult};
use kansha_core::import::vanguard::{VanguardFiles, VanguardOptions, VgPreview, VgResult};
use kansha_core::import::{
    self, ArchiveTarget, ImportOptions, ImportPreview, ImportResult, RollbackCheck, RollbackResult,
    Staged,
};
use kansha_core::persistence::imports::{self, ImportBatch};
use tauri::State;

use crate::state::{AppState, CmdResult, IpcError};

/// Choose a QIF file.
#[tauri::command]
#[specta::specta]
pub async fn pick_import_file(app: tauri::AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app
        .dialog()
        .file()
        .set_title("Import a Quicken QIF file")
        .add_filter("Quicken QIF", &["qif", "QIF"]);
    if let Some(dir) = super::book::import_start(&app, start) {
        d = d.set_directory(dir);
    }
    super::book::picked(d.blocking_pick_file())
}

/// Read and stage a file; its preview with the default mapping.
#[tauri::command]
#[specta::specta]
pub async fn import_open(state: State<'_, AppState>, path: String) -> CmdResult<ImportPreview> {
    stage_qif(&state, Staged::read(Path::new(&path))?)
}

/// A file dropped on the window: its name, without folders, and
/// contents.
#[derive(Debug, Clone, serde::Deserialize, specta::Type)]
pub struct DroppedFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// Stage a QIF file dropped on the import window; its preview, as
/// `import_open`.
#[tauri::command]
#[specta::specta]
pub async fn import_open_dropped(
    state: State<'_, AppState>,
    file: DroppedFile,
) -> CmdResult<ImportPreview> {
    stage_qif(&state, Staged::new(&file.name, file.bytes))
}

fn stage_qif(state: &AppState, staged: Staged) -> CmdResult<ImportPreview> {
    let preview = state
        .read(|db, _| staged.preview(db.conn(), &ImportOptions::default()))
        .map_err(|e| step("Reading the file", e))?;
    *state.pending_import()? = Some(staged);
    Ok(preview)
}

/// The staged file's preview with this mapping (MIG-050, MIG-060).
#[tauri::command]
#[specta::specta]
pub async fn import_preview(
    state: State<'_, AppState>,
    options: ImportOptions,
) -> CmdResult<ImportPreview> {
    let guard = state.pending_import()?;
    let staged = guard.as_ref().ok_or_else(nothing_staged)?;
    state
        .read(|db, _| staged.preview(db.conn(), &options))
        .map_err(|e| step("Checking the mapping", e))
}

/// Import the staged file (MIG-080), or with `dry_run` try it and roll it
/// back. A real run backs up first and keeps an encrypted copy of the
/// file (MIG-170); once committed, the staged file is let go.
#[tauri::command]
#[specta::specta]
pub async fn import_run(
    state: State<'_, AppState>,
    options: ImportOptions,
    dry_run: bool,
) -> CmdResult<ImportResult> {
    let staged = state.pending_import()?.clone().ok_or_else(nothing_staged)?;
    if !dry_run {
        state
            .backup(BackupKind::Import)
            .map_err(|e| step("The backup before the import", e))?;
    }
    let files = state.files();
    let clock = *state.clock();
    let result = state
        .with_book(|b| {
            let archive = ArchiveTarget {
                folder: files.folder(),
                book: files.name(),
                key: b.key_file.public_key()?,
            };
            staged.run(&mut b.db, &clock, &options, dry_run, Some(&archive))
        })
        .map_err(|e| {
            step(
                if dry_run {
                    "The test import"
                } else {
                    "The import"
                },
                e,
            )
        })?;
    if result.committed {
        state.note_import();
        *state.pending_import()? = None;
    }
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub fn import_cancel(state: State<'_, AppState>) -> CmdResult<()> {
    *state.pending_import()? = None;
    Ok(())
}

/// Every import batch, newest first.
#[tauri::command]
#[specta::specta]
pub fn import_batches(state: State<'_, AppState>) -> CmdResult<Vec<ImportBatch>> {
    state.read(|db, _| imports::list(db.conn()))
}

/// What rolling an import back would lose (#113): its transactions
/// changed by hand since.
#[tauri::command]
#[specta::specta]
pub fn import_rollback_check(state: State<'_, AppState>, batch: i64) -> CmdResult<RollbackCheck> {
    state.read(|db, _| import::rollback_check(db.conn(), batch))
}

/// Roll a committed import back (MIG-080), after a backup.
#[tauri::command]
#[specta::specta]
pub async fn import_rollback(state: State<'_, AppState>, batch: i64) -> CmdResult<RollbackResult> {
    state
        .backup(BackupKind::Import)
        .map_err(|e| step("The backup before the rollback", e))?;
    let clock = *state.clock();
    let result = state
        .with_book(|b| import::rollback(&mut b.db, &clock, batch))
        .map_err(|e| step("The rollback", e))?;
    state.note_import();
    Ok(result)
}

/// Choose one or more Vanguard or Fidelity transaction downloads (CSV).
#[tauri::command]
#[specta::specta]
pub async fn pick_vanguard_files(app: tauri::AppHandle, start: Option<String>) -> Vec<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app
        .dialog()
        .file()
        .set_title("Import Vanguard or Fidelity transaction downloads")
        .add_filter("CSV, QFX, OFX", &["csv", "CSV", "qfx", "QFX", "ofx", "OFX"]);
    if let Some(dir) = super::book::import_start(&app, start) {
        d = d.set_directory(dir);
    }
    d.blocking_pick_files()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|p| super::book::picked(Some(p)))
        .collect()
}

/// Read and stage Vanguard files; their preview with the defaults
/// (MIG-205).
#[tauri::command]
#[specta::specta]
pub async fn vanguard_open(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<VgPreview> {
    let paths: Vec<&Path> = paths.iter().map(Path::new).collect();
    stage_vanguard(&state, VanguardFiles::read(&paths)?)
}

/// Stage Vanguard or Fidelity files dropped on the import window; their
/// preview, as `vanguard_open`.
#[tauri::command]
#[specta::specta]
pub async fn vanguard_open_dropped(
    state: State<'_, AppState>,
    files: Vec<DroppedFile>,
) -> CmdResult<VgPreview> {
    let staged = files
        .into_iter()
        .map(|f| Staged::new(&f.name, f.bytes))
        .collect();
    stage_vanguard(&state, VanguardFiles::new(staged)?)
}

fn stage_vanguard(state: &AppState, files: VanguardFiles) -> CmdResult<VgPreview> {
    let today = state.today();
    let preview = state
        .read(|db, _| files.preview(db.conn(), today, &VanguardOptions::default()))
        .map_err(|e| step("Reading the files", e))?;
    *state.pending_vanguard()? = Some(files);
    Ok(preview)
}

/// The staged Vanguard files' preview with these answers.
#[tauri::command]
#[specta::specta]
pub async fn vanguard_preview(
    state: State<'_, AppState>,
    options: VanguardOptions,
) -> CmdResult<VgPreview> {
    let guard = state.pending_vanguard()?;
    let files = guard.as_ref().ok_or_else(nothing_staged)?;
    let today = state.today();
    state
        .read(|db, _| files.preview(db.conn(), today, &options))
        .map_err(|e| step("Checking the answers", e))
}

/// Import the staged Vanguard files as one batch, or with `dry_run` try
/// it and roll it back. A real run backs up first and keeps an
/// encrypted copy of each file.
#[tauri::command]
#[specta::specta]
pub async fn vanguard_run(
    state: State<'_, AppState>,
    options: VanguardOptions,
    dry_run: bool,
) -> CmdResult<VgResult> {
    let staged = state
        .pending_vanguard()?
        .clone()
        .ok_or_else(nothing_staged)?;
    if !dry_run {
        state
            .backup(BackupKind::Import)
            .map_err(|e| step("The backup before the import", e))?;
    }
    let files = state.files();
    let clock = *state.clock();
    let result = state
        .with_book(|b| {
            let archive = ArchiveTarget {
                folder: files.folder(),
                book: files.name(),
                key: b.key_file.public_key()?,
            };
            staged.run(&mut b.db, &clock, &options, dry_run, Some(&archive))
        })
        .map_err(|e| {
            step(
                if dry_run {
                    "The test import"
                } else {
                    "The import"
                },
                e,
            )
        })?;
    if result.committed {
        state.note_import();
        *state.pending_vanguard()? = None;
    }
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub fn vanguard_cancel(state: State<'_, AppState>) -> CmdResult<()> {
    *state.pending_vanguard()? = None;
    Ok(())
}

/// Choose a bank or card download (OFX, QFX).
#[tauri::command]
#[specta::specta]
pub async fn pick_bank_file(app: tauri::AppHandle, start: Option<String>) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    let mut d = app
        .dialog()
        .file()
        .set_title("Import a bank or card download")
        .add_filter("OFX or QFX", &["ofx", "OFX", "qfx", "QFX"]);
    if let Some(dir) = super::book::import_start(&app, start) {
        d = d.set_directory(dir);
    }
    super::book::picked(d.blocking_pick_file())
}

/// Read and stage a download; its preview, each card statement matched
/// to an account where one can be (MIG-207).
#[tauri::command]
#[specta::specta]
pub async fn bank_open(state: State<'_, AppState>, path: String) -> CmdResult<BankPreview> {
    stage_bank(&state, BankFile::read(Path::new(&path))?)
}

/// Stage a download dropped on the import window; its preview, as
/// `bank_open`.
#[tauri::command]
#[specta::specta]
pub async fn bank_open_dropped(
    state: State<'_, AppState>,
    file: DroppedFile,
) -> CmdResult<BankPreview> {
    stage_bank(&state, BankFile::new(&file.name, file.bytes)?)
}

fn stage_bank(state: &AppState, file: BankFile) -> CmdResult<BankPreview> {
    let preview = state
        .read(|db, _| file.preview(db.conn(), &BankOptions::default()))
        .map_err(|e| step("Reading the file", e))?;
    *state.pending_bank()? = Some(file);
    Ok(preview)
}

/// The staged download's preview with these account choices.
#[tauri::command]
#[specta::specta]
pub async fn bank_preview(
    state: State<'_, AppState>,
    options: BankOptions,
) -> CmdResult<BankPreview> {
    let guard = state.pending_bank()?;
    let file = guard.as_ref().ok_or_else(nothing_staged)?;
    state
        .read(|db, _| file.preview(db.conn(), &options))
        .map_err(|e| step("Checking the accounts", e))
}

/// Add the staged download's new rows to Review entries as one import.
/// Backs up first and keeps an encrypted copy of the file (MIG-170).
#[tauri::command]
#[specta::specta]
pub async fn bank_run(state: State<'_, AppState>, options: BankOptions) -> CmdResult<BankResult> {
    let staged = state.pending_bank()?.clone().ok_or_else(nothing_staged)?;
    state
        .backup(BackupKind::Import)
        .map_err(|e| step("The backup before the import", e))?;
    let files = state.files();
    let clock = *state.clock();
    let result = state
        .with_book(|b| {
            let archive = ArchiveTarget {
                folder: files.folder(),
                book: files.name(),
                key: b.key_file.public_key()?,
            };
            staged.run(&mut b.db, &clock, &options, Some(&archive))
        })
        .map_err(|e| step("The import", e))?;
    if result.batch.is_some() {
        state.note_import();
    }
    *state.pending_bank()? = None;
    Ok(result)
}

#[tauri::command]
#[specta::specta]
pub fn bank_cancel(state: State<'_, AppState>) -> CmdResult<()> {
    *state.pending_bank()? = None;
    Ok(())
}

/// Say which step failed: "database error: out of memory" alone does not.
fn step(what: &str, mut e: IpcError) -> IpcError {
    e.message = format!("{what} failed: {}", e.message);
    e
}

fn nothing_staged() -> IpcError {
    IpcError::invalid("No file is waiting to be imported; choose one first.")
}
