//! Whether a book's schema is the one Kansha makes (INT-030): its
//! tables, indexes, views, and triggers against those of a fresh book of
//! the same version. A trigger or view added or changed from outside can
//! alter figures while every check on the rows still passes.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use rusqlite::Connection;

use super::{Db, migrate};
use crate::date::{Date, FixedClock};
use crate::error::Result;
use crate::integrity::{Check, Issue};

/// `(kind, name)` → (the table it is on, its SQL as compared).
type Objects = BTreeMap<(String, String), (String, String)>;

/// Every difference, named.
pub(super) fn differences(conn: &Connection) -> Result<Vec<Issue>> {
    let version = migrate::current_version(conn)?;
    let expected = expected(version)?;
    let found = objects(conn)?;
    let mut issues = Vec::new();
    let mut add = |table: &str, detail: String| {
        issues.push(Issue {
            check: Check::Schema,
            table: table.to_string(),
            id: None,
            detail,
        });
    };
    for ((kind, name), (table, sql)) in &expected {
        match found.get(&(kind.clone(), name.clone())) {
            None => add(table, format!("the {kind} {name} is missing")),
            Some((_, other)) if other != sql => add(
                table,
                format!("the {kind} {name} is not as Kansha makes it"),
            ),
            Some(_) => {}
        }
    }
    for ((kind, name), (table, _)) in &found {
        if !expected.contains_key(&(kind.clone(), name.clone())) {
            add(table, format!("the {kind} {name} was not made by Kansha"));
        }
    }
    // A book that lacks the column fails the comparison above already.
    if found
        .get(&("table".into(), "schema_version".into()))
        .is_some_and(|(_, sql)| sql.contains("fingerprint"))
    {
        for m in migrate::changed(conn, version)? {
            add(
                "schema_version",
                format!(
                    "migration {} ({}) was changed after it was applied to this book",
                    m.version, m.description
                ),
            );
        }
    }
    Ok(issues)
}

/// The schema of a fresh book at `version`; this build's own is made once.
fn expected(version: u32) -> Result<Objects> {
    static LATEST: OnceLock<Objects> = OnceLock::new();
    if version == migrate::LATEST_VERSION
        && let Some(o) = LATEST.get()
    {
        return Ok(o.clone());
    }
    // Only the migrations' record dates come from it.
    let clock = FixedClock::new(Date::from_ymd(2000, 1, 1)?);
    let fresh = objects(Db::open_in_memory_at(&clock, version)?.conn())?;
    if version == migrate::LATEST_VERSION {
        return Ok(LATEST.get_or_init(|| fresh).clone());
    }
    Ok(fresh)
}

/// SQLite's own objects (its statistics, automatic indexes) are left out.
fn objects(conn: &Connection) -> Result<Objects> {
    let mut stmt = conn.prepare(
        "SELECT type, name, tbl_name, ifnull(sql, '') FROM sqlite_schema
         WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
    )?;
    let rows = stmt.query_map([], |r| {
        let sql: String = r.get(3)?;
        Ok(((r.get(0)?, r.get(1)?), (r.get(2)?, plain(&sql))))
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The SQL without comments, spacing, and the quotes round names, which
/// can differ between two ways to the same schema. Text in single quotes
/// is kept as it is.
fn plain(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len());
    let mut chars = sql.chars().peekable();
    let mut gap = false;
    while let Some(c) = chars.next() {
        match c {
            '-' if chars.peek() == Some(&'-') => {
                for c in chars.by_ref() {
                    if c == '\n' {
                        break;
                    }
                }
                gap = true;
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut star = false;
                for c in chars.by_ref() {
                    if star && c == '/' {
                        break;
                    }
                    star = c == '*';
                }
                gap = true;
            }
            c if c.is_whitespace() => gap = true,
            '"' => {}
            c => {
                // A space only where it keeps two words apart.
                let word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'';
                if gap && word(c) && out.chars().next_back().is_some_and(word) {
                    out.push(' ');
                }
                gap = false;
                out.push(c);
                if c == '\'' {
                    for c in chars.by_ref() {
                        out.push(c);
                        if c == '\'' {
                            break;
                        }
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spacing_comments_and_quoted_names_do_not_count() {
        assert_eq!(
            plain(
                "CREATE TABLE \"t\" (\n  a TEXT, -- why\n  b TEXT /* x */ CHECK (b <> ' -- ')\n)"
            ),
            plain("CREATE TABLE t (a TEXT, b TEXT CHECK(b <> ' -- '))"),
        );
        assert_ne!(plain("SELECT ' a'"), plain("SELECT 'a'"));
        assert_ne!(plain("SELECT a b"), plain("SELECT ab"));
    }
}
