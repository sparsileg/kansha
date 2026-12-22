//! Register, entry, audit, and integrity commands (TXN, REG, AUD, INT).

use kansha_core::accounts::AccountId;
use kansha_core::audit::{self, AuditEntity, AuditEntry};
use kansha_core::backup::BackupKind;
use kansha_core::fx::{self, Converted};
use kansha_core::integrity::{self, IntegrityReport, IntegrityStatus};
use kansha_core::ledger::{
    self, Cleared, Entry, EntryWarning, FindQuery, FindResult, FoundKey, RegisterPage,
    RegisterQuery, RegisterSummary, ReplaceResult, ReplaceSpec, SearchPage, SearchQuery, TxnId,
};
use kansha_core::persistence::payees;
use kansha_core::{Clock, Date, Error, Money, Tx};
use tauri::State;

use crate::state::{AppState, CmdResult, IpcError};

/// Register rows for an account with filters, sort, and paging (REG-040).
/// The running balance is always the true one in date order (REG-020).
#[tauri::command(async)]
#[specta::specta]
pub fn register_query(state: State<'_, AppState>, query: RegisterQuery) -> CmdResult<RegisterPage> {
    state.read(|db, today| ledger::register_query(db.conn(), &query, today))
}

/// Transactions matching some text or amount, in any account or one
/// (navigation bar search). Newest first, capped by `limit`.
#[tauri::command(async)]
#[specta::specta]
pub fn search_transactions(
    state: State<'_, AppState>,
    query: SearchQuery,
) -> CmdResult<SearchPage> {
    state.read(|db, _| ledger::search(db.conn(), &query))
}

/// Edit > Find/Replace: rows matching the Find rows (REG-170).
#[tauri::command(async)]
#[specta::specta]
pub fn find_transactions(state: State<'_, AppState>, query: FindQuery) -> CmdResult<FindResult> {
    state.read(|db, _| ledger::find(db.conn(), &query))
}

/// Replace All on the checked rows (REG-170). A new date, or reconciled
/// transactions among them, fails with `confirmation_required` until
/// `confirmed` (one question for the batch). A bulk backup comes first;
/// one Undo puts every changed transaction back and deletes
/// the tags, payees, and categories it created.
#[tauri::command(async)]
#[specta::specta]
pub fn replace_transactions(
    state: State<'_, AppState>,
    rows: Vec<FoundKey>,
    spec: ReplaceSpec,
    confirmed: bool,
) -> CmdResult<ReplaceResult> {
    if !confirmed
        && let Some(ask) =
            state.read(|db, _| ledger::replace_confirmation(db.conn(), &rows, &spec))?
    {
        return Err(kansha_core::Error::ConfirmationRequired(ask).into());
    }
    if rows.is_empty() {
        return Err(kansha_core::Error::Invalid("No rows are checked.".into()).into());
    }
    state.backup(BackupKind::Bulk)?;
    let mut txns: Vec<TxnId> = rows.iter().map(|k| k.txn).collect();
    txns.sort();
    txns.dedup();
    state.write_undoable_many(&txns, "Replace all", |tx| {
        ledger::replace_tracked(tx, &rows, &spec, true)
    })
}

/// Footer figures: current, cleared, ending, available credit (REG-060).
#[tauri::command(async)]
#[specta::specta]
pub fn register_summary(
    state: State<'_, AppState>,
    account: AccountId,
) -> CmdResult<RegisterSummary> {
    state.read(|db, today| ledger::register_summary(db.conn(), account, today))
}

/// A transaction as `account`'s register shows it, for editing.
#[tauri::command]
#[specta::specta]
pub fn entry_get(state: State<'_, AppState>, txn: TxnId, account: AccountId) -> CmdResult<Entry> {
    state.read(|db, _| Entry::from_txn(&ledger::get(db.conn(), txn)?, account))
}

