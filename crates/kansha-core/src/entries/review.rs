//! Receiving and reviewing entries (CLI-040).
//!
//! [`receive`] reads a file whole or not at all and skips entries whose
//! id was seen before. [`pending`] lists what waits, each name checked
//! against the book. [`approve`] turns entries into ordinary
//! transactions (one undo for all of them, UI-060); [`reject`] sets them
//! aside. Approved and rejected entries stay, so their ids keep a file
//! sent twice from adding anything.
//!
//! An entry of amount A posts −A to its account and +A to its category
//! (each split line its share): spending lowers a bank account and
//! raises a credit card's balance owed (spec §18 signs). A refund is the
//! same with A negative.

use std::collections::HashMap;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::format::{self, Dates, EntryFile, LineError, Spend};
use super::names::Names;
use crate::accounts::{AccountId, AccountStatus, AccountType};
use crate::categories::{CategoryId, CategoryKind};
use crate::date::{Date, Timestamp};
use crate::error::{Error, Result};
use crate::ledger::{self, Entry, EntryLine, Target, TxnId};
use crate::money::Money;
use crate::persistence::entries::{
    self as repo, EntrySource, NewEntryFile, NewPending, PendingEntry, PendingFields, PendingSplit,
    PendingStatus,
};
use crate::persistence::{Tx, accounts, categories, payees};
use crate::undo::{self, Created, Undo};

/// The account types entries may name: the spending accounts (CAL-040).
pub const SPENDING_TYPES: [AccountType; 4] = [
    AccountType::Checking,
    AccountType::Savings,
    AccountType::Cash,
    AccountType::CreditCard,
];

/// The names entries may use in this book, with their IDs: open
/// spending accounts and visible expense categories (CLI-020).
#[derive(Debug, Clone, Default)]
pub struct BookNames {
    pub names: Names,
    accounts: HashMap<String, AccountId>,
    categories: HashMap<String, CategoryId>,
}

impl BookNames {
    fn account_id(&self, name: &str) -> Option<AccountId> {
        self.accounts.get(name).copied()
    }

    fn category_id(&self, path: &str) -> Option<CategoryId> {
        self.categories.get(path).copied()
    }
}

/// Read the book's names.
pub fn book_names(conn: &Connection) -> Result<BookNames> {
    let mut out = BookNames::default();
    for a in accounts::list(conn)? {
        if a.status == AccountStatus::Open
            && SPENDING_TYPES.contains(&a.fields.account_type)
            && !out.accounts.contains_key(&a.fields.name)
        {
            out.names.accounts.push(a.fields.name.clone());
            out.accounts.insert(a.fields.name.clone(), a.id);
        }
    }
    let mut paths: HashMap<CategoryId, (String, bool)> = HashMap::new();
    for c in categories::list(conn)? {
        let (path, hidden) = match c.fields.parent.and_then(|p| paths.get(&p)) {
            Some((parent, hidden)) => (format!("{parent}:{}", c.fields.name), *hidden),
            None => (c.fields.name.clone(), false),
        };
        let hidden = hidden || c.fields.hidden;
        if c.fields.kind == CategoryKind::Expense && c.system.is_none() && !hidden {
            out.names.categories.push(path.clone());
            out.categories.insert(path.clone(), c.id);
        }
        paths.insert(c.id, (path, hidden));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Receiving
// ---------------------------------------------------------------------------

/// What [`receive`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Received {
    pub file_name: String,
    /// Entries added for review.
    pub added: u32,
    /// Entries skipped: their id was received before.
    pub skipped: u32,
}

/// A file that could not be received: every bad line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Refused {
    pub file_name: String,
    pub errors: Vec<LineError>,
}

/// Parse a file of entries read by the app (ISO dates only). Not UTF-8
/// is an error too.
pub fn parse_file(file_name: &str, bytes: &[u8]) -> std::result::Result<EntryFile, Refused> {
    let refused = |errors| Refused {
        file_name: file_name.to_string(),
        errors,
    };
    let text = std::str::from_utf8(bytes)
        .map_err(|_| refused(vec![LineError::new(0, "the file is not UTF-8 text")]))?;
    format::parse_entries(text, Dates::Iso).map_err(refused)
}

