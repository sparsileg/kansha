//! Bank and card downloads into the review list (MIG-207, CLI-040): the
//! rows of an OFX or QFX statement of a credit card, checking or savings
//! account become pending entries with no category chosen, to be
//! categorized and approved in File > Review Entries…. Nothing reaches
//! the ledger before approval.
//!
//! Each statement goes to an account of its kind, a card's to a credit
//! card and any other to checking, savings or money market (#131): the one chosen,
//! else the one chosen for it last time, else the one whose account
//! number ends in the same four digits. A row received before for that
//! statement account is skipped once its entry was approved, rejected,
//! or matched; one still waiting in review is not added again but is
//! matched anew, and a match takes its entry out of review. A row is
//! known by the bank's date, amount and name for it, counted (#118): of
//! two equal charges with one received before, one is new. The bank's
//! `FITID` is kept but decides nothing: some banks number the rows of
//! each file anew.
//! The import is one batch (MIG-080), archived (MIG-170); rolling it
//! back removes its entries and the transactions approved from them.
//!
//! An entry of amount A posts −A to its account (CLI-040): a charge
//! (`TRNAMT` −42.17) is A = 42.17 spent, a payment to a card or a
//! deposit (`TRNAMT` +250) is A = −250.
//!
//! A payment from checking to a card, or a move to savings, is one
//! transfer with a row in each account's download (#131): the second
//! row matches the transaction the first one brought in. A bank row
//! holds only its own account's side.
//!
//! Matching runs first (#107): a row matches a transaction in the same
//! account whose posting there equals `TRNAMT` (a split entry by its
//! total), dated within the match window (10 days unless set; the last
//! set is kept for the book), reconciled or not, and not tied already to
//! a row of that account's downloads. A check's number counts (#131):
//! an entry with that number and amount comes first, up to 180 days
//! before the row, since a check may be cashed late, and one with
//! another number does not match. Of several, the closest
//! date wins, then the earliest entered; each transaction takes one row.
//! The match marks an unmarked posting cleared, leaves a reconciled one
//! as it is, and records the row, so it is not
//! received again; no entry goes to review, and no amount changes. A
//! transaction on the row's date whose payee shares a word with the
//! row's name but whose amount differs is a near match: shown, never
//! taken unless chosen, and changed to the bank's amount only when
//! chosen so (not a split or reconciled entry). Rolling the import back
//! puts each matched posting's cleared status back as it was, and an
//! amount changed back unless changed again since.
//!
//! The preview also lists the account's unmarked entries within
//! the rows' dates that no row matches; the result offers Reconcile
//! with each statement's `LEDGERBAL` as of `DTASOF`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::ofx::{self, OfxFile, OfxStatement, OfxTxn};
use super::{ArchiveTarget, ImportNote, write_archive};
use crate::accounts::{AccountId, AccountStatus, AccountType};
use crate::date::{Clock, Date, Timestamp};
use crate::entries::format::new_id;
use crate::error::{Error, Result};
use crate::files::sha256_hex;
use crate::ledger::{self, Cleared, Entry, TxnId, TxnStatus};
use crate::money::Money;
use crate::payee_rules;
use crate::persistence::entries::{
    self as repo, BankRow, EntrySource, HeldRow, MatchCandidate, NewEntryFile, NewPending,
    PendingStatus,
};
use crate::persistence::{Db, accounts, imports, ledger as ledger_repo, settings};

/// The match window, in days either side, unless one was set (#107).
pub const DEFAULT_MATCH_DAYS: u32 = 10;
/// The widest match window allowed.
pub const MAX_MATCH_DAYS: u32 = 30;
const MATCH_DAYS_KEY: &str = "import.ofx.match_days";
/// How long before its row a check with the same number and amount may
/// have been written (#131).
const CHECK_DAYS: u64 = 180;

/// The import's answers: by statement key, the account its rows go to;
/// `None` leaves the statement out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankOptions {
    pub accounts: BTreeMap<String, Option<AccountId>>,
    /// By statement key, then the row's [`BankRowPreview::fitid`]: a match or review
    /// chosen in place of what matching found (#107).
    #[serde(default)]
    pub rows: BTreeMap<String, BTreeMap<String, RowChoice>>,
    /// The match window in days, 0 to [`MAX_MATCH_DAYS`]; `None` for
    /// the book's last one, else [`DEFAULT_MATCH_DAYS`].
    #[serde(default)]
    pub days: Option<u32>,
}

/// A row's fate as chosen (#107).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RowChoice {
    /// Match this transaction: one of the row's candidates or near
    /// matches.
    Match(TxnId),
    /// Match this near match and change its amount to the row's: not
    /// a split entry, not a reconciled one.
    Update(TxnId),
    /// Send the row to review, matched or not.
    Review,
}

/// What importing does with a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RowFate {
    /// Received before and approved, rejected, or matched:
    /// skipped.
    Seen,
    /// Received before and still waiting in Review entries, matching
    /// nothing now: left there, not added again.
    InReview,
    /// Received before and approved, its transaction since deleted
    /// (#116): skipped, unless [`RowChoice::Review`] adds it again.
    Deleted,
    /// Matched to a transaction in the register: that one is cleared.
    Matched,
    /// Added to Review entries.
    Review,
}

/// A transaction in the account that a row matches or may match.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct MatchEntry {
    pub txn: TxnId,
    pub date: Date,
    pub payee: String,
    /// Its posting to the account (ledger sign: a charge is negative).
    pub amount: Money,
    /// Split into more than one category or transfer: its amount is
    /// never changed to the bank's.
    pub split: bool,
    /// Its posting to the account is reconciled.
    pub reconciled: bool,
    /// Its check number; empty when none.
    pub check_num: String,
}