/// Save a new transaction. `payee_name`, when given, is looked up (or
/// created) in the same transaction and replaces `entry.payee`; an empty
/// name clears the payee. Returns the new transaction ID.
#[tauri::command]
#[specta::specta]
pub fn entry_create(
    state: State<'_, AppState>,
    mut entry: Entry,
    payee_name: Option<String>,
) -> CmdResult<TxnId> {
    state.write_undoable(
        None,
        "New transaction",
        |tx| {
            resolve_payee(tx, &mut entry, payee_name.as_deref())?;
            let txn = ledger::create_entry(tx, &entry)?;
            Ok(txn.id)
        },
        |id| *id,
    )
}

/// Replace a transaction (TXN-030: from either side of a transfer);
/// `payee_name` works as in [`entry_create`]. A reconciled one fails with
/// `confirmation_required` until `confirmed`.
#[tauri::command]
#[specta::specta]
pub fn entry_update(
    state: State<'_, AppState>,
    txn: TxnId,
    mut entry: Entry,
    payee_name: Option<String>,
    confirmed: bool,
) -> CmdResult<()> {
    state.write_undoable(
        Some(txn),
        "Edit",
        |tx| {
            resolve_payee(tx, &mut entry, payee_name.as_deref())?;
            ledger::update_entry(tx, txn, &entry, confirmed).map(|_| ())
        },
        |()| txn,
    )
}

/// What to confirm before saving `entry` (REG-130, REG-140): `txn` is the
/// transaction being edited, `None` for a new one.
#[tauri::command]
#[specta::specta]
pub fn entry_warnings(
    state: State<'_, AppState>,
    entry: Entry,
    txn: Option<TxnId>,
) -> CmdResult<Vec<EntryWarning>> {
    state.read(|db, today| ledger::entry_warnings(db.conn(), today, &entry, txn))
}

/// The next check number in `account` (#111), for `n` typed in Num;
/// `None` when the account has no check number yet.
#[tauri::command]
#[specta::specta]
pub fn next_check_number(
    state: State<'_, AppState>,
    account: AccountId,
) -> CmdResult<Option<String>> {
    state.read(|db, _| ledger::next_check_number(db.conn(), account))
}

fn resolve_payee(tx: &Tx<'_>, entry: &mut Entry, name: Option<&str>) -> kansha_core::Result<()> {
    name_payee(tx, &mut entry.payee, name)
}

