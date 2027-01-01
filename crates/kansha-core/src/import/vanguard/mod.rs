//! Vanguard transaction download (MIG-205).
//!
//! One or more of Vanguard's transaction CSVs are read into a
//! [`VanguardFiles`], kept in memory like a QIF file (MIG-040).
//! [`VanguardFiles::preview`] shows what an import with a given
//! [`VanguardOptions`] would do; [`VanguardFiles::run`] writes it as one
//! import batch (MIG-080), or tries it and rolls back. Rows already in
//! a register are left out (`plan.rs`); a batch is rolled back with
//! [`super::rollback`], like any other.
//!
//! The money source and conversion target an account was given are
//! remembered as settings (`import.vanguard.source.<account id>`,
//! `import.vanguard.roth.<account id>`): preferences, not ledger data.

mod parse;
mod plan;
mod qfx;
mod write;

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use super::{ArchiveTarget, ImportNote, SecurityChoice, Staged, write_archive};
use crate::accounts::AccountId;
use crate::date::{Clock, Date, Timestamp};
use crate::error::{Error, Result};
use crate::files::sha256_hex;
use crate::ledger::{Target, TxnId};
use crate::money::{Money, Price, Quantity};
use crate::persistence::{Db, imports};

/// Where a Vanguard account goes: an investment account of the book, or
/// nowhere.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum VgAccountChoice {
    Skip,
    Existing { id: AccountId },
}

/// What a Transfer (Outgoing) of shares becomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ShareOutChoice {
    /// Shares removed (INV-060): price per share and Given to.
    Gift {
        price: Option<Price>,
        to: Option<Target>,
    },
    /// Transfer shares out to another investment account (LOT-140).
    Transfer { to: AccountId },
}

/// One row's money source, instead of its account's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowSource {
    pub row: i64,
    pub source: Target,
}

/// A holding to bring to the file's shares (MIG-205): by Vanguard
/// account number and ticker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgAdjust {
    pub number: String,
    pub security: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowShareOut {
    pub row: i64,
    pub choice: ShareOutChoice,
}

/// The preview's answers. Anything left out gets its default, which the
/// preview shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VanguardOptions {
    /// By Vanguard account number.
    pub accounts: BTreeMap<String, VgAccountChoice>,
    /// By ticker (upper case).
    pub securities: BTreeMap<String, SecurityChoice>,
    /// By account number; `null` is no start date.
    pub start_dates: BTreeMap<String, Option<Date>>,
    /// Money source by account number.
    pub sources: BTreeMap<String, Target>,
    pub row_sources: Vec<RowSource>,
    /// Conversion target by account number.
    pub roth: BTreeMap<String, AccountId>,
    pub share_outs: Vec<RowShareOut>,
    /// Near matches to import after all, by row id.
    pub import_near: Vec<i64>,
    /// Near matches whose register entry takes Vanguard's figures
    /// instead (shares, price, commission, amount; the date stays), by
    /// row id. Wins over `import_near` (#101).
    #[serde(default)]
    pub update_near: Vec<i64>,
    /// Holdings that differ from the file, to adjust after the import:
    /// shares added or removed, dated today. None unless chosen.
    #[serde(default)]
    pub adjust: Vec<VgAdjust>,
    /// Import the rest when some rows cannot be imported (they are
    /// listed). A mapping problem (no line) always stops the import.
    pub skip_errors: bool,
}

/// What becomes of a planned row.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum VgStatus {
    /// Imported.
    New,
    /// Already in the register: left out.
    Duplicate,
    /// Nearly matches an entry: left out unless chosen.
    Near,
    /// Dated before the account's start date: left out.
    BeforeStart,
    /// Not imported by rule (a sweep, a skipped account).
    LeftOut,
    /// The incoming side of a conversion imported or found from the
    /// outgoing side.
    Paired,
    /// Cannot be imported.
    Error,
}

