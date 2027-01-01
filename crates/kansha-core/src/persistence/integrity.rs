//! SQL for the integrity check (INT-030). Read-only.

use std::collections::BTreeMap;

use rusqlite::Connection;

use crate::error::Result;
use crate::integrity::{Check, HistorySize, Issue};

/// Run every check, in a fixed order.
pub fn run_all(conn: &Connection) -> Result<Vec<Issue>> {
    let mut issues = sqlite_integrity(conn)?;
    issues.extend(schema(conn)?);
    issues.extend(foreign_keys(conn)?);
    issues.extend(account_totals(conn)?);
    for (check, table, sql) in QUERIES {
        match run(conn, *check, table, sql) {
            Ok(found) => issues.extend(found),
            // Its own sums went over: said, and the rest still checked.
            Err(rusqlite::Error::SqliteFailure(_, Some(m))) if m.contains("integer overflow") => {
                issues.push(Issue {
                    check: Check::TotalOverflow,
                    table: (*table).to_string(),
                    id: None,
                    detail: format!("amounts are too large to check for {check:?}"),
                });
            }
            Err(e) => return Err(e.into()),
        }
    }
    Ok(issues)
}

pub fn schema(conn: &Connection) -> Result<Vec<Issue>> {
    super::schema_check::differences(conn)
}

fn run(conn: &Connection, check: Check, table: &str, sql: &str) -> rusqlite::Result<Vec<Issue>> {
    let mut stmt = conn.prepare_cached(sql)?;
    let rows = stmt.query_map([], |r| {
        Ok(Issue {
            check,
            table: table.to_string(),
            id: r.get(0)?,
            detail: r.get(1)?,
        })
    })?;
    rows.collect()
}

/// Accounts whose amounts, in or out alone, go past what a total can
/// hold, so that its register, the account bar, and reports fail. Added
/// up here: SQL's own sum fails the same way.
fn account_totals(conn: &Connection) -> Result<Vec<Issue>> {
    let mut totals: BTreeMap<i64, (i128, i128)> = BTreeMap::new();
    let mut stmt =
        conn.prepare("SELECT account_id, amount FROM posting WHERE account_id IS NOT NULL")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let amount: i64 = r.get(1)?;
        let (plus, minus) = totals.entry(r.get(0)?).or_default();
        if amount > 0 {
            *plus += i128::from(amount);
        } else {
            *minus -= i128::from(amount);
        }
    }
    Ok(totals
        .into_iter()
        .filter(|(_, (plus, minus))| *plus.max(minus) > i128::from(i64::MAX))
        .map(|(id, _)| Issue {
            check: Check::TotalOverflow,
            table: "account".into(),
            id: Some(id),
            detail: "its amounts are too large to add up; look for a mistyped amount".into(),
        })
        .collect())
}

/// Sizes from SQLite's `dbstat` table (compiled into the bundled build).
pub fn history_size(conn: &Connection) -> Result<HistorySize> {
    let book_bytes = conn.query_row(
        "SELECT page_count * page_size FROM pragma_page_count, pragma_page_size",
        [],
        |r| r.get(0),
    )?;
    let history_bytes = conn.query_row(
        "SELECT COALESCE(sum(d.pgsize), 0) FROM dbstat d
         JOIN sqlite_schema s ON s.name = d.name
         WHERE s.tbl_name = 'audit_log'",
        [],
        |r| r.get(0),
    )?;
    let entries = conn.query_row("SELECT count(*) FROM audit_log", [], |r| r.get(0))?;
    Ok(HistorySize {
        book_bytes,
        history_bytes,
        entries,
    })
}

fn sqlite_integrity(conn: &Connection) -> Result<Vec<Issue>> {
    let mut stmt = conn.prepare("PRAGMA integrity_check")?;
    let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
    let mut issues = Vec::new();
    for row in rows {
        let msg = row?;
        if msg != "ok" {
            issues.push(Issue {
                check: Check::SqliteIntegrity,
                table: String::new(),
                id: None,
                detail: msg,
            });
        }
    }
    Ok(issues)
}