/// SHA-256 of a file, hex.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Add a parsed file's entries for review, skipping ids seen before.
/// Entries without an id get one made from the file, so the same file
/// received again adds nothing. Records the file only when something
/// is added. Runs with origin `system` (CLI-070).
pub fn receive(
    tx: &Tx<'_>,
    file_name: &str,
    bytes: &[u8],
    file: &EntryFile,
    source: EntrySource,
    archive_path: Option<String>,
) -> Result<Received> {
    let mut file = file.clone();
    format::derive_missing_ids(&mut file);
    let mut fresh = Vec::new();
    let mut skipped = 0u32;
    for e in &file.entries {
        let uid = match &e.id {
            Some(id) => id.clone(),
            None => format::new_id()?,
        };
        if repo::uid_seen(tx.conn(), &uid)? {
            skipped += 1;
            continue;
        }
        let (category_name, splits) = match &e.spend {
            Spend::Category(c) => (Some(c.clone()), Vec::new()),
            Spend::Split(lines) => (
                None,
                lines
                    .iter()
                    .enumerate()
                    .map(|(i, l)| PendingSplit {
                        line_no: i64::try_from(i + 1).unwrap_or(i64::MAX),
                        amount: l.amount,
                        category_name: l.category.clone(),
                        memo: l.memo.clone(),
                    })
                    .collect(),
            ),
        };
        fresh.push(NewPending {
            line_no: i64::from(e.line),
            uid,
            date: e.date,
            payee: e.payee.clone(),
            amount: e.amount,
            account_name: e.account.clone(),
            category_name,
            memo: e.memo.clone(),
            splits,
            bank_row: None,
        });
    }
    let added = u32::try_from(fresh.len()).unwrap_or(u32::MAX);
    if !fresh.is_empty() {
        let file_id = repo::insert_file(
            tx,
            &NewEntryFile {
                file_name: file_name.to_string(),
                sha256: sha256_hex(bytes),
                sender: file.from.clone().unwrap_or_default(),
                source,
                archive_path,
                entry_count: i64::from(added),
                import_batch_id: None,
            },
        )?;
        for p in &fresh {
            repo::insert(tx, file_id, p)?;
        }
    }
    Ok(Received {
        file_name: file_name.to_string(),
        added,
        skipped,
    })
}

// ---------------------------------------------------------------------------
// Review
// ---------------------------------------------------------------------------

/// A name as given, and as found in the book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct NameCheck {
    pub given: String,
    /// The book's spelling; `None` when it did not resolve.
    pub resolved: Option<String>,
    /// Why not, with close matches.
    pub error: Option<String>,
}

impl NameCheck {
    fn account(names: &Names, given: &str) -> NameCheck {
        Self::from(given, names.resolve_account(given))
    }

    /// A category, a transfer (`[Account]`), or nothing chosen yet.
    fn category(names: &Names, given: &str) -> NameCheck {
        if given.trim().is_empty() {
            return NameCheck {
                given: String::new(),
                resolved: None,
                error: Some("no category yet: Edit to choose one".into()),
            };
        }
        match transfer_name(given) {
            Some(a) => Self::from(given, names.resolve_account(a).map(|a| format!("[{a}]"))),
            None => Self::from(given, names.resolve_category(given)),
        }
    }

    fn from(given: &str, r: std::result::Result<String, super::NameError>) -> NameCheck {
        match r {
            Ok(name) => NameCheck {
                given: given.to_string(),
                resolved: Some(name),
                error: None,
            },
            Err(e) => NameCheck {
                given: given.to_string(),
                resolved: None,
                error: Some(e.to_string()),
            },
        }
    }

    fn ok(&self) -> bool {
        self.resolved.is_some()
    }
}

/// The account a category box's `[Account]` names: a transfer.
pub fn transfer_name(s: &str) -> Option<&str> {
    s.trim().strip_prefix('[')?.strip_suffix(']').map(str::trim)
}

