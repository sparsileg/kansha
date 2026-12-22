//! Categories, payees, and tags for pickers and QuickFill (CAT, PAY, TAG).
//! Merges are bulk changes: the book is backed up first (BAK-020).

use kansha_core::backup::BackupKind;
use kansha_core::categories::{
    Category, CategoryFields, CategoryId, CategoryKind, Merged, Payee, PayeeFields, PayeeId, Tag,
    TagFields, TagId, Usage,
};
use kansha_core::payee_rules::{self, PayeeRule, PayeeRuleFields, RuleMatch, RuleOffer};
use kansha_core::persistence::payee_rules as payee_rules_repo;
use kansha_core::persistence::{categories, payees, tags};
use kansha_core::settings;
use tauri::State;

use crate::state::{AppState, CmdResult};

/// All categories, parents before children.
#[tauri::command]
#[specta::specta]
pub fn category_list(state: State<'_, AppState>) -> CmdResult<Vec<Category>> {
    state.read(|db, _| categories::list(db.conn()))
}

/// How many times each category is used, for the Used column of its Tools
/// list (CAT-030); one not listed is used 0 times.
#[tauri::command]
#[specta::specta]
pub fn category_usage(state: State<'_, AppState>) -> CmdResult<Vec<Usage>> {
    state.read(|db, _| categories::usage(db.conn()))
}

#[tauri::command]
#[specta::specta]
pub fn category_create(
    state: State<'_, AppState>,
    mut fields: CategoryFields,
) -> CmdResult<Category> {
    state.write(|tx| {
        fields.name = settings::tidy_name(tx.conn(), &fields.name)?;
        categories::insert(tx, &fields)
    })
}

/// The category at a `Parent:Child` path, created (with any missing
/// parents) if it does not exist. For entering a new category inline.
#[tauri::command]
#[specta::specta]
pub fn category_create_path(
    state: State<'_, AppState>,
    path: String,
    kind: CategoryKind,
) -> CmdResult<Category> {
    state.write(|tx| {
        let path = settings::tidy_name(tx.conn(), &path)?;
        categories::create_path(tx, &path, kind)
    })
}

/// Built-in categories cannot be changed (CAT-060).
#[tauri::command]
#[specta::specta]
pub fn category_update(
    state: State<'_, AppState>,
    id: CategoryId,
    mut fields: CategoryFields,
) -> CmdResult<Category> {
    state.write(|tx| {
        fields.name = settings::tidy_name(tx.conn(), &fields.name)?;
        categories::update(tx, id, &fields)
    })
}

/// Only an unused category can be deleted (CAT-030); hide it otherwise.
#[tauri::command]
#[specta::specta]
pub fn category_delete(state: State<'_, AppState>, id: CategoryId) -> CmdResult<()> {
    state.write(|tx| categories::delete(tx, id))
}

/// Payees no transaction, schedule, or loan uses (Edit > Data Cleanup,
/// PAY-035).
#[tauri::command]
#[specta::specta]
pub fn payee_unused_list(state: State<'_, AppState>) -> CmdResult<Vec<Payee>> {
    state.read(|db, _| payees::unused(db.conn()))
}

/// Delete every unused payee (PAY-035); a bulk backup first, as there is
/// no undo. Returns how many were deleted.
#[tauri::command]
#[specta::specta]
pub fn payees_delete_unused(state: State<'_, AppState>) -> CmdResult<u32> {
    state.backup(BackupKind::Bulk)?;
    state.write(|tx| payees::delete_unused(tx).map(|n| u32::try_from(n).unwrap_or(u32::MAX)))
}

/// Move everything from `source` to `target`, then remove `source`
/// (CAT-020).
#[tauri::command]
#[specta::specta]
pub fn category_merge(
    state: State<'_, AppState>,
    source: CategoryId,
    target: CategoryId,
) -> CmdResult<Merged> {
    state.backup(BackupKind::Bulk)?;
    state.write(|tx| categories::merge(tx, source, target))
}

#[tauri::command]
#[specta::specta]
pub fn payee_list(state: State<'_, AppState>) -> CmdResult<Vec<Payee>> {
    state.read(|db, _| payees::list(db.conn()))
}

/// How many times each payee is used, for the Used column of its Tools
/// list (PAY-025); one not listed is used 0 times.
#[tauri::command]
#[specta::specta]
pub fn payee_usage(state: State<'_, AppState>) -> CmdResult<Vec<Usage>> {
    state.read(|db, _| payees::usage(db.conn()))
}

/// Visible payees starting with `prefix`, ignoring case, for payee
/// completion (PAY-020), limited by the suggest setting (REG-120).
#[tauri::command]
#[specta::specta]
pub fn payee_search(
    state: State<'_, AppState>,
    prefix: String,
    limit: i64,
) -> CmdResult<Vec<Payee>> {
    state.read(|db, today| {
        let months = settings::load(db.conn())?.suggest_payees_months;
        payees::search(
            db.conn(),
            &prefix,
            limit,
            settings::suggest_since(months, today),
        )
    })
}