/// One transaction the file makes (a Dividend and its Reinvestment are
/// one), or one row left out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgRow {
    /// The first row's id: what options name it by.
    pub id: i64,
    pub file: String,
    /// The file's lines it comes from.
    pub lines: Vec<i64>,
    /// Vanguard account number.
    pub account: String,
    pub date: Date,
    /// Vanguard's types, e.g. "Dividend + Reinvestment".
    pub vanguard: String,
    /// What Kansha enters ("Reinvest div", "Shares removed", …); empty
    /// when nothing is.
    pub action: String,
    pub security: Option<String>,
    pub quantity: Option<Quantity>,
    pub price: Option<Price>,
    pub commission: Money,
    pub amount: Option<Money>,
    pub status: VgStatus,
    /// Imported although a near match (`import_near`).
    pub chosen: bool,
    /// A near match whose register entry takes Vanguard's figures
    /// (`update_near`).
    pub update: bool,
    /// Why it is left out, what it matched, or what to check.
    pub note: String,
    /// The register entry it matched.
    pub matched: Option<TxnId>,
    /// Cash in or out: where the money came from or went.
    pub source: Option<Target>,
    /// Transfer (Outgoing): gift or share transfer.
    pub share_out: Option<ShareOutChoice>,
    /// The gift's price came from the price list: check it.
    pub price_from_list: bool,
    /// Lots by FIFO in an account that chooses lots by hand: edit it
    /// afterwards to choose them.
    pub choose_lots: bool,
    /// Left out, but look at it: before the start date and not in the
    /// register, or changed since it was imported (#125).
    pub check: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgAccountPreview {
    pub number: String,
    pub choice: VgAccountChoice,
    /// The Kansha account's name, when mapped.
    pub name: Option<String>,
    pub rows: i64,
    pub first_date: Option<Date>,
    pub last_date: Option<Date>,
    pub start_date: Option<Date>,
    /// The newest transaction already in the account.
    pub default_start: Option<Date>,
    /// Money market funds are held as cash (INV-050).
    pub mmf_cash: bool,
    pub source: Option<Target>,
    /// Rows to import move cash in or out.
    pub source_needed: bool,
    pub roth: Option<AccountId>,
    /// Rows to import convert to a Roth IRA.
    pub roth_needed: bool,
    pub new: i64,
    pub duplicates: i64,
    pub near: i64,
    pub before_start: i64,
    pub left_out: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgSecurityPreview {
    pub ticker: String,
    pub name: String,
    /// Rows to import that use it.
    pub used: i64,
    pub choice: SecurityChoice,
    /// The book has a security with this ticker.
    pub existing: bool,
}

/// What an import would do (MIG-205).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgPreview {
    pub files: Vec<String>,
    pub first_date: Option<Date>,
    pub last_date: Option<Date>,
    pub accounts: Vec<VgAccountPreview>,
    pub securities: Vec<VgSecurityPreview>,
    pub rows: Vec<VgRow>,
    /// Transactions the import would create.
    pub transactions: i64,
    pub duplicates: i64,
    pub near: i64,
    pub before_start: i64,
    /// Of those before the start dates, the ones not in the register.
    pub late: i64,
    /// Of the duplicates, the ones whose register entry has other figures.
    pub changed: i64,
    pub left_out: i64,
    pub warnings: Vec<ImportNote>,
    /// Rows that cannot be imported, and mapping problems (no line).
    pub errors: Vec<ImportNote>,
    /// The same files were imported before: when.
    pub imported_before: Option<Timestamp>,
}

/// Shares of one fund: the holdings part against the book (MIG-100).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgHoldingCheck {
    pub account: AccountId,
    pub number: String,
    pub security: String,
    pub file: Quantity,
    /// Before any adjustment.
    pub book: Quantity,
    pub differs: bool,
    /// The holdings part's price per share.
    pub price: Option<Price>,
    /// Under 0.01 share apart and not `unposted`: rounding, likely. A
    /// larger gap is more likely a missing transaction.
    pub small: bool,
    /// The file's newest transactions that make up the whole gap: its
    /// balance does not include them yet, likely. Empty when none do.
    pub unposted: Vec<VgUnposted>,
    /// What an adjustment enters ("Shares added", "Shares removed"),
    /// and how many shares; empty when it cannot be adjusted (no
    /// security in the book, or shares to add without a price).
    pub adjust_action: String,
    pub adjust_quantity: Quantity,
    /// Adjusted in this run (`VanguardOptions::adjust`).
    pub adjusted: bool,
}

/// A transaction the holdings part probably leaves out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgUnposted {
    pub date: Date,
    /// As in `VgRow::action` ("Reinvest div", …).
    pub action: String,
}

/// An account's cash: the holdings part against the book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgCashCheck {
    pub account: AccountId,
    pub number: String,
    pub file: Money,
    pub book: Money,
    pub differs: bool,
}

/// A Sell or gift whose lots were taken first in, first out in an
/// account that chooses lots by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgLotsToChoose {
    pub account: AccountId,
    pub txn: TxnId,
    pub date: Date,
    pub action: String,
    pub security: String,
}

