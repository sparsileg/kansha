//! Transaction and posting repository (TXN-010 … TXN-070, INT-020).
//!
//! Rules that need other rows (open accounts, reconciled edits) are
//! checked by the `ledger` service before these run. Each write here is
//! one audited change.

use std::collections::HashMap;

use rusqlite::{Connection, OptionalExtension, Row, named_params, params};

use super::Tx;
use super::accounts::in_use_or;
use super::audit::{self, AuditAction, AuditEntity};
use crate::accounts::AccountId;
use crate::categories::TagId;
use crate::date::Date;
use crate::error::{Error, Result};
use crate::invest::{InvAction, SplitRatio};
use crate::ledger::{
    AccountBalance, Cleared, Counterpart, FindPosting, Posting, PostingId, PostingInput,
    RegisterQuery, RegisterRow, RegisterSort, SearchHit, SearchLine, Target, Txn, TxnId, TxnInput,
    TxnSource,
};
use crate::money::{Money, Price, Quantity};
use crate::securities::SecurityId;

// ---------------------------------------------------------------------------
// Reads
// ---------------------------------------------------------------------------

fn source_from_row(r: &Row<'_>) -> rusqlite::Result<TxnSource> {
    let origin: String = r.get("origin")?;
    let batch: Option<i64> = r.get("import_batch_id")?;
    let schedule: Option<i64> = r.get("schedule_id")?;
    Ok(match (origin.as_str(), batch, schedule) {
        ("import", Some(batch), _) => TxnSource::Import { batch },
        ("schedule", _, Some(schedule)) => TxnSource::Schedule { schedule },
        ("reconcile", _, _) => TxnSource::Reconcile,
        ("system", _, _) => TxnSource::System,
        // 'manual', or a combination the schema's CHECKs rule out.
        _ => TxnSource::Manual,
    })
}

/// Whether another live transaction in `account` already uses `check_num`
/// (REG-140). `exclude` is the transaction being edited.
pub fn check_num_in_use(
    conn: &Connection,
    account: AccountId,
    check_num: &str,
    exclude: Option<TxnId>,
) -> Result<bool> {
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (
                 SELECT 1 FROM txn t JOIN posting p ON p.txn_id = t.id
                 WHERE p.account_id = ?1 AND t.check_num = ?2 AND t.status = 'normal'
                   AND (?3 IS NULL OR t.id <> ?3))",
        )?
        .query_row(params![account, check_num, exclude], |r| r.get(0))?)
}

/// Every check number used in `account`, void transactions included
/// (deleted ones are gone), each once.
pub fn check_nums(conn: &Connection, account: AccountId) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT t.check_num FROM txn t JOIN posting p ON p.txn_id = t.id
         WHERE p.account_id = ?1 AND t.check_num <> ''",
    )?;
    let rows = stmt.query_map([account], |r| r.get(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One transaction by ID, or `None`.
pub fn find(conn: &Connection, id: TxnId) -> Result<Option<Txn>> {
    let header = conn
        .prepare_cached(
            "SELECT id, txn_date, payee_id, check_num, memo, notes, status, origin,
                    import_batch_id, schedule_id, created_at
             FROM txn WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok(Txn {
                id: r.get("id")?,
                date: r.get("txn_date")?,
                payee: r.get("payee_id")?,
                check_num: r.get("check_num")?,
                memo: r.get("memo")?,
                notes: r.get("notes")?,
                status: r.get("status")?,
                source: source_from_row(r)?,
                created_at: r.get("created_at")?,
                postings: Vec::new(),
            })
        })
        .optional()?;
    let Some(mut txn) = header else {
        return Ok(None);
    };

    let mut tags: HashMap<i64, Vec<TagId>> = HashMap::new();
    let mut stmt = conn.prepare_cached(
        "SELECT pt.posting_id, pt.tag_id FROM posting_tag pt
         JOIN posting p ON p.id = pt.posting_id
         WHERE p.txn_id = ?1 ORDER BY pt.tag_id",
    )?;
    let rows = stmt.query_map([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, TagId>(1)?)))?;
    for row in rows {
        let (posting, tag) = row?;
        tags.entry(posting).or_default().push(tag);
    }

    let mut stmt = conn.prepare_cached(
        "SELECT id, line_no, account_id, category_id, amount, memo, cleared, reconciliation_id,
                security_id
         FROM posting WHERE txn_id = ?1 ORDER BY line_no",
    )?;
    let rows = stmt.query_map([id], |r| {
        let account: Option<AccountId> = r.get("account_id")?;
        let target = match account {
            Some(a) => Target::Account(a),
            None => Target::Category(r.get("category_id")?),
        };
        let pid: i64 = r.get("id")?;
        Ok(Posting {
            id: PostingId(pid),
            line_no: r.get("line_no")?,
            target,
            amount: r.get("amount")?,
            memo: r.get("memo")?,
            cleared: r.get("cleared")?,
            reconciliation_id: r.get("reconciliation_id")?,
            tags: Vec::new(),
            security: r.get("security_id")?,
        })
    })?;
    for row in rows {
        let mut p = row?;
        p.tags = tags.remove(&p.id.0).unwrap_or_default();
        txn.postings.push(p);
    }
    Ok(Some(txn))
}

