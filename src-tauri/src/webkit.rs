//! Starts the app again with WebKit's DMA-BUF drawing off (NFR-060).
//!
//! On exit, that drawing crashes WebKitGTK's web process inside the
//! NVIDIA EGL driver, and the desktop reports an application crash.
//! WebKit reads the setting from the environment. Changing this process's
//! own environment is `unsafe`, so the program replaces itself with a copy
//! that has it: same process id, same arguments, before any window opens.

use std::ffi::OsStr;
use std::os::unix::process::CommandExt;
use std::process::Command;

const SETTING: &str = "WEBKIT_DISABLE_DMABUF_RENDERER";

/// Whether to start again. Any value already there stands: it is the
/// user's own (`0` turns this off), or this program's from a moment ago,
/// so it starts again once at most.
fn needed(current: Option<&OsStr>) -> bool {
    current.is_none()
}

/// Returns when the setting is there, or when starting again failed: the
/// app then runs without it, which costs only the crash notice.
pub fn restart_with_setting() {
    if !needed(std::env::var_os(SETTING).as_deref()) {
        return;
    }
    let error = match std::env::current_exe() {
        Ok(program) => Command::new(program)
            .args(std::env::args_os().skip(1))
            .env(SETTING, "1")
            .exec(),
        Err(e) => e,
    };
    eprintln!("could not start again with {SETTING}=1: {error}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn starts_again_only_when_the_setting_is_absent() {
        assert!(needed(None));
        for set in ["1", "0", ""] {
            assert!(!needed(Some(OsStr::new(set))), "{set:?}");
        }
    }
}
