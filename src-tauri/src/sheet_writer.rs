//! Writes the holdings file after saved changes (INV-085), in the
//! background: a change wakes it, it waits a moment for the rest of a
//! burst, then rewrites the file if its text changed. Saving never waits
//! on it. A failure is sent to the window as `holdings-export-failed`,
//! once until the file is written again.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};

use crate::state::AppState;

/// How long a burst of changes may run before the files are written.
const QUIET: Duration = Duration::from_millis(1500);

/// Run until the app ends; `wake` is the sender's other end.
pub fn run(app: AppHandle, wake: Receiver<()>) {
    let mut last_error: Option<String> = None;
    while wake.recv().is_ok() {
        // Wait until no change has come for a moment.
        loop {
            match wake.recv_timeout(QUIET) {
                Ok(()) => {}
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        let state = app.state::<AppState>();
        match state.write_holdings_file(true) {
            Ok(_) => last_error = None,
            Err(e) => {
                if last_error.as_deref() != Some(e.message.as_str()) {
                    let _ = app.emit("holdings-export-failed", e.message.clone());
                }
                last_error = Some(e.message);
            }
        }
    }
}