/// One transaction by ID.
pub fn get(conn: &Connection, id: TxnId) -> Result<Txn> {
    find(conn, id)?.ok_or(Error::NotFound {
        entity: "txn",
        id: id.0,
    })
}

/// Run a merge's bulk changes (`change`) and record a `Merge` audit entry
/// on each transaction it changed, with its before and after (AUD-020).
/// `affected` selects the IDs of the transactions the merge may touch;
/// its one parameter is `source`.
pub(crate) fn audited_merge<T>(
    tx: &Tx<'_>,
    affected: &str,
    source: i64,
    change: impl FnOnce() -> Result<T>,
) -> Result<T> {
    let ids = tx
        .conn()
        .prepare(affected)?
        .query_map([source], |r| r.get(0).map(TxnId))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let before = ids
        .into_iter()
        .map(|id| get(tx.conn(), id))
        .collect::<Result<Vec<_>>>()?;
    let out = change()?;
    for b in &before {
        let a = get(tx.conn(), b.id)?;
        if a != *b {
            audit::record(
                tx,
                AuditEntity::Txn,
                b.id.0,
                AuditAction::Merge,
                Some(b),
                Some(&a),
            )?;
        }
    }
    Ok(out)
}

/// Does the transaction carry investment detail (`investment_txn`)? Those
/// are changed only through the investments engine (Phase 6).
pub fn is_investment_txn(conn: &Connection, id: TxnId) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT 1 FROM investment_txn WHERE txn_id = ?1")?
        .exists([id])?)
}

/// Σ postings to `account` dated on or before `as_of` (all when `None`);
/// only cleared and reconciled postings when `cleared_only`.
pub fn account_balance(
    conn: &Connection,
    account: AccountId,
    as_of: Option<Date>,
    cleared_only: bool,
) -> Result<Money> {
    Ok(conn
        .prepare_cached(
            "SELECT ifnull(sum(p.amount), 0) FROM posting p JOIN txn t ON t.id = p.txn_id
             WHERE p.account_id = :account
               AND (:as_of IS NULL OR t.txn_date <= :as_of)
               AND (:cleared_only = 0 OR p.cleared <> 'unmarked')",
        )?
        .query_row(
            named_params! {":account": account, ":as_of": as_of, ":cleared_only": cleared_only},
            |r| r.get(0),
        )?)
}

/// `account`'s postings summed by day, oldest first: what
/// [`account_balance`] sums for one date, for summing over many.
pub fn account_by_day(conn: &Connection, account: AccountId) -> Result<Vec<(Date, Money)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.txn_date, sum(p.amount) FROM posting p JOIN txn t ON t.id = p.txn_id
         WHERE p.account_id = ?1
         GROUP BY t.txn_date ORDER BY t.txn_date",
    )?;
    let rows = stmt.query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Date and amount of each posting to `account` (cash only, no holding)