/// A split line for review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SplitView {
    pub amount: Money,
    pub category: NameCheck,
    pub memo: String,
}

/// A pending entry for review, its names checked against the book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingView {
    pub id: i64,
    pub sender: String,
    pub source: EntrySource,
    pub file_name: String,
    pub received_at: Timestamp,
    pub date: Date,
    pub payee: String,
    /// What was spent; negative for a refund.
    pub amount: Money,
    pub account: NameCheck,
    /// `None` for a split. A download's row comes with none chosen
    /// (`given` empty, not resolved).
    pub category: Option<NameCheck>,
    pub splits: Vec<SplitView>,
    pub memo: String,
    /// Every name resolved: it can be approved as it is.
    pub ready: bool,
    /// The bank's id of a download's row (MIG-207).
    pub fitid: Option<String>,
    /// A download row's name as the bank spelled it (#110): shown when a
    /// renaming rule changed the payee, and the start of a rule when the
    /// payee is changed here.
    pub bank_name: Option<String>,
}

fn view(names: &Names, e: &PendingEntry) -> PendingView {
    let account = NameCheck::account(names, &e.account_name);
    let category = e
        .category_name
        .as_deref()
        .map(|c| NameCheck::category(names, c));
    let splits: Vec<SplitView> = e
        .splits
        .iter()
        .map(|s| SplitView {
            amount: s.amount,
            category: NameCheck::category(names, &s.category_name),
            memo: s.memo.clone(),
        })
        .collect();
    let ready = account.ok()
        && category.as_ref().is_none_or(NameCheck::ok)
        && splits.iter().all(|s| s.category.ok());
    PendingView {
        id: e.id,
        sender: e.sender.clone(),
        source: e.source,
        file_name: e.file_name.clone(),
        received_at: e.received_at,
        date: e.date,
        payee: e.payee.clone(),
        amount: e.amount,
        account,
        category,
        splits,
        memo: e.memo.clone(),
        ready,
        fitid: e.bank_row.as_ref().map(|b| b.fitid.clone()),
        bank_name: e.bank_row.as_ref().and_then(|b| b.name.clone()),
    }
}

/// The review list's order: by account (as the book spells it), then as
/// received.
fn by_account(views: &mut [PendingView]) {
    views.sort_by_cached_key(|v| {
        (
            v.account
                .resolved
                .clone()
                .unwrap_or_else(|| v.account.given.clone())
                .to_lowercase(),
            v.id,
        )
    });
}

/// Entries waiting for review, by account, oldest first in each.
pub fn pending(conn: &Connection) -> Result<Vec<PendingView>> {
    let names = book_names(conn)?.names;
    let mut out: Vec<PendingView> = repo::pending(conn)?
        .iter()
        .map(|e| view(&names, e))
        .collect();
    by_account(&mut out);
    Ok(out)
}

/// The review list with the names a fix may choose from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PendingList {
    pub entries: Vec<PendingView>,
    /// Open spending accounts, as spelled in the book.
    pub accounts: Vec<String>,
    /// Visible expense categories, full paths, then the open spending
    /// accounts as transfers (`[Checking]`).
    pub categories: Vec<String>,
}

/// [`pending`] with the book's names.
pub fn pending_list(conn: &Connection) -> Result<PendingList> {
    let names = book_names(conn)?.names;
    let mut entries: Vec<PendingView> = repo::pending(conn)?
        .iter()
        .map(|e| view(&names, e))
        .collect();
    by_account(&mut entries);
    let mut categories = names.categories;
    categories.extend(names.accounts.iter().map(|a| format!("[{a}]")));
    Ok(PendingList {
        entries,
        accounts: names.accounts,
        categories,
    })
}

/// How many entries wait for review.
pub fn pending_count(conn: &Connection) -> Result<i64> {
    repo::pending_count(conn)
}

/// A change to a pending entry made in review: one category, or split
/// lines that add up to the amount.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryEdit {
    pub date: Date,
    pub payee: String,
    pub amount: Money,
    pub account: String,
    /// `None` for a split.
    pub category: Option<String>,
    pub memo: String,
    /// A split's lines, in order; empty for one category.
    pub splits: Vec<SplitEdit>,
}