/// One row of a statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankRowPreview {
    /// The bank's id of the row, made different when the file gives one
    /// id to two charges: names the row within this file only.
    pub fitid: String,
    pub date: Date,
    pub name: String,
    /// `TRNAMT`: the account's posting (a charge is negative).
    pub amount: Money,
    /// The check's number (#131); empty for any other row.
    pub check_num: String,
    pub fate: RowFate,
    /// The transaction it matches.
    pub txn: Option<MatchEntry>,
    /// Transactions of the same amount within the match window, not
    /// taken by another row: the check's own number first, then the
    /// closest date.
    pub candidates: Vec<MatchEntry>,
    /// More than one transaction could match it: check the one taken.
    pub several: bool,
    /// Transactions on its date with a payee like its name but another
    /// amount, not taken by another row: a slip in the amount typed?
    pub near: Vec<MatchEntry>,
    /// Its fate was chosen in [`BankOptions::rows`].
    pub chosen: bool,
    /// Matched with its amount changed to the row's
    /// ([`RowChoice::Update`]).
    pub update: bool,
    /// It waits in Review entries from an earlier download.
    pub in_review_before: bool,
    /// Approved from an earlier download, its transaction since deleted
    /// (#116): skipped ([`RowFate::Deleted`]) unless chosen for review.
    pub deleted: bool,
    /// That earlier entry, when chosen for review: it gives up the row.
    #[serde(skip)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub again: Option<i64>,
    /// Its entry still waiting in review from an earlier download.
    #[serde(skip)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub waiting: Option<i64>,
    /// The transaction it was matched to or approved as before.
    #[serde(skip)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub decided: Option<TxnId>,
}

/// An entry waiting in Review entries that repeats a row handled or
/// waiting already (#118): the bank had given the charge another id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RepeatEntry {
    #[serde(skip)]
    #[cfg_attr(feature = "specta", specta(skip))]
    pub id: i64,
    pub date: Date,
    pub payee: String,
    /// The bank's `TRNAMT` (a charge is negative).
    pub amount: Money,
}

/// How a statement's account was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum BankMatch {
    /// Chosen in this import.
    Chosen,
    /// Chosen for this statement account before.
    Remembered,
    /// The only account of its kind whose number ends in the same digits.
    Number,
    /// Several end in them: choose one.
    Several,
    /// None does: choose one.
    None,
    /// Left out in this import.
    Skipped,
}

/// An account the rows may go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StatementAccount {
    pub id: AccountId,
    pub name: String,
    /// The account number's last four digits; empty when none is kept.
    pub last4: String,
    /// A credit card, for card statements; else checking, savings or money
    /// market.
    pub card: bool,
}

/// One statement of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankStatementPreview {
    /// What [`BankOptions::accounts`] is keyed by.
    pub key: String,
    pub last4: String,
    /// `CREDITCARD`, `CREDITLINE`, `CHECKING`, …
    pub acct_type: String,
    /// A card's statement: it goes to a credit card account.
    pub card: bool,
    pub account: Option<AccountId>,
    pub found: BankMatch,
    pub rows: i64,
    /// Rows to add for review.
    pub new: i64,
    /// Rows matched to transactions in the register (#107).
    pub matched: i64,
    /// Rows for review with a near match.
    pub near: i64,
    /// Matched rows that more than one transaction could match.
    pub several: i64,
    /// Rows still waiting in review from before, left there.
    pub in_review: i64,
    /// Rows received before and decided, skipped.
    pub seen: i64,
    /// Entries in review that repeat a row of the file received before:
    /// importing removes them (#118).
    pub repeats: Vec<RepeatEntry>,
    pub first_date: Option<Date>,
    pub last_date: Option<Date>,
    /// The statement's balance (`LEDGERBAL`): owed is negative.
    pub balance: Option<Money>,
    pub balance_date: Option<Date>,
    /// Its rows, but those of amount zero, in the file's order; none
    /// until it has an account.
    pub lines: Vec<BankRowPreview>,
    /// Transactions in the account dated within its rows' dates,
    /// not cleared, that no row matches: not posted yet, or mistyped.
    pub unmatched: Vec<MatchEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankPreview {
    pub file_name: String,
    pub statements: Vec<BankStatementPreview>,
    /// Open credit card, checking, savings and money market accounts, to choose from.
    pub accounts: Vec<StatementAccount>,
    pub new: i64,
    pub matched: i64,
    pub near: i64,
    pub in_review: i64,
    pub seen: i64,
    /// Entries in review removed as repeats, in all statements.
    pub repeats: i64,
    /// The match window used, in days.
    pub days: u32,
    /// Rows that could not be read; the rest is imported.
    pub problems: Vec<ImportNote>,
    /// A file with these bytes was imported then.
    pub imported_before: Option<Timestamp>,
    /// Every statement that is imported has an account.
    pub ready: bool,
}

/// What [`BankFile::run`] did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BankResult {
    /// `None` when nothing was new: no import is recorded.
    pub batch: Option<i64>,
    /// Entries added for review.
    pub added: i64,
    /// Rows matched to transactions in the register, now cleared (#107).
    pub matched: i64,
    /// Of those, ones whose amount was changed to the bank's.
    pub updated: i64,
    /// Rows still waiting in review from before, left there.
    pub in_review: i64,
    /// Rows received before and decided, skipped.
    pub skipped: i64,
    /// Entries taken out of review as repeats (#118).
    pub removed: i64,
    /// Entries of rows decided before that had lost their cleared mark,
    /// cleared again (RCN-090).
    pub restored: i64,
    /// Statements whose balance can start Reconcile (#107), whether or
    /// not anything was new.
    pub reconcile: Vec<ReconcileOffer>,
}

