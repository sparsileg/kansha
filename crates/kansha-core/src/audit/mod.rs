//! Audit history for display (AUD-020). Entries are written by the
//! repositories (`persistence::audit`); this module turns their
//! before/after JSON into a field-by-field list of what changed, so the UI
//! shows changes without parsing JSON or comparing values itself. The
//! stored entry holds IDs; [`history`] gives the names they have now.

use rusqlite::Connection;
use serde::Serialize;
use serde_json::Value;

use crate::accounts::AccountId;
use crate::categories::{CategoryId, PayeeId, TagId};
use crate::date::Timestamp;
use crate::error::{Error, Result};
use crate::invest::InvAction;
pub use crate::persistence::audit::{AuditAction, AuditEntity, AuditRecord};
use crate::persistence::{accounts, categories, payees, securities, tags};
use crate::securities::SecurityId;

/// One field that differs between the before and after snapshots. From
/// [`describe`], `path` is where it is in the snapshot, like
/// `postings[1].amount`; from [`history`], what the field is called.
/// `None` means the field did not exist, or was empty, on that side.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FieldChange {
    pub path: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// An audit entry with its changes spelled out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AuditEntry {
    pub id: i64,
    pub at: Timestamp,
    pub action: AuditAction,
    /// `ui`, `import`, `scheduler`, or `system`.
    pub origin: String,
    pub import_batch_id: Option<i64>,
    /// A create lists every field (`before` empty); a delete lists every
    /// field (`after` empty); anything else lists only differing fields.
    pub changes: Vec<FieldChange>,
}

/// History of one record, oldest first, with fields and records named as
/// a person knows them (AUD-020).
pub fn history(conn: &Connection, entity: AuditEntity, entity_id: i64) -> Result<Vec<AuditEntry>> {
    crate::persistence::audit::history(conn, entity, entity_id)?
        .iter()
        .map(|r| {
            let mut e = describe(r)?;
            let mut changes = Vec::with_capacity(e.changes.len());
            for c in e.changes {
                changes.extend(named(conn, c)?);
            }
            e.changes = changes;
            Ok(e)
        })
        .collect()
}

/// A change in words: the field's name, and names for the IDs. `None`
/// for one that only numbers the program's own rows.
fn named(conn: &Connection, c: FieldChange) -> Result<Option<FieldChange>> {
    let (mut line, mut words) = (None, Vec::new());
    let mut parts = c.path.split('.').peekable();
    while let Some(part) = parts.next() {
        let (name, index) = match part.split_once('[') {
            Some((n, i)) => (n, i.trim_end_matches(']').parse::<usize>().ok()),
            None => (part, None),
        };
        match (name, index) {
            // The first line is the account whose register it is in.
            ("postings", Some(i)) => line = (i > 0).then_some(i),
            ("tags", _) => words.push("tag".to_string()),
            (n, Some(i)) => words.push(format!("{} {}", n.trim_end_matches('s'), i + 1)),
            (n, None) => words.push(field_name(n, parts.peek().is_none()).to_string()),
        }
    }
    let field = c.path.rsplit('.').next().unwrap_or("");
    let field = field.split('[').next().unwrap_or("");
    if matches!(
        field,
        "id" | "line_no" | "created_at" | "batch" | "schedule" | "lot" | "source_lot"
    ) || field.ends_with("_txn")
        || field.ends_with("_id")
    {
        return Ok(None);
    }
    // A line is to an account or a category; a Move or a new category
    // stays with its kind.
    if field == "target" {
        let kind = |k: &str| {
            [&c.before, &c.after]
                .into_iter()
                .flatten()
                .all(|v| v.starts_with(k))
        };
        if kind("account ") {
            words = vec!["account".into()];
        } else if kind("category ") {
            words = vec!["category".into()];
        }
    }
    let value = |v: Option<String>| match v.filter(|v| v != "null" && !v.is_empty()) {
        Some(v) => value_name(conn, field, v).map(Some),
        None => Ok(None),
    };
    let (before, after) = (value(c.before)?, value(c.after)?);
    if before.is_none() && after.is_none() {
        return Ok(None);
    }
    words.retain(|w| !w.is_empty());
    let mut path = words.join(" ");
    if let Some(n) = line {
        path = format!("{path}, line {n}");
    }
    if let Some(first) = path.get(..1) {
        path = format!("{}{}", first.to_uppercase(), &path[1..]);
    }
    Ok(Some(FieldChange {
        path,
        before,
        after,
    }))
}

