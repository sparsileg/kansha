//! Crate-wide error type.

use thiserror::Error;

/// Errors produced by `kansha-core`.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum Error {
    /// Text could not be parsed as the named kind of value.
    #[error("invalid {kind} {input:?}: {reason}")]
    Parse {
        kind: &'static str,
        input: String,
        reason: String,
    },

    /// A calculation exceeded the range of its integer representation.
    #[error("arithmetic overflow in {0}")]
    Overflow(&'static str),

    /// A request broke a domain rule (e.g. a category moved under its own
    /// child). The message is suitable for display.
    #[error("{0}")]
    Invalid(String),

    /// No row with this ID. The ID is for the program: a message shows
    /// none (UI-060).
    #[error(
        "the {} was not found; it may have been deleted meanwhile",
        noun(entity)
    )]
    NotFound { entity: &'static str, id: i64 },

    /// The row is referenced elsewhere and cannot be deleted; hide, close,
    /// or merge it instead (ACCT-220, CAT-030, SEC-040).
    #[error(
        "{} “{name}” is in use and cannot be deleted{}",
        noun(entity),
        instead(entity)
    )]
    InUse { entity: &'static str, name: String },

    /// The change is allowed, but only after the user confirms it: editing
    /// a reconciled transaction (TXN-050), closing an account with a
    /// non-zero balance (ACCT-210). The message is the question to ask.
    /// Retry with confirmation.
    #[error("{0}")]
    ConfirmationRequired(String),

    /// The database was written by a newer Kansha (§21).
    #[error("database schema version {found} is newer than this Kansha supports ({supported})")]
    SchemaTooNew { found: u32, supported: u32 },

    /// The file is an SQLite database, but not a Kansha one.
    #[error("not a Kansha database: {0}")]
    NotKanshaDatabase(String),

    /// A database constraint (CHECK, UNIQUE, FOREIGN KEY, NOT NULL) rejected
    /// a write. What SQLite said is in the value, not in the message.
    #[error("the book does not allow this change, so nothing was saved; check the values")]
    Constraint(String),

    /// Any other database failure.
    #[error("database error: {0}")]
    Database(String),

    /// The backup passphrase did not unlock the private key (SECU-020).
    #[error("the passphrase is not correct")]
    WrongPassphrase,

    /// Nowhere to put a backup: neither the chosen folder nor Downloads
    /// exists (BAK-030).
    #[error("there is no backup folder and no Downloads folder; choose one in Settings")]
    NoBackupFolder,

    /// A file could not be read or written (backups, key file, config).
    #[error("{0}")]
    Io(String),
}

/// What a person calls a kind of record.
fn noun(entity: &str) -> &str {
    match entity {
        "txn" => "transaction",
        "import_batch" => "import",
        "saved_report" => "saved report",
        "report_folder" => "report folder",
        "spending_card" => "spending card",
        "pending_entry" => "entry",
        other => other,
    }
}

/// What to do with a record in use, instead of deleting it.
fn instead(entity: &str) -> &'static str {
    match entity {
        "account" => {
            "; delete its transactions first, or close it with Close account in its details"
        }
        "category" | "payee" | "tag" => "; hide it, or merge it into another",
        "security" => "; hide it instead",
        _ => "",
    }
}

impl From<rusqlite::Error> for Error {
    fn from(e: rusqlite::Error) -> Self {
        match e {
            rusqlite::Error::SqliteFailure(f, msg)
                if f.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Error::Constraint(msg.unwrap_or_else(|| f.to_string()))
            }
            other => Error::Database(other.to_string()),
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(e: serde_json::Error) -> Self {
        Error::Database(format!("audit JSON: {e}"))
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Io(e.to_string())
    }
}

/// Result alias using [`Error`].
pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    /// What a person reads names things as they do, and holds no word of
    /// the program's own (FA-62).
    #[test]
    fn messages_are_for_a_person() {
        let all = [
            Error::ConfirmationRequired("Delete it anyway?".into()),
            Error::InUse {
                entity: "category",
                name: "Food".into(),
            },
            Error::InUse {
                entity: "txn",
                name: "2026-06-12".into(),
            },
            Error::NotFound {
                entity: "txn",
                id: 63,
            },
            Error::Constraint("UNIQUE constraint failed: payee.name".into()),
        ];
        for e in &all {
            let text = e.to_string();
            for bad in ["confirmation required", "onstraint", "txn", "63"] {
                assert!(!text.contains(bad), "{text}");
            }
        }
        assert_eq!(all[0].to_string(), "Delete it anyway?");
        assert_eq!(
            all[1].to_string(),
            "category “Food” is in use and cannot be deleted; hide it, or merge it into another"
        );
    }
}
