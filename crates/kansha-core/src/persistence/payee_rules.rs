//! Payee renaming rules (MIG-207, #110): the `payee_rule` table. Each
//! change is audited as entity `payee_rule`.

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::Tx;
use super::audit::{self, AuditAction, AuditEntity};
use crate::error::{Error, Result};
use crate::payee_rules::{PayeeRule, PayeeRuleFields};

const COLUMNS: &str = "id, match_kind, pattern, payee_id, created_at";

fn from_row(r: &Row<'_>) -> rusqlite::Result<PayeeRule> {
    Ok(PayeeRule {
        id: r.get(0)?,
        fields: PayeeRuleFields {
            kind: r.get(1)?,
            pattern: r.get(2)?,
            payee: r.get(3)?,
        },
        created_at: r.get(4)?,
    })
}

/// Every rule, oldest first: the order they are tried in.
pub fn list(conn: &Connection) -> Result<Vec<PayeeRule>> {
    let mut stmt = conn.prepare_cached(&format!("SELECT {COLUMNS} FROM payee_rule ORDER BY id"))?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One rule by id.
pub fn get(conn: &Connection, id: i64) -> Result<PayeeRule> {
    conn.prepare_cached(&format!("SELECT {COLUMNS} FROM payee_rule WHERE id = ?1"))?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound {
            entity: "payee_rule",
            id,
        })
}

/// The pattern trimmed, refused when empty or used by another rule of
/// the same kind (in any case).
fn clean(conn: &Connection, f: &PayeeRuleFields, except: Option<i64>) -> Result<PayeeRuleFields> {
    let pattern = f.pattern.trim();
    if pattern.is_empty() {
        return Err(Error::Invalid(
            "a rule needs the bank text to look for".into(),
        ));
    }
    let clash = conn
        .prepare_cached(
            "SELECT 1 FROM payee_rule
             WHERE match_kind = ?1 AND pattern = ?2 COLLATE NOCASE AND id IS NOT ?3",
        )?
        .exists(params![f.kind, pattern, except])?;
    if clash {
        return Err(Error::Invalid(format!(
            "a rule for {pattern:?} already exists; change that one"
        )));
    }
    Ok(PayeeRuleFields {
        kind: f.kind,
        pattern: pattern.to_string(),
        payee: f.payee,
    })
}

/// Add a rule; it is tried after the rules before it.
pub fn insert(tx: &Tx<'_>, f: &PayeeRuleFields) -> Result<PayeeRule> {
    let f = clean(tx.conn(), f, None)?;
    tx.conn().execute(
        "INSERT INTO payee_rule (match_kind, pattern, payee_id, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![f.kind, f.pattern, f.payee, tx.now()],
    )?;
    let rule = get(tx.conn(), tx.conn().last_insert_rowid())?;
    audit::record::<(), _>(
        tx,
        AuditEntity::PayeeRule,
        rule.id,
        AuditAction::Create,
        None,
        Some(&rule),
    )?;
    Ok(rule)
}

/// Change a rule; it keeps its place in the order.
pub fn update(tx: &Tx<'_>, id: i64, f: &PayeeRuleFields) -> Result<PayeeRule> {
    let before = get(tx.conn(), id)?;
    let f = clean(tx.conn(), f, Some(id))?;
    tx.conn().execute(
        "UPDATE payee_rule SET match_kind = ?2, pattern = ?3, payee_id = ?4 WHERE id = ?1",
        params![id, f.kind, f.pattern, f.payee],
    )?;
    let after = get(tx.conn(), id)?;
    audit::record(
        tx,
        AuditEntity::PayeeRule,
        id,
        AuditAction::Update,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}

/// Remove a rule. Rows it renamed keep their payee.
pub fn delete(tx: &Tx<'_>, id: i64) -> Result<()> {
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute("DELETE FROM payee_rule WHERE id = ?1", [id])?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::PayeeRule,
        id,
        AuditAction::Delete,
        Some(&before),
        None,
    )?;
    Ok(())
}

/// Point every rule for `source` at `target` (a payee merge, PAY-030),
/// each audited. Returns how many moved.
pub(super) fn move_payee(
    tx: &Tx<'_>,
    source: crate::categories::PayeeId,
    target: crate::categories::PayeeId,
) -> Result<usize> {
    let moving: Vec<PayeeRule> = list(tx.conn())?
        .into_iter()
        .filter(|r| r.fields.payee == source)
        .collect();
    for r in &moving {
        let mut f = r.fields.clone();
        f.payee = target;
        update(tx, r.id, &f)?;
    }
    Ok(moving.len())
}
