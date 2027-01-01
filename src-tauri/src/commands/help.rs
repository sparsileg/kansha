//! The User's Guide inside the app (UI-048, #84): the guide as JSON,
//! built by `guide/build-guide.sh` (guide-json.lua) and bundled with the
//! app. Help text only; nothing here touches a book.

use serde::{Deserialize, Serialize};
use specta::Type;

use kansha_core::Error;
use kansha_core::update::{self, VersionCheck};

use crate::state::{CmdResult, IpcError, guarded};
use crate::web;

/// The guide JSON among the app's bundled resources.
pub const GUIDE_JSON_RESOURCE: &str = "help/kansha-guide.json";

/// The whole guide: its chapters, and the index terms search uses.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct Guide {
    /// The app version the guide was built for.
    pub version: String,
    pub chapters: Vec<GuideChapter>,
    /// The index's terms and the words that mark them.
    pub terms: Vec<GuideTerm>,
    /// Quicken's words and the term each points to ("see" entries).
    pub see: Vec<GuideSee>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct GuideChapter {
    /// Its file name: "register".
    pub id: String,
    pub title: String,
    /// "7", or "A" for an appendix.
    pub label: String,
    pub appendix: bool,
    /// The chapter as HTML, built from the guide's own Markdown.
    pub html: String,
    /// The chapter's text before its first subheading (under the
    /// chapter's id), then each subheading's.
    pub sections: Vec<GuideSection>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct GuideSection {
    /// "register/splits"; the HTML heading's id.
    pub id: String,
    pub title: String,
    /// 1 for the chapter itself, then 2, 3, …
    pub level: u8,
    /// Plain text, for search.
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct GuideTerm {
    pub name: String,
    pub words: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct GuideSee {
    pub from: String,
    pub to: String,
}

/// The guide from its JSON; `None` for the empty stand-in a build
/// without the guide has (build.rs).
pub fn parse(bytes: &[u8]) -> Result<Option<Guide>, serde_json::Error> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    serde_json::from_slice(bytes).map(Some)
}

/// Help > User's Guide: the guide for the Guide view; `None` when this
/// build does not have it.
#[tauri::command]
pub fn help_guide(app: tauri::AppHandle) -> CmdResult<Option<Guide>> {
    use tauri::Manager;
    use tauri::path::BaseDirectory;

    let path = app
        .path()
        .resolve(GUIDE_JSON_RESOURCE, BaseDirectory::Resource)
        .map_err(|e| IpcError::internal(e.to_string()))?;
    let Ok(bytes) = std::fs::read(&path) else {
        return Ok(None);
    };
    parse(&bytes)
        .map_err(|e| IpcError::internal(format!("The User's Guide could not be read: {e}")))
}

/// Help > Check for a New Version (UI-077, #129): ask GitHub for the
/// latest published release, only when this is clicked. Off the main
/// thread: the answer can take 15 seconds.
#[tauri::command(async)]
pub fn check_new_version(app: tauri::AppHandle) -> CmdResult<VersionCheck> {
    guarded(|| {
        let r = web::get(&web::agent(), update::LATEST_URL).map_err(|_| {
            Error::Invalid(
                "Kansha could not reach GitHub. Check your internet connection and try again."
                    .into(),
            )
        })?;
        if r.status >= 400 {
            return Err(Error::Invalid(format!(
                "GitHub could not answer just now (error {}). Try again later.",
                r.status
            ))
            .into());
        }
        Ok(update::check(
            &r.body,
            &app.package_info().version.to_string(),
        )?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn the_empty_stand_in_is_no_guide() {
        assert!(parse(b"").unwrap().is_none());
        assert!(parse(b" \n").unwrap().is_none());
        assert!(parse(b"{").is_err());
    }

    /// The guide `just guide` built, when there is one: every chapter
    /// has its own section first, and no id repeats (links and search
    /// results go by id).
    #[test]
    fn the_built_guide_reads_and_its_ids_are_unique() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/help/kansha-guide.json");
        let Some(guide) = std::fs::read(path).ok().and_then(|b| parse(&b).unwrap()) else {
            return; // not built here (CI): nothing to check
        };
        assert!(guide.chapters.len() > 10);
        let mut ids = HashSet::new();
        for c in &guide.chapters {
            assert_eq!(c.sections[0].id, c.id);
            assert_eq!(c.sections[0].level, 1);
            assert!(c.html.contains(&format!("id=\"{}\"", c.id)), "{}", c.id);
            for s in &c.sections {
                assert!(ids.insert(s.id.clone()), "{} twice", s.id);
            }
        }
        assert!(guide.see.iter().any(|s| s.from == "QuickFill"));
    }
}