/// A statement's balance as Reconcile takes it (#107): `LEDGERBAL` as
/// of `DTASOF`, as the statement prints it (a card's balance owed is
/// positive). Banks send the balance when downloaded, which differs
/// from a paper statement's when charges posted after its closing date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct ReconcileOffer {
    pub account: AccountId,
    pub statement_date: Date,
    pub statement_balance: Money,
    /// The statement's rows waiting in Review entries, added now or
    /// before (#108): the difference may not reach zero until they are
    /// approved or rejected.
    pub in_review: i64,
}

/// A download, read and kept in memory until imported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BankFile {
    pub file_name: String,
    pub bytes: Vec<u8>,
    pub sha256: String,
    file: OfxFile,
}

/// The book's match window: the last one set, else the default.
pub(crate) fn book_match_days(conn: &Connection) -> Result<u32> {
    Ok(settings::get(conn, MATCH_DAYS_KEY)?
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_MATCH_DAYS))
}

/// The match window: as chosen, else the book's last, else the default.
fn match_days(conn: &Connection, options: &BankOptions) -> Result<u32> {
    let days = match options.days {
        Some(d) => d,
        None => book_match_days(conn)?,
    };
    if days > MAX_MATCH_DAYS {
        return Err(Error::Invalid(format!(
            "the match window is at most {MAX_MATCH_DAYS} days"
        )));
    }
    Ok(days)
}

fn remember_key(key: &str) -> String {
    format!("import.ofx.account.{key}")
}

/// A check number as compared: digits without leading zeros, one to six
/// of them. Anything else, a word or a bank's long reference, is none.
fn check_number(s: &str) -> Option<&str> {
    let s = s.trim();
    let n = s.trim_start_matches('0');
    ((1..=6).contains(&n.len()) && s.bytes().all(|b| b.is_ascii_digit())).then_some(n)
}

/// The number of the check a row is (#131): money out, or called a
/// check. Banks fill `CHECKNUM` for other rows too, with references.
fn row_check(t: &OfxTxn) -> Option<&str> {
    let check = t.trntype.eq_ignore_ascii_case("CHECK") || t.amount < Money::ZERO;
    check_number(&t.checknum).filter(|_| check)
}

/// Whether an entry's number is the row's: `None` when either has none.
fn same_check(row: &str, entry: &MatchCandidate) -> Option<bool> {
    Some(check_number(row)? == check_number(&entry.check_num)?)
}

/// What the bank calls a row: its name, else its memo, else its type.
fn row_name(t: &OfxTxn) -> &str {
    [&t.name, &t.memo, &t.trntype]
        .into_iter()
        .map(|v| v.trim())
        .find(|v| !v.is_empty())
        .unwrap_or("Bank row")
}

/// Two names for one row: case and spacing aside, the same.
fn same_name(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>()
            .join(" ")
    };
    norm(a) == norm(b)
}

/// A held row's name is `name`, or was not kept.
fn may_be(h: &HeldRow, name: &str) -> bool {
    h.name.as_deref().is_none_or(|n| same_name(n, name))
}

/// Each row's id within the file: its `FITID`, or one made from the row
/// when the bank gave none. An id given to a second, different charge is
/// numbered; the same charge under the same id is the row repeated.
fn fitids(s: &OfxStatement) -> Vec<String> {
    let mut made: BTreeMap<String, u32> = BTreeMap::new();
    let mut used: HashMap<String, (Date, Money, &str)> = HashMap::new();
    s.txns
        .iter()
        .map(|t| {
            let given = t.fitid.trim();
            if given.is_empty() {
                let base = format!("{}|{}|{}", t.date, t.amount, t.name);
                let n = made.entry(base.clone()).or_insert(0);
                *n += 1;
                return format!("~{base}|{n}");
            }
            let row = (t.date, t.amount, row_name(t));
            let mut id = given.to_string();
            let mut n = 1u32;
            while used.get(&id).is_some_and(|u| *u != row) {
                n += 1;
                id = format!("{given}#{n}");
            }
            used.insert(id.clone(), row);
            id
        })
        .collect()
}