/// A field as the dialogs name it, else its own name in words.
fn field_name(field: &str, last: bool) -> std::borrow::Cow<'_, str> {
    match field {
        "check_num" => "check number".into(),
        "target" => "account or category".into(),
        "to_account" => "other account".into(),
        "linked_cash_account" => "linked cash account".into(),
        "source" if !last => "entered by".into(),
        "kind" => "".into(),
        "group" => "group".into(),
        "account_type" => "type".into(),
        "tax_line_out" => "tax line, transfers out".into(),
        "tax_line_in" => "tax line, transfers in".into(),
        "home_url" => "web address".into(),
        "contact_phone" => "phone".into(),
        other => other.replace('_', " ").into(),
    }
}

/// The name of what an ID stands for now; the number and "(deleted)" for
/// one that is gone. Other values as they are, codes in words.
fn value_name(conn: &Connection, field: &str, v: String) -> Result<String> {
    let id = |s: &str| s.parse::<i64>().ok();
    let or_gone = |found: Result<String>, what: &str, n: i64| match found {
        Err(Error::NotFound { .. }) => Ok(format!("{what} {n} (deleted)")),
        other => other,
    };
    let account = |n| {
        let found = accounts::get(conn, AccountId(n)).map(|a| a.fields.name);
        or_gone(found, "account", n)
    };
    let category = |n| or_gone(category_path(conn, CategoryId(n)), "category", n);
    match (field, id(&v)) {
        ("account" | "to_account" | "linked_cash_account" | "linked_liability", Some(n)) => {
            account(n)
        }
        ("category" | "parent" | "default_category", Some(n)) => category(n),
        ("payee", Some(n)) => or_gone(
            payees::get(conn, PayeeId(n)).map(|p| p.fields.name),
            "payee",
            n,
        ),
        ("tags" | "tag", Some(n)) => {
            or_gone(tags::get(conn, TagId(n)).map(|t| t.fields.name), "tag", n)
        }
        ("security", Some(n)) => {
            let found = securities::get(conn, SecurityId(n)).map(|s| s.label().to_string());
            or_gone(found, "security", n)
        }
        ("tax_line_in" | "tax_line_out", Some(n)) => {
            Ok(crate::persistence::reports::tax_lines(conn)?
                .into_iter()
                .find(|t| t.id.0 == n)
                .map_or(v, |t| format!("{}: {}", t.form, t.line)))
        }
        ("target", _) => match v.split_once(' ').map(|(k, n)| (k, id(n))) {
            Some(("account", Some(n))) => account(n),
            Some(("category", Some(n))) => category(n),
            _ => Ok(v),
        },
        ("action", _) => Ok(v
            .parse::<InvAction>()
            .map_or(v.clone(), |a| a.label().to_string())),
        (
            "kind" | "status" | "cleared" | "account_type" | "group" | "tax_treatment" | "term"
            | "lot_method" | "default_lot_method" | "cash_mode" | "mmf_mode" | "subtype",
            _,
        ) => Ok(v.replace('_', " ")),
        _ => Ok(v),
    }
}

/// `Food:Groceries`, as the register shows a category.
fn category_path(conn: &Connection, id: CategoryId) -> Result<String> {
    let mut names = Vec::new();
    let mut at = Some(id);
    while let Some(id) = at {
        let c = categories::get(conn, id)?;
        names.push(c.fields.name);
        at = c.fields.parent;
    }
    names.reverse();
    Ok(names.join(":"))
}