/// A split line as edited in review, signed as the entry's amount.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SplitEdit {
    pub amount: Money,
    /// A category, or a transfer (`[Account]`).
    pub category: String,
    pub memo: String,
}

fn pending_only(e: &PendingEntry) -> Result<()> {
    if e.status != PendingStatus::Pending {
        return Err(Error::Invalid(format!(
            "this entry was already {}",
            e.status.as_str()
        )));
    }
    Ok(())
}

/// The edited lines, checked: each with an amount and a category, adding
/// up to the entry's amount.
fn split_lines(edit: &EntryEdit) -> Result<Vec<PendingSplit>> {
    let mut out = Vec::with_capacity(edit.splits.len());
    for (i, s) in edit.splits.iter().enumerate() {
        let bad = |what: &str| Error::Invalid(format!("split line {}: {what}", i + 1));
        if s.amount.is_zero() {
            return Err(bad("the amount is zero"));
        }
        if s.category.trim().is_empty() {
            return Err(bad("the category is empty"));
        }
        out.push(PendingSplit {
            line_no: i64::try_from(i + 1).unwrap_or(i64::MAX),
            amount: s.amount,
            category_name: s.category.trim().to_string(),
            memo: s.memo.trim().to_string(),
        });
    }
    let left = ledger::split_remainder(edit.amount, out.iter().map(|s| s.amount))?;
    if !left.is_zero() {
        return Err(Error::Invalid(format!(
            "split lines must add up to the total (remainder {left})"
        )));
    }
    Ok(out)
}

/// Change a pending entry before approving it. A plain entry may become
/// a split and a split a plain entry; one line alone is its category,
/// not a split.
pub fn edit(tx: &Tx<'_>, id: i64, edit: &EntryEdit) -> Result<PendingView> {
    let e = repo::get(tx.conn(), id)?;
    pending_only(&e)?;
    let payee = edit.payee.trim();
    if payee.is_empty() {
        return Err(Error::Invalid("the payee is empty".into()));
    }
    if edit.amount.is_zero() {
        return Err(Error::Invalid("the amount is zero".into()));
    }
    let mut memo = edit.memo.clone();
    let (category_name, splits) = if edit.splits.is_empty() {
        let category = edit
            .category
            .as_deref()
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .ok_or_else(|| Error::Invalid("the category is empty".into()))?;
        (Some(category.to_string()), Vec::new())
    } else if edit.category.is_some() {
        return Err(Error::Invalid(
            "an entry has one category or split lines, not both".into(),
        ));
    } else {
        let lines = split_lines(edit)?;
        match lines.as_slice() {
            // Its memo becomes the entry's, unless both have one.
            [one] if one.memo.is_empty() || memo.trim().is_empty() => {
                if !one.memo.is_empty() {
                    memo = one.memo.clone();
                }
                (Some(one.category_name.clone()), Vec::new())
            }
            _ => (None, lines),
        }
    };
    let fields = PendingFields {
        date: edit.date,
        payee: payee.to_string(),
        amount: edit.amount,
        account_name: edit.account.trim().to_string(),
        category_name,
        memo,
        splits,
    };
    let after = repo::update(tx, id, &fields)?;
    Ok(view(&book_names(tx.conn())?.names, &after))
}