/// What an import did, or would do (a test import, or one stopped by
/// errors).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct VgResult {
    pub batch: Option<i64>,
    pub committed: bool,
    pub dry_run: bool,
    pub transactions: i64,
    /// Register entries updated to Vanguard's figures (`update_near`).
    pub updated: i64,
    pub securities_created: i64,
    /// Shares added or removed to match the holdings part.
    pub adjustments: i64,
    pub errors: Vec<ImportNote>,
    /// Only for accounts the files have holdings of.
    pub holdings: Vec<VgHoldingCheck>,
    pub cash: Vec<VgCashCheck>,
    /// About the holdings and cash checked: which file they are from,
    /// why an account's were not checked, a purchase still settling.
    pub notes: Vec<ImportNote>,
    pub lots_to_choose: Vec<VgLotsToChoose>,
}

/// Vanguard files read and waiting in memory (MIG-040).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VanguardFiles {
    pub files: Vec<Staged>,
}

impl VanguardFiles {
    pub fn new(files: Vec<Staged>) -> Result<VanguardFiles> {
        if files.is_empty() {
            return Err(Error::Invalid("no file chosen".into()));
        }
        let out = VanguardFiles { files };
        out.parse()?;
        Ok(out)
    }

    /// Read and stage files.
    pub fn read(paths: &[&Path]) -> Result<VanguardFiles> {
        let mut files = Vec::with_capacity(paths.len());
        for path in paths {
            let bytes = crate::files::read(path, crate::files::MAX_IMPORT)?;
            let name = path.file_name().map_or_else(
                || "vanguard.csv".into(),
                |n| n.to_string_lossy().into_owned(),
            );
            files.push(Staged::new(&name, bytes));
        }
        VanguardFiles::new(files)
    }

    fn parse(&self) -> Result<parse::Parsed> {
        let mut out = parse::Parsed::default();
        let mut id = 1;
        for (i, f) in self.files.iter().enumerate() {
            parse::parse(&f.text, i, &mut id, &mut out)
                .map_err(|e| Error::Invalid(format!("{}: {e}", f.file_name)))?;
        }
        Ok(out)
    }

    fn names(&self) -> Vec<String> {
        self.files.iter().map(|f| f.file_name.clone()).collect()
    }

    /// One file's hash, or for several the hash of their hashes in
    /// sorted order: the same files give the same batch hash.
    pub fn sha256(&self) -> String {
        if let [one] = self.files.as_slice() {
            return one.sha256.clone();
        }
        let mut each: Vec<&str> = self.files.iter().map(|f| f.sha256.as_str()).collect();
        each.sort_unstable();
        sha256_hex(each.join("\n").as_bytes())
    }

    /// What importing with `options` would do. Reads only.
    pub fn preview(
        &self,
        conn: &Connection,
        today: Date,
        options: &VanguardOptions,
    ) -> Result<VgPreview> {
        let parsed = self.parse()?;
        let plan = plan::build(conn, today, &parsed, &self.names(), options)?;
        let mut preview = plan.preview(&self.names());
        preview.imported_before =
            imports::find_committed_by_sha(conn, &self.sha256())?.and_then(|b| b.committed_at);
        Ok(preview)
    }

    /// Import with `options` as one batch (MIG-080); with `dry_run`, do
    /// everything and roll it back. Unless `options.skip_errors`, a row
    /// that cannot be imported stops the import. With `archive`, a real
    /// run first stores an encrypted copy of each file (MIG-170).
    pub fn run(
        &self,
        db: &mut Db,
        clock: &dyn Clock,
        options: &VanguardOptions,
        dry_run: bool,
        archive: Option<&ArchiveTarget>,
    ) -> Result<VgResult> {
        let parsed = self.parse()?;
        let plan = plan::build(db.conn(), clock.today(), &parsed, &self.names(), options)?;
        let mut stored = Vec::new();
        if !dry_run
            && plan.can_write(options)
            && let Some(a) = archive
        {
            for f in &self.files {
                match write_archive(a, &f.file_name, &f.bytes, clock.now()) {
                    Ok(p) => stored.push(p),
                    Err(e) => {
                        for p in &stored {
                            let _ = std::fs::remove_file(p);
                        }
                        return Err(e);
                    }
                }
            }
        }
        let names: Vec<String> = stored
            .iter()
            .filter_map(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .collect();
        let new = imports::NewBatch {
            source_file: self.names().join("; "),
            format: if self
                .files
                .iter()
                .all(|f| crate::import::ofx_invest::is_ofx(&f.text))
            {
                imports::ImportFormat::Qfx
            } else {
                imports::ImportFormat::Csv
            },
            sha256: Some(self.sha256()),
            archive_path: (!names.is_empty()).then(|| names.join("; ")),
        };
        let result = write::run(
            db,
            clock,
            &plan,
            &parsed,
            &self.names(),
            options,
            &new,
            dry_run,
        );
        let keep = matches!(&result, Ok(r) if r.committed);
        if !keep {
            for p in &stored {
                let _ = std::fs::remove_file(p);
            }
        }
        result
    }
}
