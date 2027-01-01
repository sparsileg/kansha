//! Command handlers: map arguments, call `kansha-core`, map errors. No
//! financial logic lives here (spec §17.1, CONVENTIONS §3).

pub mod accounts;
pub mod book;
pub mod budget;
pub mod entries;
pub mod help;
pub mod import;
pub mod insights;
pub mod invest;
pub mod ledger;
pub mod lists;
pub mod loan;
pub mod pdf;
pub mod popup;
pub mod reconcile;
pub mod reports;
pub mod sample;
pub mod schedule;

use kansha_core::Date;
use kansha_core::local_config::WindowMode;
use tauri::State;

use crate::state::{AppState, CmdResult, IpcError};

/// The running application version, as declared in `tauri.conf.json`.
#[tauri::command]
pub fn app_version(app: tauri::AppHandle) -> String {
    app.package_info().version.to_string()
}

/// The User's Guide as a PDF (UI-048, #133): astryx.tools serves the one
/// on the latest published release.
pub const GUIDE_URL: &str = "https://astryx.tools/kansha_assets/kansha-guide.pdf";

/// Help > User's Guide (PDF) (UI-048): open it in the web browser. Kansha
/// itself makes no request.
#[tauri::command]
pub fn help_open_guide(app: tauri::AppHandle) -> CmdResult<()> {
    use tauri_plugin_opener::OpenerExt;

    app.opener()
        .open_url(GUIDE_URL, None::<&str>)
        .map_err(|_| IpcError::internal(format!("no browser opened. It is at {GUIDE_URL}")))
}

/// The newest database schema version this build understands; an open
/// book is migrated up to it.
#[tauri::command]
pub fn schema_version() -> u32 {
    kansha_core::persistence::migrate::LATEST_VERSION
}

/// Show the start page or the working window at its size for this
/// screen (SET-070). Not async, so Tauri runs it on the main thread, as
/// reading the size from GTK needs.
#[tauri::command]
pub fn window_mode(window: tauri::Window, state: State<'_, AppState>, mode: WindowMode) {
    crate::window::set_mode(&window, &state, mode);
}

/// Today's date from the app clock (financial dates never come from the
/// browser).
#[tauri::command]
pub fn today(state: State<'_, AppState>) -> CmdResult<Date> {
    Ok(state.today())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::help::GUIDE_JSON_RESOURCE;

    /// A command that backs the book up first takes seconds in a large
    /// one: it must not run on the window's own thread (NFR-050).
    #[test]
    fn commands_that_back_up_are_async() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
        let mut found = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let path = file.unwrap().path();
            let text = std::fs::read_to_string(&path).unwrap();
            // Up to the tests: this one names the call too.
            let code = text.split("#[cfg(test)]").next().unwrap();
            for command in code.split("#[tauri::command").skip(1) {
                if !command.contains(".backup(") {
                    continue;
                }
                found += 1;
                let head = command.split('{').next().unwrap();
                assert!(
                    command.starts_with("(async)]") || head.contains("pub async fn"),
                    "{}: {head}",
                    path.display()
                );
            }
        }
        assert!(found >= 10, "{found}");
    }

    /// Off the window's thread, a panic must be caught in the command: the
    /// window would wait for its answer without end (NFR-060, FA-47).
    #[test]
    fn async_commands_are_guarded() {
        /// Only open a system dialog, or catch a panic as the end of the
        /// thread the work runs on.
        const OTHERS: [&str; 9] = [
            "pick_folder",
            "pick_backup_file",
            "pick_book_file",
            "pick_import_file",
            "pick_vanguard_files",
            "pick_bank_file",
            "pick_entries_file",
            "pick_price_file",
            "report_save_pdf",
        ];
        const GUARDS: [&str; 7] = [
            "guarded(",
            "stage_",
            ".read(",
            ".read_to_write(",
            ".with_book(",
            ".write",
            ".backup(",
        ];
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands");
        let mut found = 0;
        for file in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let code = text.split("#[cfg(test)]").next().unwrap();
            for command in code.split("#[tauri::command").skip(1) {
                // Up to the end of its function.
                let command = command.split("\n}\n").next().unwrap();
                let (head, body) = command.split_once('{').unwrap();
                if !head.starts_with("(async)]") && !head.contains("pub async fn") {
                    continue;
                }
                found += 1;
                let name = head.split("fn ").nth(1).unwrap();
                let name = name.split(['(', '<']).next().unwrap();
                assert!(
                    OTHERS.contains(&name)
                        || GUARDS.iter().any(|g| body.contains(g))
                        || body.contains("state.timed_backup_due()"),
                    "{name}"
                );
            }
        }
        assert!(found >= 60, "{found}");
    }

    /// FA-42 b: the window may open only the addresses it needs, and every
    /// one it offers is among them: the downloads page and the guide's
    /// outside links (SECU-070).
    #[test]
    fn the_window_opens_only_the_addresses_it_needs() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let caps: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.join("capabilities/default.json")).unwrap(),
        )
        .unwrap();
        let mut allowed = Vec::new();
        for p in caps["permissions"].as_array().unwrap() {
            let name = p.as_str().or(p["identifier"].as_str()).unwrap();
            if !name.starts_with("opener:") {
                continue;
            }
            assert_eq!(name, "opener:allow-open-url");
            for a in p["allow"].as_array().unwrap() {
                allowed.push(a["url"].as_str().unwrap().strip_suffix('*').unwrap());
            }
        }
        assert_eq!(allowed.len(), 2);
        let mut links = vec![kansha_core::update::DOWNLOADS_URL.to_string()];
        for file in std::fs::read_dir(dir.join("../guide/chapters")).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            for (i, _) in text.match_indices("http") {
                let link = &text[i..];
                if link.starts_with("http://") || link.starts_with("https://") {
                    let end = link.find([')', '>', ' ', '\n', '`']).unwrap_or(link.len());
                    links.push(link[..end].to_string());
                }
            }
        }
        assert!(links.len() >= 2, "{links:?}");
        for link in links {
            assert!(allowed.iter().any(|a| link.starts_with(a)), "{link}");
        }
    }

    /// UI-048: the bundle puts the in-app guide where `help_guide`
    /// looks, and leaves the PDF out (#133).
    #[test]
    fn only_the_in_app_guide_is_bundled() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(
            dir.join(GUIDE_JSON_RESOURCE).is_file(),
            "build the guide: just guide"
        );
        let conf: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(dir.join("tauri.conf.json")).unwrap())
                .unwrap();
        assert_eq!(
            conf["bundle"]["resources"],
            serde_json::json!({ GUIDE_JSON_RESOURCE: GUIDE_JSON_RESOURCE })
        );
    }
}