/// Which row received before each of the file's rows is (#118), and the
/// entries in review left over that repeat one: same date, amount and
/// name, each held row taken once. `rows` are the file's, by position,
/// without those repeated in it.
///
/// A row handled already is taken before one waiting, and that before
/// one whose transaction was deleted. An entry left over is a repeat
/// only as far as no single download, this one included, gave that many
/// such charges, and never on the file's first day, which a bank may
/// give in part.
fn recognize(
    s: &OfxStatement,
    rows: &[usize],
    mut held: Vec<HeldRow>,
) -> (HashMap<usize, HeldRow>, Vec<RepeatEntry>) {
    held.sort_by_key(|h| {
        let rank = match (h.status, h.txn_id) {
            (PendingStatus::Pending, _) => 1,
            (PendingStatus::Approved, None) => 2,
            _ => 0,
        };
        (rank, h.id)
    });
    let mut found: HashMap<usize, HeldRow> = HashMap::new();
    let mut used: HashSet<i64> = HashSet::new();
    // Rows whose name is kept first; one without a name takes what is left.
    for named in [true, false] {
        for &i in rows {
            let Some(t) = s.txns.get(i) else { continue };
            if found.contains_key(&i) {
                continue;
            }
            let h = held.iter().find(|h| {
                h.date == t.date
                    && h.amount == t.amount
                    && h.name.is_some() == named
                    && !used.contains(&h.id)
                    && may_be(h, row_name(t))
            });
            if let Some(h) = h {
                used.insert(h.id);
                found.insert(i, h.clone());
            }
        }
    }
    let first = s.txns.iter().map(|t| t.date).min();
    let mut gone: HashSet<i64> = HashSet::new();
    let mut repeats = Vec::new();
    // The latest to arrive goes first.
    for h in held.iter().rev() {
        if h.status != PendingStatus::Pending || used.contains(&h.id) || Some(h.date) == first {
            continue;
        }
        let Some(name) = h.name.as_deref() else {
            continue;
        };
        let given = rows
            .iter()
            .filter_map(|&i| s.txns.get(i))
            .filter(|t| t.date == h.date && t.amount == h.amount && same_name(row_name(t), name))
            .count();
        let mut by_file: HashMap<i64, usize> = HashMap::new();
        let mut kept = 0usize;
        for o in &held {
            if o.date == h.date && o.amount == h.amount && may_be(o, name) {
                *by_file.entry(o.file_id).or_default() += 1;
                kept += usize::from(!gone.contains(&o.id));
            }
        }
        let real = by_file.into_values().max().unwrap_or(0).max(given);
        if given > 0 && kept > real {
            gone.insert(h.id);
            repeats.push(RepeatEntry {
                id: h.id,
                date: h.date,
                payee: h.payee.clone(),
                amount: h.amount,
            });
        }
    }
    repeats.sort_by_key(|r| (r.date, r.id));
    (found, repeats)
}

impl BankFile {
    /// Read a download's bytes. Not OFX, or no statement, is an error.
    pub fn new(file_name: &str, bytes: Vec<u8>) -> Result<BankFile> {
        let text = super::qif::decode(&bytes);
        let file = ofx::parse(&text).map_err(|e| Error::Invalid(format!("{file_name}: {e}")))?;
        Ok(BankFile {
            file_name: file_name.to_string(),
            sha256: sha256_hex(&bytes),
            bytes,
            file,
        })
    }

    pub fn read(path: &Path) -> Result<BankFile> {
        let bytes = crate::files::read(path, crate::files::MAX_IMPORT)?;
        let name = path.file_name().map_or_else(
            || "download.ofx".into(),
            |n| n.to_string_lossy().into_owned(),
        );
        BankFile::new(&name, bytes)
    }