/// Change a payee's name, memorized defaults, or visibility.
#[tauri::command]
#[specta::specta]
pub fn payee_update(
    state: State<'_, AppState>,
    id: PayeeId,
    mut fields: PayeeFields,
) -> CmdResult<Payee> {
    state.write(|tx| {
        fields.name = settings::tidy_name(tx.conn(), &fields.name)?;
        payees::update(tx, id, &fields)
    })
}

/// Only an unused payee can be deleted (PAY-030); hide it otherwise.
#[tauri::command]
#[specta::specta]
pub fn payee_delete(state: State<'_, AppState>, id: PayeeId) -> CmdResult<()> {
    state.write(|tx| payees::delete(tx, id))
}

/// Move everything from `source` to `target`, then remove `source`
/// (PAY-030).
#[tauri::command]
#[specta::specta]
pub fn payee_merge(
    state: State<'_, AppState>,
    source: PayeeId,
    target: PayeeId,
) -> CmdResult<Merged> {
    state.backup(BackupKind::Bulk)?;
    state.write(|tx| payees::merge(tx, source, target))
}

#[tauri::command]
#[specta::specta]
pub fn tag_list(state: State<'_, AppState>) -> CmdResult<Vec<Tag>> {
    state.read(|db, _| tags::list(db.conn()))
}

/// How many times each tag is used, for the Used column of its Tools
/// list (TAG-020); one not listed is used 0 times.
#[tauri::command]
#[specta::specta]
pub fn tag_usage(state: State<'_, AppState>) -> CmdResult<Vec<Usage>> {
    state.read(|db, _| tags::usage(db.conn()))
}

#[tauri::command]
#[specta::specta]
pub fn tag_create(state: State<'_, AppState>, fields: TagFields) -> CmdResult<Tag> {
    state.write(|tx| tags::insert(tx, &fields))
}

#[tauri::command]
#[specta::specta]
pub fn tag_update(state: State<'_, AppState>, id: TagId, fields: TagFields) -> CmdResult<Tag> {
    state.write(|tx| tags::update(tx, id, &fields))
}

/// Only an unused tag can be deleted (TAG-020); hide it otherwise.
#[tauri::command]
#[specta::specta]
pub fn tag_delete(state: State<'_, AppState>, id: TagId) -> CmdResult<()> {
    state.write(|tx| tags::delete(tx, id))
}

/// Move everything from `source` to `target`, then remove `source`
/// (TAG-020).
#[tauri::command]
#[specta::specta]
pub fn tag_merge(state: State<'_, AppState>, source: TagId, target: TagId) -> CmdResult<Merged> {
    state.backup(BackupKind::Bulk)?;
    state.write(|tx| tags::merge(tx, source, target))
}

/// The payee renaming rules for card download rows, oldest first: the
/// first that matches wins (#110, MIG-207).
#[tauri::command]
#[specta::specta]
pub fn payee_rules(state: State<'_, AppState>) -> CmdResult<Vec<PayeeRule>> {
    state.read(|db, _| payee_rules_repo::list(db.conn()))
}

/// Add a rule (`id` none) or change one; the payee is named, and made if
/// new (#110).
#[tauri::command]
#[specta::specta]
pub fn payee_rule_save(
    state: State<'_, AppState>,
    id: Option<i64>,
    kind: RuleMatch,
    pattern: String,
    payee: String,
) -> CmdResult<PayeeRule> {
    state.write(|tx| {
        if payee.trim().is_empty() {
            return Err(kansha_core::Error::Invalid("a rule needs a payee".into()));
        }
        let name = settings::tidy_name(tx.conn(), &payee)?;
        let fields = PayeeRuleFields {
            kind,
            pattern,
            payee: payees::find_or_insert(tx, &name)?.id,
        };
        match id {
            Some(id) => payee_rules_repo::update(tx, id, &fields),
            None => payee_rules_repo::insert(tx, &fields),
        }
    })
}

/// Delete a rule; rows it renamed keep their payee (#110).
#[tauri::command]
#[specta::specta]
pub fn payee_rule_delete(state: State<'_, AppState>, id: i64) -> CmdResult<()> {
    state.write(|tx| payee_rules_repo::delete(tx, id))
}

/// After the payee of a card download row is changed in review, the rule
/// to offer for it, or none (#110): nothing is saved here.
#[tauri::command]
#[specta::specta]
pub fn payee_rule_offer(
    state: State<'_, AppState>,
    bank: String,
    payee: String,
) -> CmdResult<Option<RuleOffer>> {
    state.read(|db, _| payee_rules::offer(db.conn(), &bank, &payee))
}
