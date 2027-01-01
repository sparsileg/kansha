//! Account repository (ACCT-100 … ACCT-240).

use rusqlite::{Connection, OptionalExtension, Row, named_params};

use super::Tx;
use super::audit::{self, AuditAction, AuditEntity};
use crate::accounts::{
    Account, AccountFields, AccountId, AccountStatus, AccountType, GroupOrder, InvestmentSettings,
    OtherAssetSettings,
};
use crate::date::Date;
use crate::error::{Error, Result};

const COLUMNS: &str = "id, name, type, account_group, tax_treatment, description, institution,
    account_number, contact_phone, home_url, notes, opening_date, show_in_bar, show_in_list,
    sort_order, interest_rate, credit_limit, account_subtype, cash_mode, linked_cash_account_id,
    mmf_mode, default_lot_method, asset_subtype, linked_liability_account_id, tax_line_out_id,
    tax_line_in_id, status, closed_date, created_at";

fn from_row(r: &Row<'_>) -> rusqlite::Result<Account> {
    let investment = match r.get::<_, Option<crate::accounts::CashMode>>("cash_mode")? {
        Some(cash_mode) => Some(InvestmentSettings {
            subtype: r.get("account_subtype")?,
            cash_mode,
            linked_cash_account: r.get("linked_cash_account_id")?,
            mmf_mode: r.get("mmf_mode")?,
            default_lot_method: r.get("default_lot_method")?,
        }),
        None => None,
    };
    let other_asset = match r.get::<_, Option<crate::accounts::AssetSubtype>>("asset_subtype")? {
        Some(subtype) => Some(OtherAssetSettings {
            subtype,
            linked_liability: r.get("linked_liability_account_id")?,
        }),
        None => None,
    };
    Ok(Account {
        id: r.get("id")?,
        fields: AccountFields {
            name: r.get("name")?,
            account_type: r.get("type")?,
            group: r.get("account_group")?,
            tax_treatment: r.get("tax_treatment")?,
            description: r.get("description")?,
            institution: r.get("institution")?,
            account_number: r.get("account_number")?,
            contact_phone: r.get("contact_phone")?,
            home_url: r.get("home_url")?,
            notes: r.get("notes")?,
            opening_date: r.get("opening_date")?,
            show_in_bar: r.get("show_in_bar")?,
            show_in_list: r.get("show_in_list")?,
            sort_order: r.get("sort_order")?,
            interest_rate: r.get("interest_rate")?,
            credit_limit: r.get("credit_limit")?,
            investment,
            other_asset,
            tax_line_out: r.get("tax_line_out_id")?,
            tax_line_in: r.get("tax_line_in_id")?,
        },
        status: r.get("status")?,
        closed_date: r.get("closed_date")?,
        created_at: r.get("created_at")?,
    })
}

/// Structural checks with readable messages. The schema's CHECKs are the
/// backstop; these catch the same mistakes before SQLite does.
fn validate(f: &AccountFields) -> Result<()> {
    use crate::accounts::{AccountType as T, CashMode};
    let t = f.account_type;
    if f.name.trim().is_empty() {
        return Err(Error::Invalid("account name is required".into()));
    }
    if t.is_investment() != f.investment.is_some() {
        return Err(Error::Invalid(format!(
            "investment settings are {} for a {t} account",
            if t.is_investment() {
                "required"
            } else {
                "not allowed"
            }
        )));
    }
    let linked_mismatch = f.investment.as_ref().is_some_and(|inv| {
        (inv.cash_mode == CashMode::Linked) != inv.linked_cash_account.is_some()
    });
    if linked_mismatch {
        return Err(Error::Invalid(
            "a linked cash account is required exactly when cash mode is linked".into(),
        ));
    }
    if (t == T::OtherAsset) != f.other_asset.is_some() {
        return Err(Error::Invalid(format!(
            "other-asset settings are {} for a {t} account",
            if t == T::OtherAsset {
                "required"
            } else {
                "not allowed"
            }
        )));
    }
    if f.interest_rate.is_some() && !matches!(t, T::Checking | T::Savings | T::MoneyMarket) {
        return Err(Error::Invalid(format!(
            "a {t} account has no interest rate"
        )));
    }
    if f.interest_rate.is_some_and(|r| r.is_negative()) {
        return Err(Error::Invalid("interest rate cannot be negative".into()));
    }
    if f.credit_limit.is_some() && t != T::CreditCard {
        return Err(Error::Invalid(format!("a {t} account has no credit limit")));
    }
    if let Some(limit) = f.credit_limit {
        limit.within_limit()?;
    }
    if f.credit_limit.is_some_and(|m| m.is_negative()) {
        return Err(Error::Invalid("credit limit cannot be negative".into()));
    }
    Ok(())
}