    fn format(&self) -> imports::ImportFormat {
        let qfx = Path::new(&self.file_name)
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("qfx"));
        if qfx {
            imports::ImportFormat::Qfx
        } else {
            imports::ImportFormat::Ofx
        }
    }

    /// What importing with `options` would do. Reads only.
    pub fn preview(&self, conn: &Connection, options: &BankOptions) -> Result<BankPreview> {
        let accounts = statement_accounts(conn)?;
        let days = match_days(conn, options)?;
        let mut out = BankPreview {
            file_name: self.file_name.clone(),
            statements: Vec::new(),
            accounts: accounts.clone(),
            new: 0,
            matched: 0,
            near: 0,
            in_review: 0,
            seen: 0,
            repeats: 0,
            days,
            problems: self
                .file
                .problems
                .iter()
                .map(|p| ImportNote {
                    line: None,
                    account: String::new(),
                    message: match p.fitid.as_str() {
                        "" => p.message.clone(),
                        id => format!("row {id}: {}", p.message),
                    },
                })
                .collect(),
            imported_before: imports::find_committed_by_sha(conn, &self.sha256)?
                .and_then(|b| b.committed_at),
            ready: true,
        };
        for s in &self.file.statements {
            let key = s.key();
            let (account, found) = find_account(conn, &accounts, s, options)?;
            let (rows, repeats) = match account {
                Some(a) => plan(conn, s, a, days, options.rows.get(&key))?,
                None => (Vec::new(), Vec::new()),
            };
            let lines: Vec<BankRowPreview> = rows.into_iter().map(|(_, l)| l).collect();
            let first_date = s.txns.iter().map(|t| t.date).min();
            let last_date = s.txns.iter().map(|t| t.date).max();
            let unmatched = match (account, first_date, last_date) {
                (Some(a), Some(from), Some(to)) => unmatched(conn, a, from, to, &lines)?,
                _ => Vec::new(),
            };
            let count = |f: &dyn Fn(&BankRowPreview) -> bool| {
                i64::try_from(lines.iter().filter(|l| f(l)).count()).unwrap_or(i64::MAX)
            };
            let seen = count(&|l| matches!(l.fate, RowFate::Seen | RowFate::Deleted));
            let in_review = count(&|l| l.fate == RowFate::InReview);
            let new = count(&|l| l.fate == RowFate::Review);
            let matched = count(&|l| l.fate == RowFate::Matched);
            let near = count(&|l| l.fate == RowFate::Review && !l.near.is_empty());
            let several = count(&|l| l.fate == RowFate::Matched && l.several);
            if matches!(found, BankMatch::Several | BankMatch::None) {
                out.ready = false;
            }
            out.new += new;
            out.matched += matched;
            out.near += near;
            out.in_review += in_review;
            out.seen += seen;
            out.repeats += i64::try_from(repeats.len()).unwrap_or(i64::MAX);
            out.statements.push(BankStatementPreview {
                last4: s.last4(),
                acct_type: s.acct_type.clone(),
                card: s.is_card(),
                account,
                found,
                rows: i64::try_from(s.txns.len()).unwrap_or(i64::MAX),
                new,
                matched,
                near,
                several,
                in_review,
                seen,
                repeats,
                first_date,
                last_date,
                balance: s.balance.map(|b| b.0),
                balance_date: s.balance.map(|b| b.1),
                lines,
                unmatched,
                key,
            });
        }
        Ok(out)
    }

    /// Match the new rows (#107) and add the rest for review, as one
    /// import. With `archive`, the
    /// file is first stored encrypted (MIG-170), and removed again if the
    /// import fails. Entries in review that repeat a row are removed
    /// (#118). Entries of rows decided before are cleared again if they
    /// lost the mark. Nothing new: no batch is written.
    pub fn run(
        &self,
        db: &mut Db,
        clock: &dyn Clock,
        options: &BankOptions,
        archive: Option<&ArchiveTarget>,
    ) -> Result<BankResult> {
        let preview = self.preview(db.conn(), options)?;
        if !preview.ready {
            return Err(Error::Invalid(
                "choose the account of each statement first".into(),
            ));
        }
        let mut result = BankResult {
            batch: None,
            added: 0,
            matched: 0,
            updated: 0,
            in_review: preview.in_review,
            skipped: preview.seen,
            removed: 0,
            restored: 0,
            reconcile: reconcile_offers(db.conn(), &preview)?,
        };
        if preview.new + preview.matched + preview.repeats == 0 {
            if !lost_marks(db.conn(), &preview)?.is_empty() {
                result.restored =
                    db.write(clock, crate::Origin::Ui, |tx| restore_marks(tx, &preview))?;
            }
            return Ok(result);
        }
        let names: BTreeMap<AccountId, String> = preview
            .accounts
            .iter()
            .map(|c| (c.id, c.name.clone()))
            .collect();
        let stored = match archive {
            Some(a) => Some(write_archive(a, &self.file_name, &self.bytes, clock.now())?),
            None => None,
        };
        let new = imports::NewBatch {
            source_file: self.file_name.clone(),
            format: self.format(),
            sha256: Some(self.sha256.clone()),
            archive_path: stored
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
        };
        let written = db.write_import(clock, &new, |tx, batch| {
            let file_id = repo::insert_file(
                tx,
                &NewEntryFile {
                    file_name: self.file_name.clone(),
                    sha256: self.sha256.clone(),
                    sender: self.file_name.clone(),
                    source: EntrySource::Ofx,
                    archive_path: new.archive_path.clone(),
                    entry_count: preview.new + preview.matched,
                    import_batch_id: Some(batch),
                },
            )?;
            // Line numbers run on through the file's statements.
            let mut base = 0usize;
            // Payee renaming rules (#110), for rows going to review.
            let renamer = payee_rules::renamer(tx.conn())?;
            let mut added = 0i64;
            let mut matched = 0i64;
            let mut updated = 0i64;
            let mut removed = 0i64;
            for (s, p) in self.file.statements.iter().zip(&preview.statements) {
                let first = base;
                base += s.txns.len();
                let Some(account) = p.account else { continue };
                let account_name = names
                    .get(&account)
                    .cloned()
                    .ok_or_else(|| Error::Invalid(format!("account {} is not open", account.0)))?;
                if p.found == BankMatch::Chosen {
                    settings::set(tx, &remember_key(&p.key), &account.0.to_string())?;
                }
                let (rows, repeats) = plan(
                    tx.conn(),
                    s,
                    account,
                    preview.days,
                    options.rows.get(&p.key),
                )?;
                for r in repeats {
                    repo::delete_pending(tx, r.id)?;
                    removed += 1;
                }
                for (i, l) in rows {
                    let Some(t) = s.txns.get(i) else { continue };
                    let line = i64::try_from(first + i + 1).unwrap_or(i64::MAX);
                    if matches!(l.fate, RowFate::Seen | RowFate::InReview | RowFate::Deleted) {
                        continue;
                    }
                    // Added again (#116): the earlier entry gives up
                    // the row, so it is held once.
                    if let Some(id) = l.again {
                        repo::release_bank_row(tx, id)?;
                    }
                    let amount = t
                        .amount
                        .checked_neg()
                        .ok_or(Error::Overflow("import::bank"))?;
                    let payee = row_name(t).to_string();
                    let mut entry = NewPending {
                        line_no: line,
                        uid: new_id()?,
                        date: t.date,
                        amount,
                        account_name: account_name.clone(),
                        category_name: Some(String::new()),
                        memo: t.memo.trim().to_string(),
                        splits: Vec::new(),
                        check_num: l.check_num.clone(),
                        bank_row: Some(BankRow {
                            key: p.key.clone(),
                            fitid: l.fitid.clone(),
                            name: Some(payee.clone()),
                        }),
                        payee,
                    };
                    match (l.fate, &l.txn) {
                        (RowFate::Matched, Some(m)) => {
                            // Waiting in review from before: the match
                            // takes its place.
                            if let Some(id) = l.waiting {
                                repo::delete_pending(tx, id)?;
                            }
                            let was = if l.update {
                                updated += 1;
                                Some(set_amount(tx, m.txn, account, t.amount)?)
                            } else {
                                None
                            };
                            let before = ledger_repo::get(tx.conn(), m.txn)?
                                .posting_for(account)
                                .map_or(Cleared::Unmarked, |p| p.cleared);
                            // A reconciled entry is left as it is; its
                            // match is kept as cleared, which rollback
                            // never applies over a reconciled posting.
                            let kept = match before {
                                Cleared::Reconciled => Cleared::Cleared,
                                c => c,
                            };
                            repo::insert_match(tx, file_id, &entry, m.txn, account, kept, was)?;
                            if before == Cleared::Unmarked {
                                ledger_repo::set_cleared(tx, m.txn, account, Cleared::Cleared)?;
                            }
                            matched += 1;
                        }
                        _ => {
                            if let Some(name) = renamer.rename(&entry.payee) {
                                entry.payee = name.to_string();
                            }
                            repo::insert(tx, file_id, &entry)?;
                            added += 1;
                        }
                    }
                }
            }
            if options.days.is_some() {
                settings::set(tx, MATCH_DAYS_KEY, &preview.days.to_string())?;
            }
            let restored = restore_marks(tx, &preview)?;
            imports::commit(tx, batch)?;
            Ok((batch, added, matched, updated, removed, restored))
        });
        match written {
            Ok((batch, added, matched, updated, removed, restored)) => {
                result.batch = Some(batch);
                result.added = added;
                result.matched = matched;
                result.updated = updated;
                result.removed = removed;
                result.restored = restored;
                Ok(result)
            }
            Err(e) => {
                if let Some(p) = &stored {
                    let _ = std::fs::remove_file(p);
                }
                Err(e)
            }
        }
    }
}