/// The register entry a pending entry becomes, its names resolved.
fn to_entry(book: &BookNames, e: &PendingEntry) -> Result<Entry> {
    let unresolved = |what: String| Error::Invalid(format!("{what}; fix it before approving"));
    let account_name = book
        .names
        .resolve_account(&e.account_name)
        .map_err(|x| unresolved(x.to_string()))?;
    let account = book
        .account_id(&account_name)
        .ok_or_else(|| unresolved(format!("no account “{account_name}”")))?;
    let parts: Vec<(&str, Money, &str)> = match &e.category_name {
        Some(c) => vec![(c.as_str(), e.amount, "")],
        None => e
            .splits
            .iter()
            .map(|s| (s.category_name.as_str(), s.amount, s.memo.as_str()))
            .collect(),
    };
    let neg = |m: Money| m.checked_neg().ok_or(Error::Overflow("entries::to_entry"));
    let mut entry = Entry::new(account, e.date, neg(e.amount)?);
    entry.memo = e.memo.clone();
    // The bank posted a download's row (MIG-207).
    if e.bank_row.is_some() {
        entry.cleared = ledger::Cleared::Cleared;
    }
    for (name, amount, memo) in parts {
        if name.trim().is_empty() {
            return Err(unresolved("no category is chosen".into()));
        }
        let target = match transfer_name(name) {
            Some(other) => {
                let other = book
                    .names
                    .resolve_account(other)
                    .map_err(|x| unresolved(x.to_string()))?;
                let id = book
                    .account_id(&other)
                    .ok_or_else(|| unresolved(format!("no account “{other}”")))?;
                if id == account {
                    return Err(unresolved(format!("a transfer from “{other}” to itself")));
                }
                Target::Account(id)
            }
            None => {
                let path = book
                    .names
                    .resolve_category(name)
                    .map_err(|x| unresolved(x.to_string()))?;
                Target::Category(
                    book.category_id(&path)
                        .ok_or_else(|| unresolved(format!("no category “{path}”")))?,
                )
            }
        };
        let mut line = EntryLine::new(target, neg(amount)?);
        line.memo = memo.to_string();
        entry.lines.push(line);
    }
    Ok(entry)
}

/// What [`approve`] did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Approved {
    /// The new transactions, in the order of the entries given.
    pub txns: Vec<TxnId>,
    /// The account of the first one, to open it in its register.
    pub account: Option<AccountId>,
}

/// Approve entries: each becomes an ordinary transaction (source
/// manual), its payee created if new. All or none. Returns the undo
/// for all of them (UI-060).
pub fn approve(tx: &Tx<'_>, ids: &[i64]) -> Result<(Approved, Option<Undo>)> {
    if ids.is_empty() {
        return Err(Error::Invalid("no entries to approve".into()));
    }
    let book = book_names(tx.conn())?;
    let mut txns = Vec::with_capacity(ids.len());
    let mut created = Vec::new();
    let mut account = None;
    for &id in ids {
        let e = repo::get(tx.conn(), id)?;
        pending_only(&e)?;
        let mut entry = to_entry(&book, &e)?;
        let payee = match payees::find_by_name(tx.conn(), &e.payee)? {
            Some(p) => p,
            None => {
                let p = payees::find_or_insert(tx, &e.payee)?;
                created.push(Created::Payee(p.id));
                p
            }
        };
        entry.payee = Some(payee.id);
        account.get_or_insert(entry.account);
        let txn = ledger::create_entry(tx, &entry)?;
        repo::set_status(tx, id, PendingStatus::Approved, Some(txn.id))?;
        txns.push(txn.id);
    }
    let label = if ids.len() == 1 {
        "Approve entry"
    } else {
        "Approve entries"
    };
    let u = undo::created_txns(tx.conn(), &txns, label)?
        .map(|u| u.with_created(created).with_pending(ids.to_vec()));
    Ok((Approved { txns, account }, u))
}

/// Set entries aside: they stay recorded, so their ids are not taken
/// again, and never reach the ledger.
pub fn reject(tx: &Tx<'_>, ids: &[i64]) -> Result<((), Option<Undo>)> {
    for &id in ids {
        let e = repo::get(tx.conn(), id)?;
        pending_only(&e)?;
        repo::set_status(tx, id, PendingStatus::Rejected, None)?;
    }
    // Undo puts them back as waiting (#116, UI-060).
    Ok(((), crate::undo::rejected(tx.conn(), ids, "Reject")?))
}

/// Put approved entries back as pending (undo of [`approve`], after its
/// transactions were removed), or rejected ones (undo of [`reject`]).
pub(crate) fn unapprove(tx: &Tx<'_>, ids: &[i64]) -> Result<()> {
    for &id in ids {
        repo::set_status(tx, id, PendingStatus::Pending, None)?;
    }
    Ok(())
}