/// Rules that need the linked rows: an investment account's linked cash
/// account is an open checking, savings, cash, or money market account
/// (INV-300); an Other Asset's linked liability is a loan or other
/// liability (ACCT-140). An existing link to a since-closed account may
/// stay (`before`), so other fields can still be edited.
fn validate_links(conn: &Connection, f: &AccountFields, before: Option<&Account>) -> Result<()> {
    use crate::accounts::AccountType as T;
    if let Some(cash) = f.investment.as_ref().and_then(|i| i.linked_cash_account) {
        let linked = get(conn, cash)?;
        if !linked.fields.account_type.is_cash_bearing() {
            return Err(Error::Invalid(format!(
                "linked cash account {:?} must be checking, savings, cash, or money market",
                linked.fields.name
            )));
        }
        let unchanged = before
            .and_then(|b| b.fields.investment.as_ref())
            .is_some_and(|i| i.linked_cash_account == Some(cash));
        if linked.status == AccountStatus::Closed && !unchanged {
            return Err(Error::Invalid(format!(
                "linked cash account {:?} is closed",
                linked.fields.name
            )));
        }
    }
    if let Some(liability) = f.other_asset.as_ref().and_then(|o| o.linked_liability) {
        let linked = get(conn, liability)?;
        if !matches!(linked.fields.account_type, T::Loan | T::OtherLiability) {
            return Err(Error::Invalid(format!(
                "linked liability {:?} must be a loan or other liability account",
                linked.fields.name
            )));
        }
    }
    Ok(())
}

/// Create an account.
pub fn insert(tx: &Tx<'_>, f: &AccountFields) -> Result<Account> {
    validate(f)?;
    validate_links(tx.conn(), f, None)?;
    let inv = f.investment.as_ref();
    let oa = f.other_asset.as_ref();
    tx.conn()
        .execute(
            "INSERT INTO account (name, type, account_group, tax_treatment, description,
             institution, account_number, contact_phone, home_url, notes, opening_date,
             show_in_bar, show_in_list, sort_order, interest_rate, credit_limit,
             account_subtype, cash_mode, linked_cash_account_id, mmf_mode, default_lot_method,
             asset_subtype, linked_liability_account_id, tax_line_out_id, tax_line_in_id,
             created_at)
         VALUES (:name, :type, :grp, :tax, :description, :institution, :number, :phone, :url,
             :notes, :opening, :bar, :list, :sort, :rate, :limit, :subtype, :cash_mode,
             :linked_cash, :mmf, :lot, :asset_subtype, :linked_liability, :tax_out, :tax_in,
             :created_at)",
            named_params! {
                ":name": f.name.trim(),
                ":type": f.account_type,
                ":grp": f.group,
                ":tax": f.tax_treatment,
                ":description": f.description,
                ":institution": f.institution,
                ":number": f.account_number,
                ":phone": f.contact_phone,
                ":url": f.home_url,
                ":notes": f.notes,
                ":opening": f.opening_date,
                ":bar": f.show_in_bar,
                ":list": f.show_in_list,
                ":sort": f.sort_order,
                ":rate": f.interest_rate,
                ":limit": f.credit_limit,
                ":subtype": inv.and_then(|i| i.subtype.as_deref()),
                ":cash_mode": inv.map(|i| i.cash_mode),
                ":linked_cash": inv.and_then(|i| i.linked_cash_account),
                ":mmf": inv.map(|i| i.mmf_mode),
                ":lot": inv.map(|i| i.default_lot_method),
                ":asset_subtype": oa.map(|o| o.subtype),
                ":linked_liability": oa.and_then(|o| o.linked_liability),
                ":tax_out": f.tax_line_out,
                ":tax_in": f.tax_line_in,
                ":created_at": tx.now(),
            },
        )
        .map_err(|e| taken_or(e, "account", &f.name))?;
    let account = get(tx.conn(), AccountId(tx.conn().last_insert_rowid()))?;
    audit::record::<(), _>(
        tx,
        AuditEntity::Account,
        account.id.0,
        AuditAction::Create,
        None,
        Some(&account),
    )?;
    Ok(account)
}