/// The entries, with their account, of rows decided before that are no
/// longer cleared there: the bank has posted them, so they are cleared
/// again (RCN-090). A reconciled or void one is left alone.
fn lost_marks(conn: &Connection, preview: &BankPreview) -> Result<Vec<(TxnId, AccountId)>> {
    let mut out = Vec::new();
    for s in &preview.statements {
        let Some(account) = s.account else { continue };
        for id in s.lines.iter().filter_map(|l| l.decided) {
            let txn = ledger_repo::get(conn, id)?;
            let lost = txn.status == TxnStatus::Normal
                && txn
                    .posting_for(account)
                    .is_some_and(|p| p.cleared == Cleared::Unmarked);
            if lost && !out.contains(&(id, account)) {
                out.push((id, account));
            }
        }
    }
    Ok(out)
}

fn restore_marks(tx: &crate::persistence::Tx<'_>, preview: &BankPreview) -> Result<i64> {
    let lost = lost_marks(tx.conn(), preview)?;
    for (id, account) in &lost {
        ledger_repo::set_cleared(tx, *id, *account, Cleared::Cleared)?;
    }
    Ok(i64::try_from(lost.len()).unwrap_or(i64::MAX))
}

/// Reconcile's start for each statement going to an account that has a
/// balance (#107).
fn reconcile_offers(conn: &Connection, preview: &BankPreview) -> Result<Vec<ReconcileOffer>> {
    let mut out = Vec::new();
    for s in &preview.statements {
        if let (Some(account), Some(balance), Some(date)) = (s.account, s.balance, s.balance_date) {
            out.push(ReconcileOffer {
                account,
                statement_date: date,
                statement_balance: crate::reconcile::Sign::of(conn, account)?.apply(balance)?,
                in_review: s.new + s.in_review,
            });
        }
    }
    Ok(out)
}

/// Change a matched transaction's posting to `account` to the bank's
/// `amount` (#107), its one other line with it; the amount before is
/// returned, for rollback. Refused for a split or reconciled entry.
pub(crate) fn set_amount(
    tx: &crate::persistence::Tx<'_>,
    id: TxnId,
    account: AccountId,
    amount: Money,
) -> Result<Money> {
    let txn = ledger_repo::get(tx.conn(), id)?;
    let mut e = Entry::from_txn(&txn, account)?;
    if e.lines.len() != 1 {
        return Err(Error::Invalid(format!(
            "the entry on {} is split; change its amount in the register",
            txn.date
        )));
    }
    if txn.is_reconciled() {
        return Err(Error::Invalid(format!(
            "the entry on {} is reconciled; it was left as it is",
            txn.date
        )));
    }
    let was = e.amount;
    e.amount = amount;
    if let Some(line) = e.lines.first_mut() {
        line.amount = amount;
    }
    ledger::update_entry(tx, id, &e, false)?;
    Ok(was)
}

/// Transactions in `account` dated `from` through `to`, not cleared or
/// reconciled, that no row of `lines` matches (#107).
fn unmatched(
    conn: &Connection,
    account: AccountId,
    from: Date,
    to: Date,
    lines: &[BankRowPreview],
) -> Result<Vec<MatchEntry>> {
    let taken: HashSet<TxnId> = lines
        .iter()
        .filter_map(|l| l.txn.as_ref().map(|t| t.txn))
        .collect();
    Ok(repo::match_candidates(conn, account, from, to)?
        .iter()
        .filter(|c| c.cleared == Cleared::Unmarked && !taken.contains(&c.txn))
        .map(entry)
        .collect())
}

/// Open credit card, checking, savings and money market accounts, by name.
fn statement_accounts(conn: &Connection) -> Result<Vec<StatementAccount>> {
    let mut out: Vec<StatementAccount> = accounts::list(conn)?
        .into_iter()
        .filter(|a| {
            a.status == AccountStatus::Open
                && matches!(
                    a.fields.account_type,
                    AccountType::CreditCard
                        | AccountType::Checking
                        | AccountType::Savings
                        | AccountType::MoneyMarket
                )
        })
        .map(|a| StatementAccount {
            id: a.id,
            last4: ofx::last4(&a.fields.account_number),
            card: a.fields.account_type == AccountType::CreditCard,
            name: a.fields.name,
        })
        .collect();
    out.sort_by_key(|c| c.name.to_lowercase());
    Ok(out)
}