/// Set `payee` from a typed `name`, adding it to the payee list if new;
/// an empty name clears it, and `None` leaves it as it is.
pub(crate) fn name_payee(
    tx: &Tx<'_>,
    payee: &mut Option<kansha_core::categories::PayeeId>,
    name: Option<&str>,
) -> kansha_core::Result<()> {
    if let Some(name) = name {
        *payee = if name.trim().is_empty() {
            None
        } else {
            let name = kansha_core::settings::tidy_name(tx.conn(), name)?;
            Some(payees::find_or_insert(tx, &name)?.id)
        };
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn txn_void(state: State<'_, AppState>, txn: TxnId, confirmed: bool) -> CmdResult<()> {
    state.write_undoable(
        Some(txn),
        "Void",
        |tx| ledger::void(tx, txn, confirmed).map(|_| ()),
        |()| txn,
    )
}

#[tauri::command]
#[specta::specta]
pub fn txn_delete(state: State<'_, AppState>, txn: TxnId, confirmed: bool) -> CmdResult<()> {
    state.write_undoable(
        Some(txn),
        "Delete",
        |tx| ledger::delete(tx, txn, confirmed),
        |()| txn,
    )
}

/// Mark the posting to `account` unmarked or cleared (the Clr column).
#[tauri::command]
#[specta::specta]
pub fn txn_set_cleared(
    state: State<'_, AppState>,
    txn: TxnId,
    account: AccountId,
    cleared: Cleared,
    confirmed: bool,
) -> CmdResult<()> {
    state.write_undoable(
        Some(txn),
        "Cleared status",
        |tx| ledger::set_cleared(tx, txn, account, cleared, confirmed).map(|_| ()),
        |()| txn,
    )
}

/// Move a transaction from `from` to `to` (REG-085). Another side
/// reconciled fails with `confirmation_required` until `confirmed`.
#[tauri::command]
#[specta::specta]
pub fn txn_move(
    state: State<'_, AppState>,
    txn: TxnId,
    from: AccountId,
    to: AccountId,
    confirmed: bool,
) -> CmdResult<()> {
    state.write_undoable(
        Some(txn),
        "Move",
        |tx| ledger::move_txn(tx, txn, from, to, confirmed).map(|_| ()),
        |()| txn,
    )
}

/// `total` minus the sum of `parts`: the unassigned amount of a split
/// (TXN-020). The UI does no money arithmetic, so it asks here.
#[tauri::command]
#[specta::specta]
pub fn split_remainder(total: Money, parts: Vec<Money>) -> CmdResult<Money> {
    Ok(ledger::split_remainder(total, parts)?)
}

/// Work out a sum typed in an amount field (REG-035): "2.99+3.39" →
/// 6.38, rounded to cents half-even. Signed; the UI decides whether a
/// negative result fits the field.
#[tauri::command]
#[specta::specta]
pub fn amount_eval(text: String) -> CmdResult<Money> {
    Ok(kansha_core::calc::eval_amount(&text)?)
}

/// Work out a foreign amount typed in an amount field (REG-036), once the
/// book's setting allows the lookup (SECU-070): the dollars at the rate for
/// `date`, or the last rate before it. The fetch runs off the main thread.
#[tauri::command]
#[specta::specta]
pub async fn fx_convert(
    state: State<'_, AppState>,
    text: String,
    date: Date,
) -> CmdResult<Converted> {
    let foreign = fx::parse(&text)?;
    if foreign.is_dollars() {
        return Ok(fx::dollars(&foreign)?);
    }
    let day = state.read(|db, today| {
        fx::require_allowed(db.conn())?;
        Ok(fx::rate_day(date, today))
    })?;
    let currency = foreign.currency.clone();
    let quote = tauri::async_runtime::spawn_blocking(move || fetch_rate(&currency, day))
        .await
        .map_err(|e| IpcError::internal(format!("rate lookup stopped: {e}")))?
        .map_err(Error::Invalid)?;
    Ok(fx::convert(&foreign, &quote, date)?)
}

/// One request, 15 seconds at most. The service answers 404 for a currency
/// it does not know and for a day before its rates begin.
fn fetch_rate(currency: &str, day: Date) -> Result<fx::Quote, String> {
    let body = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(15))
        .user_agent(concat!("Kansha/", env!("CARGO_PKG_VERSION")))
        .build()
        .get(&fx::url(currency, day))
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(404, _) => format!("no rate for {currency} on {day}"),
            ureq::Error::Status(code, _) => {
                format!("rate lookup failed: the server answered {code}")
            }
            ureq::Error::Transport(t) => {
                format!("rate lookup failed: no connection ({})", t.kind())
            }
        })?
        .into_string()
        .map_err(|e| e.to_string())?;
    fx::parse_reply(&body, currency)
}

/// What changed, when, and from where, for one record (AUD-020).
#[tauri::command]
#[specta::specta]
pub fn audit_history(
    state: State<'_, AppState>,
    entity: AuditEntity,
    id: i64,
) -> CmdResult<Vec<AuditEntry>> {
    state.read(|db, _| audit::history(db.conn(), entity, id))
}

/// Run the integrity check (INT-030).
#[tauri::command(async)]
#[specta::specta]
pub fn integrity_check(state: State<'_, AppState>) -> CmdResult<IntegrityReport> {
    let report = state.read(|db, _| integrity::check(db.conn()))?;
    // The Needs attention card shows this result (CARD-030).
    state.keep_integrity(Some(IntegrityStatus {
        checked_at: state.clock().now(),
        issues: report.issues.len(),
    }));
    Ok(report)
}

/// What Edit > Undo would undo ("Edit", "Delete", …), or `None` when the
/// last register change can no longer be undone (UI-060).
#[tauri::command]
#[specta::specta]
pub fn undo_status(state: State<'_, AppState>) -> CmdResult<Option<String>> {
    state.undo_label()
}

/// Undo the last register change (UI-060); returns the transaction put
/// back. A reconciled one fails with `confirmation_required` until
/// `confirmed`.
#[tauri::command]
#[specta::specta]
pub fn undo_apply(state: State<'_, AppState>, confirmed: bool) -> CmdResult<TxnId> {
    state.undo(confirmed)
}