/// Spell out what one entry changed.
pub fn describe(record: &AuditRecord) -> Result<AuditEntry> {
    let before = flatten_json(record.before_json.as_deref())?;
    let after = flatten_json(record.after_json.as_deref())?;
    let mut changes = Vec::new();
    for (path, b) in &before {
        let a = after.iter().find(|(p, _)| p == path).map(|(_, v)| v);
        if a != Some(b) {
            changes.push(FieldChange {
                path: path.clone(),
                before: Some(b.clone()),
                after: a.cloned(),
            });
        }
    }
    for (path, a) in &after {
        if !before.iter().any(|(p, _)| p == path) {
            changes.push(FieldChange {
                path: path.clone(),
                before: None,
                after: Some(a.clone()),
            });
        }
    }
    // A create or delete reports every field, changed by definition.
    Ok(AuditEntry {
        id: record.id,
        at: record.at,
        action: record.action,
        origin: record.origin.clone(),
        import_batch_id: record.import_batch_id,
        changes,
    })
}

/// (path, text) leaves of a JSON document, in document order.
fn flatten_json(json: Option<&str>) -> Result<Vec<(String, String)>> {
    let mut out = Vec::new();
    if let Some(text) = json {
        let value: Value = serde_json::from_str(text)?;
        walk(&value, String::new(), &mut out);
    }
    Ok(out)
}

fn walk(value: &Value, path: String, out: &mut Vec<(String, String)>) {
    match value {
        // What a posting is to: its kind and ID are one value.
        Value::Object(map) if path.ends_with("target") && map.contains_key("kind") => {
            let text = |k: &str| match map.get(k) {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.to_string(),
                None => String::new(),
            };
            out.push((path, format!("{} {}", text("kind"), text("id"))));
        }
        Value::Object(map) => {
            for (k, v) in map {
                let child = if path.is_empty() {
                    k.clone()
                } else {
                    format!("{path}.{k}")
                };
                walk(v, child, out);
            }
        }
        Value::Array(items) => {
            for (i, v) in items.iter().enumerate() {
                walk(v, format!("{path}[{i}]"), out);
            }
        }
        Value::String(s) => out.push((path, s.clone())),
        other => out.push((path, other.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(action: AuditAction, before: Option<&str>, after: Option<&str>) -> AuditRecord {
        AuditRecord {
            id: 1,
            at: "2026-06-30T12:00:00Z".parse().unwrap(),
            entity: AuditEntity::Txn,
            entity_id: 7,
            action,
            before_json: before.map(str::to_string),
            after_json: after.map(str::to_string),
            origin: "ui".into(),
            import_batch_id: None,
        }
    }

    fn change(path: &str, before: Option<&str>, after: Option<&str>) -> FieldChange {
        FieldChange {
            path: path.into(),
            before: before.map(str::to_string),
            after: after.map(str::to_string),
        }
    }

    #[test]
    fn update_lists_only_differing_fields_with_nested_paths() {
        let e = describe(&record(
            AuditAction::Update,
            Some(r#"{"memo":"a","postings":[{"amount":"-1.00"},{"amount":"1.00"}],"n":1}"#),
            Some(r#"{"memo":"b","postings":[{"amount":"-2.00"},{"amount":"1.00"}],"n":1}"#),
        ))
        .unwrap();
        assert_eq!(
            e.changes,
            vec![
                change("memo", Some("a"), Some("b")),
                change("postings[0].amount", Some("-1.00"), Some("-2.00")),
            ]
        );
    }

    #[test]
    fn create_and_delete_list_every_field_and_arrays_can_grow() {
        let e = describe(&record(
            AuditAction::Create,
            None,
            Some(r#"{"a":"x","b":null}"#),
        ))
        .unwrap();
        assert_eq!(
            e.changes,
            vec![
                change("a", None, Some("x")),
                change("b", None, Some("null"))
            ]
        );
        let e = describe(&record(AuditAction::Delete, Some(r#"{"a":"x"}"#), None)).unwrap();
        assert_eq!(e.changes, vec![change("a", Some("x"), None)]);
        let e = describe(&record(
            AuditAction::Update,
            Some(r#"{"l":["a"]}"#),
            Some(r#"{"l":["a","b"]}"#),
        ))
        .unwrap();
        assert_eq!(e.changes, vec![change("l[1]", None, Some("b"))]);
    }
}