fn find_account(
    conn: &Connection,
    accounts: &[StatementAccount],
    s: &OfxStatement,
    options: &BankOptions,
) -> Result<(Option<AccountId>, BankMatch)> {
    let key = s.key();
    let kind: Vec<&StatementAccount> = accounts.iter().filter(|a| a.card == s.is_card()).collect();
    let open = |id: AccountId| kind.iter().any(|a| a.id == id);
    if let Some(choice) = options.accounts.get(&key) {
        return Ok(match choice {
            Some(id) if open(*id) => (Some(*id), BankMatch::Chosen),
            Some(id) => {
                return Err(Error::Invalid(format!(
                    "account {} is not an open {} account",
                    id.0,
                    if s.is_card() {
                        "credit card"
                    } else {
                        "checking, savings or money market"
                    }
                )));
            }
            None => (None, BankMatch::Skipped),
        });
    }
    if let Some(v) = settings::get(conn, &remember_key(&key))?
        && let Ok(n) = v.parse::<i64>()
        && open(AccountId(n))
    {
        return Ok((Some(AccountId(n)), BankMatch::Remembered));
    }
    let last4 = s.last4();
    if last4.len() == 4 {
        let mut fits: Vec<&StatementAccount> =
            kind.into_iter().filter(|a| a.last4 == last4).collect();
        // One number for a checking and a savings account: the
        // statement's type tells them apart.
        if fits.len() > 1
            && let Some(t) = bank_type(s)
        {
            let of_type = accounts::list(conn)?
                .into_iter()
                .filter(|a| a.fields.account_type == t)
                .map(|a| a.id)
                .collect::<HashSet<_>>();
            if fits.iter().any(|a| of_type.contains(&a.id)) {
                fits.retain(|a| of_type.contains(&a.id));
            }
        }
        return Ok(match fits.as_slice() {
            [one] => (Some(one.id), BankMatch::Number),
            [] => (None, BankMatch::None),
            _ => (None, BankMatch::Several),
        });
    }
    Ok((None, BankMatch::None))
}

/// The account type a bank statement names, of those Kansha tells apart.
fn bank_type(s: &OfxStatement) -> Option<AccountType> {
    [
        ("CHECKING", AccountType::Checking),
        ("SAVINGS", AccountType::Savings),
        ("MONEYMRKT", AccountType::MoneyMarket),
    ]
    .into_iter()
    .find(|(n, _)| !s.is_card() && s.acct_type.eq_ignore_ascii_case(n))
    .map(|(_, t)| t)
}

/// The words of a name, for a near match: lowercase letters and digits,
/// three or more.
fn words(name: &str) -> HashSet<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3)
        .map(str::to_lowercase)
        .collect()
}

fn days_apart(a: Date, b: Date) -> u64 {
    a.days_since(b).unsigned_abs()
}

fn entry(c: &MatchCandidate) -> MatchEntry {
    MatchEntry {
        txn: c.txn,
        date: c.date,
        payee: c.payee.clone(),
        amount: c.amount,
        split: c.lines > 2,
        reconciled: c.cleared == Cleared::Reconciled,
        check_num: c.check_num.clone(),
    }
}

/// A row and its index in the statement.
type PlannedRow = (usize, BankRowPreview);

