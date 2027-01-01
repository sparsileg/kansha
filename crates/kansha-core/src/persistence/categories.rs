//! Category repository (CAT-010 … CAT-060).

use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use super::Tx;
use super::accounts::in_use_or;
use super::audit::{self, AuditAction, AuditEntity};
use super::{ledger, reports};
use crate::categories::{
    Category, CategoryFields, CategoryId, CategoryKind, MergeRecord, Merged, SystemCategory, Usage,
};
use crate::error::{Error, Result};
use crate::reports::FilterList;

const COLUMNS: &str =
    "id, parent_id, kind, name, system_key, tax_related, tax_line_id, hidden, created_at";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Category> {
    Ok(Category {
        id: r.get("id")?,
        fields: CategoryFields {
            parent: r.get("parent_id")?,
            kind: r.get("kind")?,
            name: r.get("name")?,
            tax_related: r.get("tax_related")?,
            tax_line: r.get("tax_line_id")?,
            hidden: r.get("hidden")?,
        },
        system: r.get("system_key")?,
        created_at: r.get("created_at")?,
    })
}

/// Checks that need other rows: the parent exists, has the same kind, and
/// (for a move) is not the category itself or one of its descendants.
fn validate(conn: &Connection, id: Option<CategoryId>, f: &CategoryFields) -> Result<()> {
    use crate::categories::CategoryKind as K;
    if f.name.trim().is_empty() {
        return Err(Error::Invalid("category name is required".into()));
    }
    // ':' separates the levels of a category path (`Food:Dining`).
    if f.name.contains(':') {
        return Err(Error::Invalid(
            "a category name cannot contain ':'; use Parent to make a subcategory".into(),
        ));
    }
    if f.kind == K::Equity {
        return Err(Error::Invalid("equity categories are built in".into()));
    }
    if let Some(other) = child_named(conn, f.parent, f.name.trim())?
        && Some(other.id) != id
    {
        return Err(name_taken(conn, &other)?);
    }
    let Some(parent_id) = f.parent else {
        return Ok(());
    };
    let parent = get(conn, parent_id)?;
    if parent.fields.kind != f.kind {
        return Err(Error::Invalid(format!(
            "a {} category cannot be under the {} category {:?}",
            f.kind, parent.fields.kind, parent.fields.name
        )));
    }
    if let Some(id) = id {
        // Walk up from the new parent; reaching `id` means a cycle.
        let mut cursor = Some(parent_id);
        while let Some(c) = cursor {
            if c == id {
                return Err(Error::Invalid(
                    "a category cannot be moved under itself or its subcategories".into(),
                ));
            }
            cursor = get(conn, c)?.fields.parent;
        }
    }
    Ok(())
}

/// Sibling names are unique whatever their kind, and the one in the way
/// may be hidden, so the message says where and what it is.
fn name_taken(conn: &Connection, other: &Category) -> Result<Error> {
    let f = &other.fields;
    let place = match f.parent {
        Some(p) => format!("under {:?}", get(conn, p)?.fields.name),
        None => "at the top level".into(),
    };
    let built_in = other.system.map_or("", |_| ", built-in");
    let hidden = if f.hidden { ", hidden" } else { "" };
    Ok(Error::Invalid(format!(
        "{:?} already exists {place} ({}{built_in}{hidden})",
        f.name, f.kind
    )))
}

/// Create a category.
pub fn insert(tx: &Tx<'_>, f: &CategoryFields) -> Result<Category> {
    validate(tx.conn(), None, f)?;
    tx.conn().execute(
        "INSERT INTO category (parent_id, kind, name, tax_related, tax_line_id, hidden, created_at)
         VALUES (:parent, :kind, :name, :tax, :tax_line, :hidden, :created_at)",
        named_params! {
            ":parent": f.parent,
            ":kind": f.kind,
            ":name": f.name.trim(),
            ":tax": f.tax_related,
            ":tax_line": f.tax_line,
            ":hidden": f.hidden,
            ":created_at": tx.now(),
        },
    )?;
    let category = get(tx.conn(), CategoryId(tx.conn().last_insert_rowid()))?;
    audit::record::<(), _>(
        tx,
        AuditEntity::Category,
        category.id.0,
        AuditAction::Create,
        None,
        Some(&category),
    )?;
    Ok(category)
}

/// The category at a `Parent:Child` path, creating any missing level.
/// Names match ignoring case, as sibling names are unique that way. A new
/// level under an existing parent takes the parent's kind (a child must
/// match it); a new top-level category takes `kind`. Only the levels that
/// were missing are created and audited.
pub fn create_path(tx: &Tx<'_>, path: &str, kind: CategoryKind) -> Result<Category> {
    let mut current: Option<Category> = None;
    for name in path.split(':').map(str::trim) {
        if name.is_empty() {
            return Err(Error::Invalid("category name is required".into()));
        }
        let parent = current.as_ref().map(|c| c.id);
        let next = match child_named(tx.conn(), parent, name)? {
            Some(existing) => existing,
            None => {
                let mut fields =
                    CategoryFields::new(name, current.as_ref().map_or(kind, |p| p.fields.kind));
                fields.parent = parent;
                insert(tx, &fields)?
            }
        };
        current = Some(next);
    }
    current.ok_or_else(|| Error::Invalid("category name is required".into()))
}