fn foreign_keys(conn: &Connection) -> Result<Vec<Issue>> {
    let mut stmt = conn.prepare("PRAGMA foreign_key_check")?;
    let rows = stmt.query_map([], |r| {
        let table: String = r.get(0)?;
        let parent: String = r.get(2)?;
        Ok(Issue {
            check: Check::ForeignKeys,
            detail: format!("{table} row references a missing {parent} row"),
            table,
            id: r.get(1)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// (check, table, SQL returning (id, detail)).
const QUERIES: &[(Check, &str, &str)] = &[
    (
        Check::Unbalanced,
        "txn",
        // Not through the book's view: that one could be changed.
        "SELECT txn_id, 'postings sum to ' || sum(amount) || ' cents' FROM posting
         GROUP BY txn_id HAVING sum(amount) <> 0 ORDER BY txn_id",
    ),
    (
        Check::NoAccountPosting,
        "txn",
        "SELECT t.id, 'no posting to an account' FROM txn t
         WHERE NOT EXISTS (SELECT 1 FROM posting p WHERE p.txn_id = t.id AND p.account_id IS NOT NULL)
         ORDER BY t.id",
    ),
    (
        Check::DuplicateAccountPosting,
        "txn",
        "SELECT txn_id, 'account ' || account_id || ' posted ' || count(*) || ' times'
         FROM posting WHERE account_id IS NOT NULL AND security_id IS NULL
         GROUP BY txn_id, account_id HAVING count(*) > 1
            -- A cash Roth conversion between accounts that share one cash
            -- account is money out of it and into it (INV-070).
            AND NOT (count(*) = 2 AND min(amount) < 0 AND max(amount) > 0
                     AND EXISTS (SELECT 1 FROM investment_txn i WHERE i.txn_id = posting.txn_id
                                   AND i.action = 'roth_conversion'))
         ORDER BY txn_id",
    ),
    (
        Check::VoidWithAmount,
        "txn",
        "SELECT DISTINCT t.id, 'void transaction has a non-zero posting' FROM txn t
         JOIN posting p ON p.txn_id = t.id
         WHERE t.status = 'void' AND p.amount <> 0 ORDER BY t.id",
    ),
    (
        Check::PostingAfterClose,
        "posting",
        "SELECT p.id, 'account ' || a.id || ' closed ' || a.closed_date || '; posting dated ' || t.txn_date
         FROM posting p JOIN txn t ON t.id = p.txn_id JOIN account a ON a.id = p.account_id
         WHERE a.status = 'closed' AND t.txn_date > a.closed_date ORDER BY p.id",
    ),
    (
        Check::UnfinishedReconciliation,
        "posting",
        "SELECT p.id, 'reconciliation ' || r.id || ' is ' || r.status
         FROM posting p JOIN reconciliation r ON r.id = p.reconciliation_id
         WHERE r.status <> 'finished' ORDER BY p.id",
    ),
    (
        Check::ReconciledBalanceMismatch,
        "reconciliation",
        "SELECT r.id, 'account ' || r.account_id || ': reconciled postings total '
                || (SELECT ifnull(sum(p.amount), 0) FROM posting p
                    WHERE p.account_id = r.account_id AND p.security_id IS NULL
                      AND p.cleared = 'reconciled')
                || ' cents; statement ' || r.statement_date || ' ended at '
                || r.statement_balance || ' cents'
         FROM reconciliation r
         WHERE r.status = 'finished'
           AND r.id = (SELECT max(r2.id) FROM reconciliation r2
                       WHERE r2.account_id = r.account_id AND r2.status = 'finished')
           AND (SELECT ifnull(sum(p.amount), 0) FROM posting p
                WHERE p.account_id = r.account_id AND p.security_id IS NULL
                      AND p.cleared = 'reconciled')
               <> r.statement_balance
         ORDER BY r.id",
    ),
    (
        Check::CategoryCycle,
        "category",
        "WITH RECURSIVE up (start, cur, depth) AS (
             SELECT id, parent_id, 1 FROM category WHERE parent_id IS NOT NULL
             UNION ALL
             SELECT up.start, c.parent_id, up.depth + 1 FROM up JOIN category c ON c.id = up.cur
             WHERE up.cur <> up.start AND up.depth < 10000
         )
         SELECT DISTINCT start, 'category is its own ancestor' FROM up
         WHERE cur = start ORDER BY start",
    ),
    (
        Check::LotOverdrawn,
        "lot",
        "SELECT id, 'open shares ' || open_q || ' (×10⁻⁶), open basis ' || open_b || ' cents'
         FROM (SELECT l.id,
                      l.quantity
                        + ifnull((SELECT sum(quantity_delta) FROM lot_adjustment WHERE lot_id = l.id), 0)
                        - ifnull((SELECT sum(quantity) FROM lot_disposal WHERE lot_id = l.id), 0) AS open_q,
                      l.cost_basis
                        + ifnull((SELECT sum(basis_delta) FROM lot_adjustment WHERE lot_id = l.id), 0)
                        - ifnull((SELECT sum(basis) FROM lot_disposal WHERE lot_id = l.id), 0) AS open_b
               FROM lot l)
         WHERE open_q < 0 OR open_b < 0 OR (open_q = 0 AND open_b <> 0)
         ORDER BY id",
    ),
    (
        Check::ShareBalanceMismatch,
        "account",
        "WITH moves (account_id, security_id, q) AS (
             SELECT account_id, security_id,
                    CASE WHEN action IN ('buy', 'reinvest_dividend', 'reinvest_cg_short',
                                         'reinvest_cg_long', 'shares_added') THEN quantity
                         ELSE -quantity END
             FROM investment_txn
             WHERE action IN ('buy', 'reinvest_dividend', 'reinvest_cg_short', 'reinvest_cg_long',
                              'shares_added', 'sell', 'shares_removed', 'transfer_shares')
                OR (action = 'roth_conversion' AND quantity IS NOT NULL)
             UNION ALL
             SELECT to_account_id, security_id, quantity FROM investment_txn
             WHERE action = 'transfer_shares'
                OR (action = 'roth_conversion' AND quantity IS NOT NULL)
             UNION ALL
             SELECT l.account_id, l.security_id, a.quantity_delta
             FROM lot_adjustment a JOIN lot l ON l.id = a.lot_id
             UNION ALL
             -- A true-up (MIG-115) has no share count of its own: the
             -- lots it opens and closes are its moves.
             SELECT l.account_id, l.security_id, l.quantity
             FROM lot l JOIN investment_txn i ON i.txn_id = l.origin_txn_id
             WHERE i.action = 'true_up'
             UNION ALL
             SELECT l.account_id, l.security_id, -d.quantity
             FROM lot_disposal d JOIN lot l ON l.id = d.lot_id
             WHERE d.kind = 'true_up'
         ),
         held (account_id, security_id, q) AS (
             SELECT l.account_id, l.security_id,
                    l.quantity
                      + ifnull((SELECT sum(quantity_delta) FROM lot_adjustment WHERE lot_id = l.id), 0)
                      - ifnull((SELECT sum(quantity) FROM lot_disposal WHERE lot_id = l.id), 0)
             FROM lot l
         ),
         a AS (SELECT account_id, security_id, sum(q) AS q FROM moves GROUP BY 1, 2),
         b AS (SELECT account_id, security_id, sum(q) AS q FROM held GROUP BY 1, 2),
         k AS (SELECT account_id, security_id FROM a UNION SELECT account_id, security_id FROM b)
         SELECT k.account_id, 'security ' || k.security_id || ': transactions give '
                || ifnull(a.q, 0) || ', open lots hold ' || ifnull(b.q, 0) || ' (shares ×10⁻⁶)'
         FROM k
         LEFT JOIN a ON a.account_id = k.account_id AND a.security_id = k.security_id
         LEFT JOIN b ON b.account_id = k.account_id AND b.security_id = k.security_id
         WHERE ifnull(a.q, 0) <> ifnull(b.q, 0)
         ORDER BY k.account_id, k.security_id",
    ),
    (
        Check::LotBasisMismatch,
        "account",
        "WITH ledger (account_id, security_id, b) AS (
             SELECT account_id, security_id, sum(amount) FROM posting
             WHERE security_id IS NOT NULL GROUP BY 1, 2
         ),
         held (account_id, security_id, b) AS (
             SELECT l.account_id, l.security_id,
                    sum(l.cost_basis
                        + ifnull((SELECT sum(basis_delta) FROM lot_adjustment WHERE lot_id = l.id), 0)
                        - ifnull((SELECT sum(basis) FROM lot_disposal WHERE lot_id = l.id), 0))
             FROM lot l GROUP BY 1, 2
         ),
         k AS (SELECT account_id, security_id FROM ledger
               UNION SELECT account_id, security_id FROM held)
         SELECT k.account_id, 'security ' || k.security_id || ': postings carry '
                || ifnull(ledger.b, 0) || ' cents of basis, open lots '
                || ifnull(held.b, 0) || ' cents'
         FROM k
         LEFT JOIN ledger ON ledger.account_id = k.account_id AND ledger.security_id = k.security_id
         LEFT JOIN held ON held.account_id = k.account_id AND held.security_id = k.security_id
         WHERE ifnull(ledger.b, 0) <> ifnull(held.b, 0)
         ORDER BY k.account_id, k.security_id",
    ),
    (
        Check::LotQuantityMismatch,
        "txn",
        "SELECT i.txn_id, i.action || ' of ' || i.quantity || ' shares; lot records show '
                || CASE WHEN i.action IN ('sell', 'shares_removed', 'transfer_shares', 'roth_conversion')
                        THEN ifnull((SELECT sum(quantity) FROM lot_disposal WHERE txn_id = i.txn_id), 0)
                        ELSE ifnull((SELECT sum(quantity) FROM lot WHERE origin_txn_id = i.txn_id), 0)
                   END
         FROM investment_txn i
         WHERE i.quantity IS NOT NULL
           AND i.quantity <> CASE
                 WHEN i.action IN ('sell', 'shares_removed', 'transfer_shares', 'roth_conversion')
                   THEN ifnull((SELECT sum(quantity) FROM lot_disposal WHERE txn_id = i.txn_id), 0)
                 ELSE ifnull((SELECT sum(quantity) FROM lot WHERE origin_txn_id = i.txn_id), 0)
               END
         ORDER BY i.txn_id",
    ),
    (
        // LOT-130: basis goes down before there is a gain. One wholly
        // above basis changes no lot, so no lot open then can have had
        // basis (events in (date, entry) order).
        Check::ReturnOfCapitalGain,
        "txn",
        "SELECT t.id, 'return of capital of ' || t.txn_date
                || ' counts as a gain, but the shares had basis left; change its amount, save, \
                 and change it back'
         FROM investment_txn i JOIN txn t ON t.id = i.txn_id
         WHERE i.action = 'return_of_capital'
           AND NOT EXISTS (SELECT 1 FROM lot_adjustment a WHERE a.txn_id = t.id)
           AND EXISTS (
               SELECT 1 FROM lot l JOIN txn ot ON ot.id = l.origin_txn_id
               WHERE l.account_id = i.account_id AND l.security_id = i.security_id
                 AND (ot.txn_date, ot.id) < (t.txn_date, t.id)
                 AND l.cost_basis
                     + ifnull((SELECT sum(a.basis_delta) FROM lot_adjustment a
                               JOIN txn e ON e.id = a.txn_id
                               WHERE a.lot_id = l.id
                                 AND (e.txn_date, e.id) < (t.txn_date, t.id)), 0)
                     - ifnull((SELECT sum(x.basis) FROM lot_disposal x
                               JOIN txn e ON e.id = x.txn_id
                               WHERE x.lot_id = l.id
                                 AND (e.txn_date, e.id) < (t.txn_date, t.id)), 0) > 0)
         ORDER BY t.id",
    ),
    (
        Check::CategoryKindMismatch,
        "category",
        "SELECT c.id, c.kind || ' category under ' || p.kind || ' category ' || p.id
         FROM category c JOIN category p ON p.id = c.parent_id
         WHERE c.kind <> p.kind ORDER BY c.id",
    ),
];