/// Each row of a statement going to `account` but those of amount zero,
/// with its index in the statement: received before, matched (#107), or
/// for review. Choices come first, then checks with their own number
/// (#131), then the closest pairs of row and transaction, each taken
/// once. With them, the entries in review that
/// repeat a row received before.
fn plan(
    conn: &Connection,
    s: &OfxStatement,
    account: AccountId,
    days: u32,
    choices: Option<&BTreeMap<String, RowChoice>>,
) -> Result<(Vec<PlannedRow>, Vec<RepeatEntry>)> {
    let days = u64::from(days);
    let mut rows: Vec<PlannedRow> = Vec::new();
    let ids = fitids(s);
    // The file's rows, but one repeated in it: that one is skipped.
    let mut here = HashSet::new();
    let own: Vec<usize> = (0..s.txns.len())
        .filter(|&i| !s.txns[i].amount.is_zero() && here.insert(&ids[i]))
        .collect();
    let dates = || own.iter().map(|&i| s.txns[i].date);
    let held = match (dates().min(), dates().max()) {
        (Some(from), Some(to)) => repo::held_rows(conn, &s.acct_key(), from, to)?,
        _ => Vec::new(),
    };
    let (known, repeats) = recognize(s, &own, held);
    for (i, (t, fitid)) in s.txns.iter().zip(ids.iter().cloned()).enumerate() {
        if t.amount.is_zero() {
            continue;
        }
        let again = choices.and_then(|c| c.get(&fitid)) == Some(&RowChoice::Review);
        let (seen, waiting, deleted) = if own.binary_search(&i).is_ok() {
            match known.get(&i).map(|h| (h.id, h.status, h.txn_id)) {
                None => (false, None, None),
                Some((id, PendingStatus::Pending, _)) => (false, Some(id), None),
                Some((id, PendingStatus::Approved, None)) => (!again, None, Some(id)),
                Some(_) => (true, None, None),
            }
        } else {
            (true, None, None)
        };
        rows.push((
            i,
            BankRowPreview {
                fitid,
                date: t.date,
                name: t.name.trim().to_string(),
                amount: t.amount,
                check_num: row_check(t).unwrap_or_default().to_string(),
                fate: match (seen, deleted) {
                    (true, Some(_)) => RowFate::Deleted,
                    (true, None) => RowFate::Seen,
                    (false, _) => RowFate::Review,
                },
                txn: None,
                candidates: Vec::new(),
                several: false,
                near: Vec::new(),
                chosen: false,
                update: false,
                in_review_before: waiting.is_some(),
                waiting,
                decided: known.get(&i).and_then(|h| h.txn_id).filter(|_| seen),
                deleted: deleted.is_some(),
                again: deleted.filter(|_| !seen),
            },
        ));
    }
    let open: Vec<usize> = (0..rows.len())
        .filter(|&r| !matches!(rows[r].1.fate, RowFate::Seen | RowFate::Deleted))
        .collect();
    let window = i64::try_from(days).unwrap_or(i64::MAX);
    // A check may be cashed long after it was written.
    let checks = open.iter().any(|&r| !rows[r].1.check_num.is_empty());
    let back = if checks { CHECK_DAYS.max(days) } else { days };
    let back = i64::try_from(back).unwrap_or(i64::MAX);
    let first = open.iter().map(|&r| rows[r].1.date).min();
    let last = open.iter().map(|&r| rows[r].1.date).max();
    let found = match (first, last) {
        (Some(a), Some(b)) => {
            let from = a.add_days(-back).unwrap_or(a);
            let to = b.add_days(window).unwrap_or(b);
            repo::match_candidates(conn, account, from, to)?
        }
        _ => Vec::new(),
    };
    let by_id: HashMap<TxnId, &MatchCandidate> = found.iter().map(|c| (c.txn, c)).collect();
    // Per open row: candidates (same amount, in the window; a check by
    // its number, #131) and near
    // matches (same date, a shared word, another amount).
    let mut cands: HashMap<usize, Vec<&MatchCandidate>> = HashMap::new();
    let mut nears: HashMap<usize, Vec<&MatchCandidate>> = HashMap::new();
    for &r in &open {
        let row = &rows[r].1;
        let name = words(&row.name);
        let mut c: Vec<&MatchCandidate> = found
            .iter()
            .filter(|c| {
                let apart = days_apart(c.date, row.date);
                c.amount == row.amount
                    && match same_check(&row.check_num, c) {
                        Some(true) => {
                            apart <= days || (c.date < row.date && apart <= CHECK_DAYS.max(days))
                        }
                        Some(false) => false,
                        None => apart <= days,
                    }
            })
            .collect();
        c.sort_by_key(|c| {
            (
                same_check(&row.check_num, c) != Some(true),
                days_apart(c.date, row.date),
                c.txn,
            )
        });
        let n = found
            .iter()
            .filter(|c| {
                c.date == row.date
                    && c.amount != row.amount
                    && same_check(&row.check_num, c)
                        .unwrap_or_else(|| !name.is_disjoint(&words(&c.payee)))
            })
            .collect();
        cands.insert(r, c);
        nears.insert(r, n);
    }
    let mut taken: HashMap<TxnId, usize> = HashMap::new();
    let mut decided: HashSet<usize> = HashSet::new();
    for &r in &open {
        let fitid = rows[r].1.fitid.clone();
        let Some(choice) = choices.and_then(|c| c.get(&fitid)) else {
            continue;
        };
        let picked = match choice {
            RowChoice::Match(id) | RowChoice::Update(id) => Some(*id),
            RowChoice::Review => None,
        };
        // A match no longer offered (the window narrowed) is dropped:
        // the row goes back to what matching finds.
        let offered = picked.and_then(|id| {
            cands[&r]
                .iter()
                .chain(&nears[&r])
                .find(|c| c.txn == id)
                .copied()
        });
        if picked.is_some() && offered.is_none() {
            continue;
        }
        if let (RowChoice::Update(_), Some(c)) = (choice, offered) {
            if c.lines > 2 {
                return Err(Error::Invalid(format!(
                    "the entry on {} is split; change its amount in the register",
                    c.date
                )));
            }
            if c.cleared == Cleared::Reconciled {
                return Err(Error::Invalid(format!(
                    "the entry on {} is reconciled; its amount cannot change",
                    c.date
                )));
            }
            rows[r].1.update = c.amount != rows[r].1.amount;
        }
        decided.insert(r);
        rows[r].1.chosen = true;
        if let Some(id) = picked
            && taken.insert(id, r).is_some()
        {
            return Err(Error::Invalid(format!(
                "transaction {} is chosen for two rows",
                id.0
            )));
        }
    }
    let mut pairs: Vec<(bool, u64, TxnId, usize)> = open
        .iter()
        .filter(|r| !decided.contains(r))
        .flat_map(|&r| {
            let row = &rows[r].1;
            cands[&r].iter().map(move |c| {
                let other = same_check(&row.check_num, c) != Some(true);
                (other, days_apart(c.date, row.date), c.txn, r)
            })
        })
        .collect();
    pairs.sort();
    for (_, _, id, r) in pairs {
        if decided.contains(&r) || taken.contains_key(&id) {
            continue;
        }
        taken.insert(id, r);
        decided.insert(r);
    }
    let by_row: HashMap<usize, TxnId> = taken.iter().map(|(t, r)| (*r, *t)).collect();
    for &r in &open {
        let free = |c: &&&MatchCandidate| taken.get(&c.txn).is_none_or(|&o| o == r);
        let row = &mut rows[r].1;
        // A check found by its number is sure.
        let sure = by_row.get(&r).is_some_and(|id| {
            by_id
                .get(id)
                .is_some_and(|c| same_check(&row.check_num, c) == Some(true))
        });
        row.several = cands[&r].len() > 1 && !sure;
        row.candidates = cands[&r].iter().filter(free).map(|c| entry(c)).collect();
        row.near = nears[&r].iter().filter(free).map(|c| entry(c)).collect();
        if let Some(id) = by_row.get(&r)
            && let Some(c) = by_id.get(id)
        {
            row.fate = RowFate::Matched;
            row.txn = Some(entry(c));
        } else if row.waiting.is_some() {
            row.fate = RowFate::InReview;
        }
    }
    Ok((rows, repeats))
}
