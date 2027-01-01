//! Help > Check for a New Version (UI-077, #129): read GitHub's answer
//! about the latest published release and compare it with this one. The
//! request itself is the desktop shell's (SECU-070).

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// GitHub's address for the latest published release; it leaves out
/// drafts and prereleases.
pub const LATEST_URL: &str = "https://api.github.com/repos/sparsileg/kansha/releases/latest";

/// The page a newer version is downloaded from, for the browser.
pub const DOWNLOADS_URL: &str = "https://github.com/sparsileg/kansha/releases/latest";

/// What Help > Check for a New Version found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VersionCheck {
    /// This version.
    pub current: String,
    /// The version to download; `None` when this one is the latest.
    pub newer: Option<String>,
    /// Where to download it.
    pub downloads: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// "0.110.1" or "v0.110.1" as numbers, so 0.110 is newer than 0.95.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let v = version.trim();
    let mut parts = v.strip_prefix('v').unwrap_or(v).split('.');
    let mut out = [0; 3];
    for (i, n) in out.iter_mut().enumerate() {
        match parts.next() {
            Some(p) => *n = p.parse().ok()?,
            None if i > 0 => {}
            None => return None,
        }
    }
    parts.next().is_none().then_some(out)
}

fn unreadable() -> Error {
    Error::Invalid("GitHub's answer could not be read; try again later".into())
}

/// What to say when GitHub answers with the error `status`. 404 means it
/// found no published release: there is none, or the project is private or
/// has moved (#177).
pub fn refused(status: u16) -> Error {
    if status == 404 {
        return Error::Invalid("No published version of Kansha was found on GitHub.".into());
    }
    Error::Invalid(format!(
        "GitHub could not answer just now (error {status}). Try again later."
    ))
}

/// Compare `current` with the release in GitHub's `reply`.
pub fn check(reply: &str, current: &str) -> Result<VersionCheck> {
    let release: Release = serde_json::from_str(reply).map_err(|_| unreadable())?;
    let latest = numbers(&release.tag_name).ok_or_else(unreadable)?;
    let own = numbers(current).ok_or_else(unreadable)?;
    let newer = (latest > own && !release.draft && !release.prerelease).then(|| {
        let tag = release.tag_name.trim();
        tag.strip_prefix('v').unwrap_or(tag).to_string()
    });
    Ok(VersionCheck {
        current: current.to_string(),
        newer,
        downloads: DOWNLOADS_URL.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn newer(tag: &str, current: &str) -> Option<String> {
        let reply = format!(r#"{{"tag_name":"{tag}","draft":false,"prerelease":false,"id":1}}"#);
        check(&reply, current).unwrap().newer
    }

    /// Numbers, not text: 0.110 is newer than 0.95.
    #[test]
    fn a_newer_release_is_offered_and_the_same_or_an_older_one_is_not() {
        assert_eq!(newer("v0.110.0", "0.95.0").as_deref(), Some("0.110.0"));
        assert_eq!(newer("v0.111.1", "0.111.0").as_deref(), Some("0.111.1"));
        assert_eq!(newer("v1.0.0", "0.111.0").as_deref(), Some("1.0.0"));
        assert_eq!(newer("1.0", "0.111.0").as_deref(), Some("1.0"));
        assert_eq!(newer("v0.111.0", "0.111.0"), None);
        assert_eq!(newer("v0.95.0", "0.110.0"), None);
    }

    #[test]
    fn drafts_and_prereleases_are_ignored() {
        for flag in ["draft", "prerelease"] {
            let reply = format!(r#"{{"tag_name":"v9.0.0","{flag}":true}}"#);
            assert_eq!(check(&reply, "0.111.0").unwrap().newer, None, "{flag}");
        }
        assert!(LATEST_URL.ends_with("/releases/latest"));
    }

    /// #177: 404 is GitHub's answer when nothing is published, not a
    /// fault of GitHub's.
    #[test]
    fn nothing_published_is_told_apart_from_other_errors() {
        let e = refused(404).to_string();
        assert!(
            e.contains("No published version of Kansha was found"),
            "{e}"
        );
        assert!(!e.contains("could not answer"), "{e}");
        for status in [403, 429, 503] {
            let e = refused(status).to_string();
            assert!(e.contains("could not answer just now"), "{e}");
            assert!(e.contains(&status.to_string()), "{e}");
        }
    }

    #[test]
    fn an_answer_that_is_not_a_release_is_a_plain_message() {
        for reply in [
            "",
            "<html>",
            "{}",
            r#"{"tag_name":"nightly"}"#,
            r#"{"tag_name":"v1.2.3.4"}"#,
        ] {
            let e = check(reply, "0.111.0").unwrap_err().to_string();
            assert!(e.contains("could not be read"), "{reply}: {e}");
        }
    }
}