/// dated `from` through `to`: what an import is compared with (#117).
pub fn cash_postings_between(
    conn: &Connection,
    account: AccountId,
    from: Date,
    to: Date,
) -> Result<Vec<(Date, Money)>> {
    let mut stmt = conn.prepare_cached(
        "SELECT t.txn_date, p.amount FROM posting p JOIN txn t ON t.id = p.txn_id
         WHERE p.account_id = ?1 AND p.security_id IS NULL
           AND t.txn_date BETWEEN ?2 AND ?3",
    )?;
    let rows = stmt.query_map(rusqlite::params![account, from, to], |r| {
        Ok((r.get(0)?, r.get(1)?))
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Σ postings to `category` dated on or before `as_of`.
pub fn category_total(
    conn: &Connection,
    category: crate::categories::CategoryId,
    as_of: Option<Date>,
) -> Result<Money> {
    Ok(conn
        .prepare_cached(
            "SELECT ifnull(sum(p.amount), 0) FROM posting p JOIN txn t ON t.id = p.txn_id
             WHERE p.category_id = :category AND (:as_of IS NULL OR t.txn_date <= :as_of)",
        )?
        .query_row(
            named_params! {":category": category, ":as_of": as_of},
            |r| r.get(0),
        )?)
}

/// Latest transaction date with a posting to `account`.
pub fn last_posting_date(conn: &Connection, account: AccountId) -> Result<Option<Date>> {
    Ok(conn
        .prepare_cached(
            "SELECT max(t.txn_date) FROM posting p JOIN txn t ON t.id = p.txn_id
             WHERE p.account_id = ?1",
        )?
        .query_row([account], |r| r.get(0))?)
}

/// Rows and matching count for a register query (REG-020, REG-040).
///
/// `base` numbers every posting to the account with a running balance in
/// date order; `shaped` adds the display columns; the filters, sort, and
/// paging apply last, so the balance never depends on them.
pub fn register_query(
    conn: &Connection,
    q: &RegisterQuery,
    today: Date,
) -> Result<(Vec<RegisterRow>, i64)> {
    let ctes = "WITH RECURSIVE
        cat_path (id, path) AS (
            SELECT id, name FROM category WHERE parent_id IS NULL
            UNION ALL
            SELECT c.id, cp.path || ':' || c.name FROM category c JOIN cat_path cp ON c.parent_id = cp.id
        ),
        sub (id) AS (
            SELECT id FROM category WHERE id = :category
            UNION ALL
            SELECT c.id FROM category c JOIN sub ON c.parent_id = sub.id
        ),
        base AS (
            SELECT t.id AS txn_id, t.txn_date, t.check_num, t.payee_id, t.memo, t.notes, t.status,
                   p.id AS posting_id, p.amount, p.cleared,
                   sum(p.amount) OVER (ORDER BY t.txn_date, t.id, p.id) AS balance
            FROM posting p JOIN txn t ON t.id = p.txn_id
            WHERE p.account_id = :account
        ),
        oc AS (
            SELECT txn_id, count(*) AS n FROM posting
            WHERE txn_id IN (SELECT txn_id FROM base) GROUP BY txn_id
        ),
        shaped AS (
            SELECT b.*, ifnull(py.name, '') AS payee_name, oc.n - 1 AS others,
                   o.account_id AS other_account, o.category_id AS other_category,
                   CASE oc.n - 1
                       WHEN 0 THEN ''
                       WHEN 1 THEN CASE WHEN o.account_id IS NOT NULL THEN '[' || oa.name || ']'
                                        ELSE cp.path END
                       ELSE '--Split--'
                   END AS category
            FROM base b
            LEFT JOIN payee py ON py.id = b.payee_id
            JOIN oc ON oc.txn_id = b.txn_id
            LEFT JOIN posting o ON o.id = (
                SELECT x.id FROM posting x
                WHERE x.txn_id = b.txn_id AND x.id <> b.posting_id
                ORDER BY x.line_no LIMIT 1)
            LEFT JOIN account oa ON oa.id = o.account_id
            LEFT JOIN cat_path cp ON cp.id = o.category_id
        )";
    let filter = "WHERE (:from IS NULL OR s.txn_date >= :from)
          AND (:to IS NULL OR s.txn_date <= :to)
          AND (:payee IS NULL OR s.payee_id = :payee)
          AND (:cleared IS NULL OR s.cleared = :cleared)
          AND (:category IS NULL OR EXISTS (
                SELECT 1 FROM posting o
                WHERE o.txn_id = s.txn_id AND o.category_id IN (SELECT id FROM sub)))
          AND (:tag IS NULL OR EXISTS (
                SELECT 1 FROM posting o JOIN posting_tag pt ON pt.posting_id = o.id
                WHERE o.txn_id = s.txn_id AND pt.tag_id = :tag))
          AND (:text IS NULL
               OR instr(lower(s.payee_name || char(31) || s.memo || char(31) || s.notes
                              || char(31) || s.check_num || char(31) || s.category),
                        lower(:text)) > 0
               OR EXISTS (SELECT 1 FROM posting o
                          LEFT JOIN cat_path cp ON cp.id = o.category_id
                          WHERE o.txn_id = s.txn_id
                            AND (instr(lower(o.memo), lower(:text)) > 0
                                 OR instr(lower(ifnull(cp.path, '')), lower(:text)) > 0)))";
    let dir = if q.descending { "DESC" } else { "ASC" };
    let order = match q.sort {
        RegisterSort::Date => format!("s.txn_date {dir}, s.txn_id {dir}, s.posting_id {dir}"),
        RegisterSort::CheckNum => {
            format!(
                "length(s.check_num) {dir}, s.check_num {dir}, s.txn_date, s.txn_id, s.posting_id"
            )
        }
        RegisterSort::Payee => {
            format!("s.payee_name COLLATE NOCASE {dir}, s.txn_date, s.txn_id, s.posting_id")
        }
        RegisterSort::Amount => format!("s.amount {dir}, s.txn_date, s.txn_id, s.posting_id"),
        RegisterSort::Category => {
            format!("s.category COLLATE NOCASE {dir}, s.txn_date, s.txn_id, s.posting_id")
        }
        RegisterSort::Memo => {
            format!("s.memo COLLATE NOCASE {dir}, s.txn_date, s.txn_id, s.posting_id")
        }
        RegisterSort::Cleared => format!("s.cleared {dir}, s.txn_date, s.txn_id, s.posting_id"),
        RegisterSort::Balance => format!("s.balance {dir}, s.txn_date, s.txn_id, s.posting_id"),
    };
    let text = q.text.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let limit = q.limit.unwrap_or(-1);
    let offset = q.offset.max(0);

    // Unpaged, the total is the row count; paged, each row carries it.
    let paged = q.limit.is_some() || offset > 0;
    let total_col = if paged {
        ", count(*) OVER () AS total"
    } else {
        ""
    };
    let sql = format!(
        "{ctes} SELECT s.txn_id, s.txn_date, s.check_num, s.payee_id, s.payee_name, s.memo,
                s.status, s.amount, s.cleared, s.others, s.other_account, s.other_category,
                s.category, s.balance,
                -- A split shows only its own tag; its lines' tags show in
                -- the split panel. A one-line entry shows every tag.
                ifnull((SELECT group_concat(name, ', ') FROM (
                            SELECT DISTINCT tg.name AS name
                            FROM posting o
                            JOIN posting_tag pt ON pt.posting_id = o.id
                            JOIN tag tg ON tg.id = pt.tag_id
                            WHERE o.txn_id = s.txn_id
                              AND (s.others <= 1 OR o.id = s.posting_id)
                            ORDER BY tg.name)), '') AS tags,
                EXISTS (SELECT 1 FROM schedule_occurrence x WHERE x.txn_id = s.txn_id)
                    AS scheduled{total_col}
         FROM shaped s {filter} ORDER BY {order} LIMIT :limit OFFSET :offset"
    );
    let mut total = 0_i64;
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(
        named_params! {
            ":account": q.account, ":from": q.date_from, ":to": q.date_to, ":payee": q.payee,
            ":cleared": q.cleared, ":category": q.category, ":tag": q.tag, ":text": text,
            ":limit": limit, ":offset": offset,
        },
        |r| {
            let others: i64 = r.get("others")?;
            let counterpart = match others {
                0 => Counterpart::None,
                1 => match r.get::<_, Option<AccountId>>("other_account")? {
                    Some(a) => Counterpart::Transfer(a),
                    None => Counterpart::Category(r.get("other_category")?),
                },
                _ => Counterpart::Split,
            };
            if paged {
                total = r.get("total")?;
            }
            let date: Date = r.get("txn_date")?;
            Ok(RegisterRow {
                txn_id: r.get("txn_id")?,
                date,
                check_num: r.get("check_num")?,
                payee: r.get("payee_id")?,
                payee_name: r.get("payee_name")?,
                memo: r.get("memo")?,
                status: r.get("status")?,
                amount: r.get("amount")?,
                cleared: r.get("cleared")?,
                counterpart,
                category: r.get("category")?,
                tags: r.get("tags")?,
                balance: r.get("balance")?,
                future: date > today,
                scheduled: r.get("scheduled")?,
            })
        },
    )?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    if !paged {
        total = i64::try_from(rows.len()).map_err(|_| Error::Overflow("register rows"))?;
    } else if rows.is_empty() {
        // Past the end, or no room: no row carries the total.
        let count_sql = format!("{ctes} SELECT count(*) FROM shaped s {filter}");
        total = conn.prepare_cached(&count_sql)?.query_row(
            named_params! {
                ":account": q.account, ":from": q.date_from, ":to": q.date_to, ":payee": q.payee,
                ":cleared": q.cleared, ":category": q.category, ":tag": q.tag, ":text": text,
            },
            |r| r.get(0),
        )?;
    }
    Ok((rows, total))
}

/// The typed text as a number of cents ("184.23", "$1,000", "-5"), if it
/// is one; matches a posting of that size in either direction.
fn amount_cents(text: &str) -> Option<i64> {
    let t: String = text
        .chars()
        .filter(|c| !matches!(c, ',' | '$') && !c.is_whitespace())
        .collect();
    let t = t.strip_prefix('-').unwrap_or(&t);
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    t.parse::<Money>().ok().map(|m| m.cents())
}

/// Rows whose payee, memo, notes, check number, line memo, category, or
/// amount matches `text`, one per (transaction, account), newest first,
/// and the count of all matches (search box).
pub fn search(
    conn: &Connection,
    text: &str,
    account: Option<AccountId>,
    limit: i64,
) -> Result<(Vec<SearchHit>, i64)> {
    let ctes = "WITH RECURSIVE
        cat_path (id, path) AS (
            SELECT id, name FROM category WHERE parent_id IS NULL
            UNION ALL
            SELECT c.id, cp.path || ':' || c.name FROM category c JOIN cat_path cp ON c.parent_id = cp.id
        ),
        -- Transactions that can match: a superset of the matches, so only
        -- these are shaped, and the exact filter below still decides.
        hit_txn (id) AS (
            SELECT t.id FROM txn t LEFT JOIN payee py ON py.id = t.payee_id
            WHERE instr(lower(ifnull(py.name, '') || char(31) || t.memo || char(31) || t.notes
                              || char(31) || t.check_num), lower(:text)) > 0
            UNION
            SELECT p.txn_id FROM posting p
            LEFT JOIN cat_path cp ON cp.id = p.category_id
            LEFT JOIN account a ON a.id = p.account_id
            WHERE instr(lower(p.memo), lower(:text)) > 0
               OR instr(lower(ifnull(cp.path, '')), lower(:text)) > 0
               OR instr(lower('[' || ifnull(a.name, '') || ']'), lower(:text)) > 0
               OR (:cents IS NOT NULL AND abs(p.amount) = :cents)
            UNION
            SELECT txn_id FROM posting
            WHERE instr('--split--', lower(:text)) > 0
            GROUP BY txn_id HAVING count(*) > 2
        ),
        base AS (
            SELECT t.id AS txn_id, t.txn_date, t.check_num, t.payee_id, t.memo, t.notes, t.status,
                   p.id AS posting_id, p.account_id, p.amount
            FROM posting p JOIN txn t ON t.id = p.txn_id
            WHERE p.account_id IS NOT NULL AND (:account IS NULL OR p.account_id = :account)
              AND p.txn_id IN (SELECT id FROM hit_txn)
              -- One row per (transaction, account): an investment account's
              -- cash posting, else its first holding posting.
              AND p.id = (SELECT x.id FROM posting x
                          WHERE x.txn_id = p.txn_id AND x.account_id = p.account_id
                          ORDER BY x.security_id IS NOT NULL, x.line_no LIMIT 1)
        ),
        oc AS (
            SELECT txn_id, count(*) AS n FROM posting
            WHERE txn_id IN (SELECT txn_id FROM base) GROUP BY txn_id
        ),
        shaped AS (
            SELECT b.*, ifnull(py.name, '') AS payee_name,
                   CASE oc.n - 1
                       WHEN 0 THEN ''
                       WHEN 1 THEN CASE WHEN o.account_id IS NOT NULL THEN '[' || oa.name || ']'
                                        ELSE cp.path END
                       ELSE '--Split--'
                   END AS category
            FROM base b
            LEFT JOIN payee py ON py.id = b.payee_id
            JOIN oc ON oc.txn_id = b.txn_id
            LEFT JOIN posting o ON o.id = (
                SELECT x.id FROM posting x
                WHERE x.txn_id = b.txn_id AND x.id <> b.posting_id
                ORDER BY x.line_no LIMIT 1)
            LEFT JOIN account oa ON oa.id = o.account_id
            LEFT JOIN cat_path cp ON cp.id = o.category_id
        )";
    let filter = "WHERE instr(lower(s.payee_name || char(31) || s.memo || char(31) || s.notes
                              || char(31) || s.check_num || char(31) || s.category),
                        lower(:text)) > 0
               OR EXISTS (SELECT 1 FROM posting o
                          LEFT JOIN cat_path cp ON cp.id = o.category_id
                          WHERE o.txn_id = s.txn_id
                            AND (instr(lower(o.memo), lower(:text)) > 0
                                 OR instr(lower(ifnull(cp.path, '')), lower(:text)) > 0))
               OR (:cents IS NOT NULL AND EXISTS (
                          SELECT 1 FROM posting o
                          WHERE o.txn_id = s.txn_id AND abs(o.amount) = :cents))";
    let cents = amount_cents(text);
    // Each row carries the total; with no row it is 0. `limit` is at
    // least 1 (the caller clamps it).
    let sql = format!(
        "{ctes} SELECT s.txn_id, s.posting_id, s.account_id, s.txn_date, s.payee_name, s.memo,
                s.status, s.amount, s.category, count(*) OVER () AS total
         FROM shaped s {filter}
         ORDER BY s.txn_date DESC, s.txn_id DESC, s.posting_id DESC LIMIT :limit"
    );
    let mut total = 0_i64;
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map(
        named_params! {":account": account, ":text": text, ":cents": cents, ":limit": limit},
        |r| {
            total = r.get("total")?;
            let posting: i64 = r.get("posting_id")?;
            let hit = SearchHit {
                txn_id: r.get("txn_id")?,
                account: r.get("account_id")?,
                date: r.get("txn_date")?,
                payee_name: r.get("payee_name")?,
                memo: r.get("memo")?,
                status: r.get("status")?,
                amount: r.get("amount")?,
                category: r.get("category")?,
                lines: Vec::new(),
            };
            Ok((hit, posting))
        },
    )?;
    let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut hits = Vec::with_capacity(rows.len());
    for (mut hit, posting) in rows {
        if hit.category == "--Split--" {
            hit.lines = search_lines(conn, posting, text, cents)?;
        }
        hits.push(hit);
    }
    Ok((hits, total))
}

/// The lines of `posting`'s split that match `text` (#82): every other
/// posting of its transaction, numbered as `Entry::lines` numbers them,
/// matched as `search` matches a line.
fn search_lines(
    conn: &Connection,
    posting: i64,
    text: &str,
    cents: Option<i64>,
) -> Result<Vec<SearchLine>> {
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE
            cat_path (id, path) AS (
                SELECT id, name FROM category WHERE parent_id IS NULL
                UNION ALL
                SELECT c.id, cp.path || ':' || c.name FROM category c JOIN cat_path cp ON c.parent_id = cp.id
            ),
            line AS (
                SELECT o.memo, -o.amount AS amount,
                       CASE WHEN o.account_id IS NOT NULL THEN '[' || a.name || ']'
                            ELSE ifnull(cp.path, '') END AS category,
                       row_number() OVER (ORDER BY o.line_no) - 1 AS idx,
                       abs(o.amount) AS size
                FROM posting o
                LEFT JOIN account a ON a.id = o.account_id
                LEFT JOIN cat_path cp ON cp.id = o.category_id
                WHERE o.txn_id = (SELECT txn_id FROM posting WHERE id = :posting) AND o.id <> :posting
            )
         SELECT idx, category, memo, amount FROM line
         WHERE instr(lower(memo), lower(:text)) > 0
            OR instr(lower(category), lower(:text)) > 0
            OR (:cents IS NOT NULL AND size = :cents)
         ORDER BY idx",
    )?;
    let rows = stmt.query_map(
        named_params! {":posting": posting, ":text": text, ":cents": cents},
        |r| {
            Ok(SearchLine {
                index: r.get("idx")?,
                category: r.get("category")?,
                memo: r.get("memo")?,
                amount: r.get("amount")?,
            })
        },
    )?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Every posting of every normal (not void), non-investment transaction,
/// by transaction then line, with what Find/Replace compares (REG-170).
/// Postings to investment accounts are included; the caller leaves out
/// their transactions.
pub fn find_postings(conn: &Connection) -> Result<Vec<FindPosting>> {
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE
            cat_path (id, path) AS (
                SELECT id, name FROM category WHERE parent_id IS NULL
                UNION ALL
                SELECT c.id, cp.path || ':' || c.name FROM category c JOIN cat_path cp ON c.parent_id = cp.id
            ),
            tg AS (
                SELECT pt.posting_id, group_concat(g.name, char(31)) AS names
                FROM posting_tag pt JOIN tag g ON g.id = pt.tag_id
                GROUP BY pt.posting_id
            )
         SELECT p.txn_id, p.line_no, p.account_id, p.category_id, ifnull(cp.path, '') AS path,
                p.amount, p.memo, p.cleared, ifnull(tg.names, '') AS tags,
                t.txn_date, t.check_num, t.memo AS txn_memo, ifnull(py.name, '') AS payee_name
         FROM posting p
         JOIN txn t ON t.id = p.txn_id
         LEFT JOIN payee py ON py.id = t.payee_id
         LEFT JOIN cat_path cp ON cp.id = p.category_id
         LEFT JOIN tg ON tg.posting_id = p.id
         WHERE t.status = 'normal'
           AND NOT EXISTS (SELECT 1 FROM investment_txn i WHERE i.txn_id = t.id)
         ORDER BY p.txn_id, p.line_no",
    )?;
    let rows = stmt.query_map([], |r| {
        let tags: String = r.get("tags")?;
        Ok(FindPosting {
            txn: r.get("txn_id")?,
            line_no: r.get("line_no")?,
            account: r.get("account_id")?,
            category: r.get("category_id")?,
            path: r.get("path")?,
            amount: r.get("amount")?,
            memo: r.get("memo")?,
            cleared: r.get("cleared")?,
            tags: if tags.is_empty() {
                Vec::new()
            } else {
                tags.split('\u{1f}').map(str::to_string).collect()
            },
            date: r.get("txn_date")?,
            check_num: r.get("check_num")?,
            txn_memo: r.get("txn_memo")?,
            payee: r.get("payee_name")?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// One posting, with its transaction's header and investment detail, for
/// the export of every transaction (RPT-055).
#[derive(Debug, Clone)]
pub struct ExportPosting {
    pub txn: TxnId,
    pub date: Date,
    pub void: bool,
    pub check_num: String,
    pub payee: String,
    pub txn_memo: String,
    pub account: Option<AccountId>,
    /// The category's full path; empty for an account.
    pub category: String,
    /// A holding at cost basis, not cash.
    pub holding: bool,
    pub amount: Money,
    pub memo: String,
    pub cleared: Cleared,
    /// Tag names, in alphabetical order.
    pub tags: Vec<String>,
    pub investment: Option<ExportTrade>,
}

/// The investment half of an [`ExportPosting`].
#[derive(Debug, Clone)]
pub struct ExportTrade {
    pub account: AccountId,
    pub action: InvAction,
    pub security: Option<SecurityId>,
    pub quantity: Option<Quantity>,
    pub price: Option<Price>,
    pub commission: Money,
    pub split: Option<SplitRatio>,
    pub to_account: Option<AccountId>,
}

/// Every posting dated `from` through `to` (each open when `None`), void
/// ones too, in date, transaction, and line order (RPT-055). A transaction
/// with none (a stock split) gives one with neither account nor category.
pub fn export_postings(
    conn: &Connection,
    from: Option<Date>,
    to: Option<Date>,
) -> Result<Vec<ExportPosting>> {
    let mut stmt = conn.prepare_cached(
        "WITH RECURSIVE
            cat_path (id, path) AS (
                SELECT id, name FROM category WHERE parent_id IS NULL
                UNION ALL
                SELECT c.id, cp.path || ':' || c.name FROM category c JOIN cat_path cp ON c.parent_id = cp.id
            )
         SELECT t.id AS txn_id, t.txn_date, t.status, t.check_num, ifnull(py.name, '') AS payee,
                t.memo AS txn_memo, p.account_id, ifnull(cp.path, '') AS path, p.security_id,
                ifnull(p.amount, 0) AS amount, ifnull(p.memo, '') AS memo,
                ifnull(p.cleared, 'unmarked') AS cleared,
                (SELECT group_concat(g.name, char(31)) FROM posting_tag pt
                 JOIN tag g ON g.id = pt.tag_id WHERE pt.posting_id = p.id) AS tags,
                i.account_id AS inv_account, i.action, i.security_id AS inv_security,
                i.quantity, i.price, i.commission, i.split_new, i.split_old, i.to_account_id
         FROM txn t
         LEFT JOIN posting p ON p.txn_id = t.id
         LEFT JOIN payee py ON py.id = t.payee_id
         LEFT JOIN cat_path cp ON cp.id = p.category_id
         LEFT JOIN investment_txn i ON i.txn_id = t.id
         WHERE (:from IS NULL OR t.txn_date >= :from) AND (:to IS NULL OR t.txn_date <= :to)
         ORDER BY t.txn_date, t.id, p.line_no",
    )?;
    let rows = stmt.query_map(named_params! {":from": from, ":to": to}, |r| {
        let mut tags: Vec<String> = r
            .get::<_, Option<String>>("tags")?
            .map(|t| t.split('\u{1f}').map(str::to_string).collect())
            .unwrap_or_default();
        tags.sort();
        let investment = match r.get::<_, Option<AccountId>>("inv_account")? {
            Some(account) => Some(ExportTrade {
                account,
                action: r.get("action")?,
                security: r.get("inv_security")?,
                quantity: r.get("quantity")?,
                price: r.get("price")?,
                commission: r.get("commission")?,
                split: match (r.get("split_new")?, r.get("split_old")?) {
                    (Some(new), Some(old)) => Some(SplitRatio { new, old }),
                    _ => None,
                },
                to_account: r.get("to_account_id")?,
            }),
            None => None,
        };
        Ok(ExportPosting {
            txn: r.get("txn_id")?,
            date: r.get("txn_date")?,
            void: r.get::<_, String>("status")? == "void",
            check_num: r.get("check_num")?,
            payee: r.get("payee")?,
            txn_memo: r.get("txn_memo")?,
            account: r.get("account_id")?,
            category: r.get("path")?,
            holding: r.get::<_, Option<SecurityId>>("security_id")?.is_some(),
            amount: r.get("amount")?,
            memo: r.get("memo")?,
            cleared: r.get("cleared")?,
            tags,
            investment,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Current and ending balance of every account.
pub fn account_balances(conn: &Connection, today: Date) -> Result<Vec<AccountBalance>> {
    let mut stmt = conn.prepare_cached(
        "SELECT a.id,
                ifnull(sum(CASE WHEN t.txn_date <= ?1 THEN p.amount END), 0),
                ifnull(sum(p.amount), 0)
         FROM account a
         LEFT JOIN posting p ON p.account_id = a.id
         LEFT JOIN txn t ON t.id = p.txn_id
         GROUP BY a.id ORDER BY a.id",
    )?;
    let rows = stmt.query_map([today], |r| {
        Ok(AccountBalance {
            account: r.get(0)?,
            current: r.get(1)?,
            ending: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

// ---------------------------------------------------------------------------
// Writes
// ---------------------------------------------------------------------------

/// Create a transaction (TXN-070: immutable ID, creation timestamp, origin).
pub fn insert(tx: &Tx<'_>, source: TxnSource, input: &TxnInput) -> Result<Txn> {
    let id = insert_header(tx, source, input)?;
    insert_postings(tx, id, &input.postings, &HashMap::new())?;
    let txn = get(tx.conn(), id)?;
    audit::record::<(), _>(
        tx,
        AuditEntity::Txn,
        id.0,
        AuditAction::Create,
        None,
        Some(&txn),
    )?;
    Ok(txn)
}

/// Insert the `txn` row only (no postings, no audit entry).
pub(super) fn insert_header(tx: &Tx<'_>, source: TxnSource, input: &TxnInput) -> Result<TxnId> {
    let (origin, batch, schedule) = match source {
        TxnSource::Manual => ("manual", None, None),
        TxnSource::Import { batch } => ("import", Some(batch), None),
        TxnSource::Schedule { schedule } => ("schedule", None, Some(schedule)),
        TxnSource::Reconcile => ("reconcile", None, None),
        TxnSource::System => ("system", None, None),
    };
    tx.conn().execute(
        "INSERT INTO txn (txn_date, payee_id, check_num, memo, notes, origin,
             import_batch_id, schedule_id, created_at)
         VALUES (:date, :payee, :check_num, :memo, :notes, :origin, :batch, :schedule, :created_at)",
        named_params! {
            ":date": input.date,
            ":payee": input.payee,
            ":check_num": input.check_num.trim(),
            ":memo": input.memo,
            ":notes": input.notes,
            ":origin": origin,
            ":batch": batch,
            ":schedule": schedule,
            ":created_at": tx.now(),
        },
    )?;
    Ok(TxnId(tx.conn().last_insert_rowid()))
}

/// Replace a transaction's header and postings. An account posting that
/// stays reconciled keeps its reconciliation link.
pub fn update(tx: &Tx<'_>, id: TxnId, input: &TxnInput) -> Result<Txn> {
    let before = get(tx.conn(), id)?;
    let links: HashMap<AccountId, Option<i64>> = before
        .postings
        .iter()
        .filter(|p| p.cleared == Cleared::Reconciled)
        .filter_map(|p| match p.target {
            Target::Account(a) => Some((a, p.reconciliation_id)),
            Target::Category(_) => None,
        })
        .collect();
    tx.conn().execute(
        "UPDATE txn SET txn_date = :date, payee_id = :payee, check_num = :check_num,
             memo = :memo, notes = :notes
         WHERE id = :id",
        named_params! {
            ":id": id,
            ":date": input.date,
            ":payee": input.payee,
            ":check_num": input.check_num.trim(),
            ":memo": input.memo,
            ":notes": input.notes,
        },
    )?;
    tx.conn()
        .execute("DELETE FROM posting WHERE txn_id = ?1", [id])?;
    insert_postings(tx, id, &input.postings, &links)?;
    let after = get(tx.conn(), id)?;
    if after != before {
        audit::record(
            tx,
            AuditEntity::Txn,
            id.0,
            AuditAction::Update,
            Some(&before),
            Some(&after),
        )?;
    }
    Ok(after)
}

/// Write `postings` as the transaction's lines 1, 2, …. A reconciled
/// account posting takes its reconciliation link from `links`.
pub(super) fn insert_postings(
    tx: &Tx<'_>,
    id: TxnId,
    postings: &[PostingInput],
    links: &HashMap<AccountId, Option<i64>>,
) -> Result<()> {
    let mut insert = tx.conn().prepare_cached(
        "INSERT INTO posting (txn_id, line_no, account_id, category_id, amount, memo, cleared,
             reconciliation_id, security_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
    )?;
    let mut insert_tag = tx
        .conn()
        .prepare_cached("INSERT INTO posting_tag (posting_id, tag_id) VALUES (?1, ?2)")?;
    for (i, p) in postings.iter().enumerate() {
        let (account, category) = match p.target {
            Target::Account(a) => (Some(a), None),
            Target::Category(c) => (None, Some(c)),
        };
        let link = match (account, p.cleared) {
            (Some(a), Cleared::Reconciled) => links.get(&a).copied().flatten(),
            _ => None,
        };
        let line_no = i64::try_from(i + 1).map_err(|_| Error::Overflow("posting line_no"))?;
        insert.execute(params![
            id, line_no, account, category, p.amount, p.memo, p.cleared, link, p.security
        ])?;
        let posting_id = tx.conn().last_insert_rowid();
        let mut tags = p.tags.clone();
        tags.sort();
        tags.dedup();
        for tag in tags {
            insert_tag.execute(params![posting_id, tag])?;
        }
    }
    Ok(())
}

/// Void: every posting's amount becomes zero and the transaction is
/// marked void; the original amounts are in the audit entry (TXN-040).
pub fn void(tx: &Tx<'_>, id: TxnId) -> Result<Txn> {
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute("UPDATE posting SET amount = 0 WHERE txn_id = ?1", [id])?;
    tx.conn()
        .execute("UPDATE txn SET status = 'void' WHERE id = ?1", [id])?;
    let after = get(tx.conn(), id)?;
    audit::record(
        tx,
        AuditEntity::Txn,
        id.0,
        AuditAction::Void,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}

/// Delete a transaction and its postings. One still linked to a schedule
/// occurrence is `InUse`; the service unlinks it first.
pub fn delete(tx: &Tx<'_>, id: TxnId) -> Result<()> {
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute("DELETE FROM txn WHERE id = ?1", [id])
        .map_err(|e| in_use_or(e.into(), "txn", &before.date.to_string()))?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::Txn,
        id.0,
        AuditAction::Delete,
        Some(&before),
        None,
    )?;
    Ok(())
}

/// Set the cleared status of the transaction's posting to `account`.
/// Leaving `Reconciled` drops the reconciliation link.
pub fn set_cleared(tx: &Tx<'_>, id: TxnId, account: AccountId, cleared: Cleared) -> Result<Txn> {
    let before = get(tx.conn(), id)?;
    let changed = tx.conn().execute(
        "UPDATE posting SET cleared = ?3,
             reconciliation_id = CASE WHEN ?3 = 'reconciled' THEN reconciliation_id END
         WHERE txn_id = ?1 AND account_id = ?2 AND security_id IS NULL",
        params![id, account, cleared],
    )?;
    if changed == 0 {
        return Err(Error::Invalid(
            "the transaction has no line in that account".into(),
        ));
    }
    let after = get(tx.conn(), id)?;
    if after != before {
        audit::record(
            tx,
            AuditEntity::Txn,
            id.0,
            AuditAction::Update,
            Some(&before),
            Some(&after),
        )?;
    }
    Ok(after)
}
