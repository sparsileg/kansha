//! Settings stored in the database (SET-070). Keys and value formats are
//! owned by the settings module (Phase 8); this layer stores strings.
//! Settings are preferences, not financial records, so they are not
//! audited (AUD-010).

use rusqlite::{Connection, OptionalExtension};

use super::Tx;
use crate::categories::CategoryId;
use crate::error::{Error, Result};

/// A setting's value, or `None` if unset.
pub fn get(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM setting WHERE key = ?1")?
        .query_row([key], |r| r.get(0))
        .optional()?)
}

/// Set (insert or replace) a setting.
pub fn set(tx: &Tx<'_>, key: &str, value: &str) -> Result<()> {
    if key.is_empty() {
        return Err(Error::Invalid("setting key is required".into()));
    }
    tx.conn().execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
        [key, value],
    )?;
    Ok(())
}

/// Remove a setting; the default applies again.
pub fn remove(tx: &Tx<'_>, key: &str) -> Result<()> {
    tx.conn()
        .execute("DELETE FROM setting WHERE key = ?1", [key])?;
    Ok(())
}

/// The categories chosen on the Budget card (CARD-090), a JSON list.
pub const CARD_BUDGET_CATEGORIES: &str = "card_budget_categories";

/// The categories last budgeted month by month (BUD-020), a JSON list.
pub const BUDGET_SPIKES: &str = "budget_spikes";

/// The category a new split's first line starts with (REG-050), its ID.
pub const FIRST_SPLIT_CATEGORY: &str = "first_split_category";

/// The list [`BUDGET_SPIKES`] holds.
pub fn budget_spikes(conn: &Connection) -> Result<Vec<CategoryId>> {
    Ok(list(conn, BUDGET_SPIKES)?.unwrap_or_default())
}

/// A stored list; `None` if unset or unreadable.
fn list(conn: &Connection, key: &str) -> Result<Option<Vec<CategoryId>>> {
    Ok(get(conn, key)?.and_then(|v| serde_json::from_str(&v).ok()))
}

/// Store a list as JSON; an empty one is unset.
pub fn put_list(tx: &Tx<'_>, key: &str, list: &[CategoryId]) -> Result<()> {
    if list.is_empty() {
        return remove(tx, key);
    }
    let text = serde_json::to_string(list).map_err(|e| Error::Invalid(e.to_string()))?;
    set(tx, key, &text)
}

/// A category was deleted (`to` = `None`) or merged: the Budget card's
/// chosen ones, the remembered spikes, and the first split line's follow,
/// as spending cards do.
pub(crate) fn replace_category(
    tx: &Tx<'_>,
    from: CategoryId,
    to: Option<CategoryId>,
) -> Result<()> {
    for key in [CARD_BUDGET_CATEGORIES, BUDGET_SPIKES] {
        let Some(mut ids) = list(tx.conn(), key)? else {
            continue;
        };
        if super::spending::swap(&mut ids, from, to) {
            put_list(tx, key, &ids)?;
        }
    }
    if get(tx.conn(), FIRST_SPLIT_CATEGORY)?.is_some_and(|v| v == from.0.to_string()) {
        match to {
            Some(to) => set(tx, FIRST_SPLIT_CATEGORY, &to.0.to_string())?,
            None => remove(tx, FIRST_SPLIT_CATEGORY)?,
        }
    }
    Ok(())
}