fn child_named(
    conn: &Connection,
    parent: Option<CategoryId>,
    name: &str,
) -> Result<Option<Category>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM category WHERE parent_id IS ?1 AND name = ?2 COLLATE NOCASE"
    );
    Ok(conn
        .prepare_cached(&sql)?
        .query_row(params![parent, name], from_row)
        .optional()?)
}

/// One category by ID.
pub fn get(conn: &Connection, id: CategoryId) -> Result<Category> {
    let sql = format!("SELECT {COLUMNS} FROM category WHERE id = ?1");
    conn.prepare_cached(&sql)?
        .query_row([id], from_row)
        .optional()?
        .ok_or(Error::NotFound {
            entity: "category",
            id: id.0,
        })
}

/// A built-in category (CAT-060).
pub fn system(conn: &Connection, which: SystemCategory) -> Result<Category> {
    let sql = format!("SELECT {COLUMNS} FROM category WHERE system_key = ?1");
    conn.prepare_cached(&sql)?
        .query_row([which], from_row)
        .optional()?
        .ok_or_else(|| Error::Database(format!("built-in category {which} is missing")))
}

/// All categories, parents before children, siblings by name.
pub fn list(conn: &Connection) -> Result<Vec<Category>> {
    let sql = format!(
        "WITH RECURSIVE tree (id, path) AS (
             SELECT id, name FROM category WHERE parent_id IS NULL
             UNION ALL
             SELECT c.id, tree.path || char(31) || c.name
             FROM category c JOIN tree ON c.parent_id = tree.id
         )
         SELECT {cols} FROM category JOIN tree USING (id)
         ORDER BY kind, tree.path COLLATE NOCASE",
        cols = COLUMNS
            .split(", ")
            .map(|c| format!("category.{c}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Replace a category's editable fields: rename, move (re-parent), change
/// flags, hide (CAT-020, CAT-030, CAT-040). Built-in categories may only
/// change flags and visibility.
pub fn update(tx: &Tx<'_>, id: CategoryId, f: &CategoryFields) -> Result<Category> {
    let before = get(tx.conn(), id)?;
    if before.system.is_some() {
        let b = &before.fields;
        if f.name.trim() != b.name || f.parent != b.parent || f.kind != b.kind {
            return Err(Error::Invalid(format!(
                "built-in category {:?} cannot be renamed, moved, or change kind",
                b.name
            )));
        }
    } else {
        validate(tx.conn(), Some(id), f)?;
        if f.kind != before.fields.kind {
            return Err(Error::Invalid("a category's kind cannot change".into()));
        }
    }
    tx.conn().execute(
        "UPDATE category SET parent_id = :parent, name = :name, tax_related = :tax,
             tax_line_id = :tax_line, hidden = :hidden
         WHERE id = :id",
        named_params! {
            ":id": id,
            ":parent": f.parent,
            ":name": f.name.trim(),
            ":tax": f.tax_related,
            ":tax_line": f.tax_line,
            ":hidden": f.hidden,
        },
    )?;
    let after = get(tx.conn(), id)?;
    if after != before {
        audit::record(
            tx,
            AuditEntity::Category,
            id.0,
            AuditAction::Update,
            Some(&before),
            Some(&after),
        )?;
    }
    Ok(after)
}

/// Each category's own uses (CAT-030): transactions with a line in it,
/// once each however many lines, schedules with a line in it, and loans
/// whose interest or other costs go to it. A subcategory's uses aren't
/// added to its parent's. Categories nothing uses are left out.
pub fn usage(conn: &Connection) -> Result<Vec<Usage>> {
    super::payees::usage_counts(
        conn,
        "SELECT id, SUM(n) FROM (
             SELECT category_id AS id, COUNT(DISTINCT txn_id) AS n FROM posting
              WHERE category_id IS NOT NULL GROUP BY category_id
             UNION ALL
             SELECT category_id, COUNT(DISTINCT schedule_id) FROM schedule_line
              WHERE category_id IS NOT NULL GROUP BY category_id
             UNION ALL
             SELECT category_id, COUNT(DISTINCT loan_id) FROM (
                 SELECT interest_category_id AS category_id, account_id AS loan_id FROM loan
                 UNION
                 SELECT category_id, loan_id FROM loan_other)
              GROUP BY category_id)
         GROUP BY id ORDER BY id",
    )
}

/// Delete an unused category (CAT-030). One with subcategories, postings,
/// schedule lines, or payee defaults is `InUse`; hide it instead.
pub fn delete(tx: &Tx<'_>, id: CategoryId) -> Result<()> {
    let before = get(tx.conn(), id)?;
    if before.system.is_some() {
        return Err(Error::Invalid(format!(
            "the built-in category “{}” cannot be deleted",
            before.fields.name
        )));
    }
    // A payee's memorized default doesn't keep a category alive.
    super::payees::forget_default(tx, Some(id), None)?;
    // Nor does a budget: its amounts go with it (BUD-080).
    super::budgets::category_deleted(tx, id)?;
    tx.conn()
        .execute("DELETE FROM category WHERE id = ?1", [id])
        .map_err(|e| in_use_or(e.into(), "category", &before.fields.name))?;
    reports::saved_replace_id(tx, FilterList::Categories, id.0, None)?;
    super::spending::replace_id(tx, FilterList::Categories, id.0, None)?;
    super::settings::replace_category(tx, id, None)?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::Category,
        id.0,
        AuditAction::Delete,
        Some(&before),
        None,
    )?;
    Ok(())
}

/// Merge `source` into `target` (CAT-020): postings, schedule lines, payee
/// defaults, subcategories, spending cards, and saved report filters move to `target`;
/// `source` is deleted. Both must have the same kind; a built-in category
/// can't be the source; `target` can't be inside `source`'s subtree.
pub fn merge(tx: &Tx<'_>, source: CategoryId, target: CategoryId) -> Result<Merged> {
    let conn = tx.conn();
    if source == target {
        return Err(Error::Invalid(
            "a category cannot be merged into itself".into(),
        ));
    }
    let src = get(conn, source)?;
    let dst = get(conn, target)?;
    if src.system.is_some() {
        return Err(Error::Invalid(format!(
            "built-in category {:?} cannot be merged into another",
            src.fields.name
        )));
    }
    if src.fields.kind != dst.fields.kind {
        return Err(Error::Invalid(format!(
            "cannot merge {} category {:?} into {} category {:?}",
            src.fields.kind, src.fields.name, dst.fields.kind, dst.fields.name
        )));
    }
    let mut cursor = dst.fields.parent;
    while let Some(c) = cursor {
        if c == source {
            return Err(Error::Invalid(
                "a category cannot be merged into one of its subcategories".into(),
            ));
        }
        cursor = get(conn, c)?.fields.parent;
    }
    let clash: Option<String> = conn
        .prepare_cached(
            "SELECT a.name FROM category a JOIN category b
                 ON b.parent_id = ?2 AND b.name = a.name COLLATE NOCASE
             WHERE a.parent_id = ?1 ORDER BY a.name LIMIT 1",
        )?
        .query_row([source, target], |r| r.get(0))
        .optional()?;
    if let Some(name) = clash {
        return Err(Error::Invalid(format!(
            "both categories have a subcategory named {name:?}; merge those first"
        )));
    }

    // Which records move, before they do.
    let ids = |sql: &str| audit::ids(conn, sql, source.0);
    let mut record = MergeRecord {
        subcategory_ids: ids("SELECT id FROM category WHERE parent_id = ?1 ORDER BY id")?,
        payee_ids: ids("SELECT id FROM payee WHERE default_category_id = ?1 ORDER BY id")?,
        schedule_ids: ids(
            "SELECT DISTINCT schedule_id FROM schedule_line WHERE category_id = ?1 ORDER BY 1",
        )?,
        loan_ids: ids("SELECT account_id FROM loan WHERE interest_category_id = ?1
             UNION SELECT loan_id FROM loan_other WHERE category_id = ?1 ORDER BY 1")?,
        ..MergeRecord::default()
    };
    let postings = ledger::audited_merge(
        tx,
        "SELECT DISTINCT txn_id FROM posting WHERE category_id = ?1",
        source.0,
        || {
            Ok(conn.execute(
                "UPDATE posting SET category_id = ?2 WHERE category_id = ?1",
                [source, target],
            )?)
        },
    )?;
    let moved = Merged {
        into: target.0,
        postings,
        // A loan's interest and Other lines count as schedule lines:
        // they become its reminder's (LOAN-060).
        schedule_lines: conn.execute(
            "UPDATE schedule_line SET category_id = ?2 WHERE category_id = ?1",
            [source, target],
        )? + conn.execute(
            "UPDATE loan SET interest_category_id = ?2 WHERE interest_category_id = ?1",
            [source, target],
        )? + conn.execute(
            "UPDATE loan_other SET category_id = ?2 WHERE category_id = ?1",
            [source, target],
        )?,
        payee_defaults: conn.execute(
            "UPDATE payee SET default_category_id = ?2 WHERE default_category_id = ?1",
            [source, target],
        )?,
        subcategories: conn.execute(
            "UPDATE category SET parent_id = ?2 WHERE parent_id = ?1",
            [source, target],
        )?,
        ..Merged::default()
    };
    // Budget amounts add into the target's (BUD-080).
    super::budgets::category_merged(tx, source, target)?;
    record.moved = moved;
    conn.execute("DELETE FROM category WHERE id = ?1", [source])?;
    reports::saved_replace_id(tx, FilterList::Categories, source.0, Some(target.0))?;
    super::spending::replace_id(tx, FilterList::Categories, source.0, Some(target.0))?;
    super::settings::replace_category(tx, source, Some(target))?;
    audit::record(
        tx,
        AuditEntity::Category,
        source.0,
        AuditAction::Merge,
        Some(&src),
        Some(&record),
    )?;
    Ok(record.moved)
}