/// One account by ID.
pub fn get(conn: &Connection, id: AccountId) -> Result<Account> {
    find(conn, id)?.ok_or(Error::NotFound {
        entity: "account",
        id: id.0,
    })
}

/// One account by ID, or `None`.
pub fn find(conn: &Connection, id: AccountId) -> Result<Option<Account>> {
    let sql = format!("SELECT {COLUMNS} FROM account WHERE id = ?1");
    Ok(conn
        .prepare_cached(&sql)?
        .query_row([id], from_row)
        .optional()?)
}

/// All accounts, open and closed, in display order (group, sort order, name).
pub fn list(conn: &Connection) -> Result<Vec<Account>> {
    let sql = format!(
        "SELECT {COLUMNS} FROM account ORDER BY account_group, sort_order, name COLLATE NOCASE, id"
    );
    let mut stmt = conn.prepare_cached(&sql)?;
    let rows = stmt.query_map([], from_row)?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Whether an account's type may change from `a` to `b` (ACCT-010): only
/// between Checking and Savings, which follow the same rules.
fn type_may_change(a: AccountType, b: AccountType) -> bool {
    let bank = |t| matches!(t, AccountType::Checking | AccountType::Savings);
    a == b || (bank(a) && bank(b))
}

/// Replace an account's editable fields. The account type is fixed at
/// creation, except between Checking and Savings.
pub fn update(tx: &Tx<'_>, id: AccountId, f: &AccountFields) -> Result<Account> {
    validate(f)?;
    let before = get(tx.conn(), id)?;
    validate_links(tx.conn(), f, Some(&before))?;
    if !type_may_change(before.fields.account_type, f.account_type) {
        return Err(Error::Invalid(format!(
            "account type cannot change ({} to {})",
            before.fields.account_type, f.account_type
        )));
    }
    // Where an investment account's cash went is part of its history
    // (INV-300): fixed once it has investment transactions.
    let cash_of = |a: &AccountFields| {
        a.investment
            .as_ref()
            .map(|i| (i.cash_mode, i.linked_cash_account))
    };
    if cash_of(&before.fields) != cash_of(f) && super::invest::has_transactions(tx.conn(), id)? {
        return Err(Error::Invalid(format!(
            "{:?} has investment transactions; its cash handling cannot change",
            before.fields.name
        )));
    }
    let inv = f.investment.as_ref();
    let oa = f.other_asset.as_ref();
    tx.conn().execute(
        "UPDATE account SET name = :name, type = :type, account_group = :grp, tax_treatment = :tax,
             description = :description, institution = :institution, account_number = :number,
             contact_phone = :phone, home_url = :url, notes = :notes, opening_date = :opening,
             show_in_bar = :bar, show_in_list = :list, sort_order = :sort, interest_rate = :rate,
             credit_limit = :limit, account_subtype = :subtype, cash_mode = :cash_mode,
             linked_cash_account_id = :linked_cash, mmf_mode = :mmf, default_lot_method = :lot,
             asset_subtype = :asset_subtype, linked_liability_account_id = :linked_liability,
             tax_line_out_id = :tax_out, tax_line_in_id = :tax_in
         WHERE id = :id",
        named_params! {
            ":id": id,
            ":name": f.name.trim(),
            ":type": f.account_type,
            ":grp": f.group,
            ":tax": f.tax_treatment,
            ":description": f.description,
            ":institution": f.institution,
            ":number": f.account_number,
            ":phone": f.contact_phone,
            ":url": f.home_url,
            ":notes": f.notes,
            ":opening": f.opening_date,
            ":bar": f.show_in_bar,
            ":list": f.show_in_list,
            ":sort": f.sort_order,
            ":rate": f.interest_rate,
            ":limit": f.credit_limit,
            ":subtype": inv.and_then(|i| i.subtype.as_deref()),
            ":cash_mode": inv.map(|i| i.cash_mode),
            ":linked_cash": inv.and_then(|i| i.linked_cash_account),
            ":mmf": inv.map(|i| i.mmf_mode),
            ":lot": inv.map(|i| i.default_lot_method),
            ":asset_subtype": oa.map(|o| o.subtype),
            ":linked_liability": oa.and_then(|o| o.linked_liability),
            ":tax_out": f.tax_line_out,
            ":tax_in": f.tax_line_in,
        },
    )
    .map_err(|e| taken_or(e, "account", &f.name))?;
    let after = get(tx.conn(), id)?;
    if after != before {
        audit::record(
            tx,
            AuditEntity::Account,
            id.0,
            AuditAction::Update,
            Some(&before),
            Some(&after),
        )?;
    }
    Ok(after)
}

/// Arrange the account list (ACCT-240): each listed account goes to its
/// group, and takes its place in the whole arrangement as `sort_order`
/// (0, 1, 2, …), so a list section showing two groups (Assets & Debt)
/// keeps its order: list its runs of each group in turn. Accounts not
/// listed keep theirs. Only the accounts that change are written, each
/// with its audit entry.
pub fn arrange(tx: &Tx<'_>, groups: &[GroupOrder]) -> Result<Vec<Account>> {
    let mut seen = std::collections::HashSet::new();
    let mut place: i64 = 0;
    for g in groups {
        for id in &g.accounts {
            if !seen.insert(*id) {
                return Err(Error::Invalid(format!("account {} is listed twice", id.0)));
            }
            let a = get(tx.conn(), *id)?;
            if a.fields.group != g.group || a.fields.sort_order != place {
                let mut f = a.fields;
                f.group = g.group;
                f.sort_order = place;
                update(tx, *id, &f)?;
            }
            place += 1;
        }
    }
    list(tx.conn())
}

/// Mark an account closed as of `date`. Callers use
/// `ledger::close_account`, which applies the ACCT-210 rules first.
pub fn close(tx: &Tx<'_>, id: AccountId, date: Date) -> Result<Account> {
    set_status(tx, id, AccountStatus::Closed, Some(date))
}

/// Reopen a closed account.
pub fn reopen(tx: &Tx<'_>, id: AccountId) -> Result<Account> {
    set_status(tx, id, AccountStatus::Open, None)
}

fn set_status(
    tx: &Tx<'_>,
    id: AccountId,
    status: AccountStatus,
    closed_date: Option<Date>,
) -> Result<Account> {
    let before = get(tx.conn(), id)?;
    if before.status == status {
        return Err(Error::Invalid(format!(
            "account {:?} is already {status}",
            before.fields.name
        )));
    }
    tx.conn().execute(
        "UPDATE account SET status = ?2, closed_date = ?3 WHERE id = ?1",
        rusqlite::params![id, status, closed_date],
    )?;
    let after = get(tx.conn(), id)?;
    let action = match status {
        AccountStatus::Closed => AuditAction::Close,
        AccountStatus::Open => AuditAction::Reopen,
    };
    audit::record(
        tx,
        AuditEntity::Account,
        id.0,
        action,
        Some(&before),
        Some(&after),
    )?;
    Ok(after)
}

/// Delete an account that nothing references (ACCT-220). An account with
/// postings, schedules, lots, or links from other accounts is `InUse`;
/// close it instead.
pub fn delete(tx: &Tx<'_>, id: AccountId) -> Result<()> {
    let before = get(tx.conn(), id)?;
    tx.conn()
        .execute("DELETE FROM account WHERE id = ?1", [id])
        .map_err(|e| in_use_or(e.into(), "account", &before.fields.name))?;
    super::reports::saved_replace_id(tx, crate::reports::FilterList::Accounts, id.0, None)?;
    super::spending::replace_id(tx, crate::reports::FilterList::Accounts, id.0, None)?;
    audit::record::<_, ()>(
        tx,
        AuditEntity::Account,
        id.0,
        AuditAction::Delete,
        Some(&before),
        None,
    )?;
    Ok(())
}

/// Map a foreign-key failure on DELETE to [`Error::InUse`], naming the
/// record.
pub(super) fn in_use_or(e: Error, entity: &'static str, name: &str) -> Error {
    match e {
        Error::Constraint(msg) if msg.contains("FOREIGN KEY") => Error::InUse {
            entity,
            name: name.to_string(),
        },
        other => other,
    }
}

/// Map a unique-name failure on a write to a message that says so.
pub(super) fn taken_or(e: rusqlite::Error, entity: &str, name: &str) -> Error {
    match Error::from(e) {
        Error::Constraint(msg) if msg.contains("UNIQUE") && msg.contains(".name") => {
            Error::Invalid(format!("another {entity} is named “{}”", name.trim()))
        }
        other => other,
    }
}
