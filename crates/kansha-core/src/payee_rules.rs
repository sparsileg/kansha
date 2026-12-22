//! Payee renaming rules for card download rows (MIG-207, #110).
//!
//! A rule is a pattern, not a guess: it matches a download row's name
//! when the name contains the pattern, or starts with it, case ignored.
//! The oldest rule that matches wins. Rules set the payee only; the
//! category stays blank for review. They apply as rows arrive in Review
//! entries, never to rows already waiting there, and only to card
//! downloads (not to entries from the command line or files).

use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::categories::PayeeId;
use crate::date::Timestamp;
use crate::error::Result;
use crate::persistence::{payee_rules as repo, payees};
use crate::text_enum::text_enum;

text_enum! {
    /// How a rule's pattern matches the bank's name.
    pub enum RuleMatch {
        Contains = "contains",
        StartsWith = "starts_with",
    }
}

/// Editable attributes of a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PayeeRuleFields {
    pub kind: RuleMatch,
    /// The bank text to look for, trimmed.
    pub pattern: String,
    pub payee: PayeeId,
}

/// A stored rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PayeeRule {
    pub id: i64,
    #[serde(flatten)]
    pub fields: PayeeRuleFields,
    pub created_at: Timestamp,
}

impl PayeeRule {
    /// Whether this rule renames `bank`.
    pub fn matches(&self, bank: &str) -> bool {
        let name = bank.trim().to_lowercase();
        let pattern = self.fields.pattern.trim().to_lowercase();
        if pattern.is_empty() {
            return false;
        }
        match self.fields.kind {
            RuleMatch::Contains => name.contains(&pattern),
            RuleMatch::StartsWith => name.starts_with(&pattern),
        }
    }
}

/// The rule that renames `bank`: the first of `rules` (oldest first)
/// that matches.
pub fn first_match<'a>(rules: &'a [PayeeRule], bank: &str) -> Option<&'a PayeeRule> {
    rules.iter().find(|r| r.matches(bank))
}

/// The pattern offered for a rule from `bank`: the name up to its first
/// word with a digit or a `#` (a store number or reference code), so the
/// rule also catches the bank's other spellings. The whole name when
/// that leaves nothing.
pub fn suggest_pattern(bank: &str) -> String {
    let words: Vec<&str> = bank
        .split_whitespace()
        .take_while(|w| !w.starts_with('#') && !w.bytes().any(|b| b.is_ascii_digit()))
        .collect();
    if words.is_empty() {
        bank.split_whitespace().collect::<Vec<_>>().join(" ")
    } else {
        words.join(" ")
    }
}

/// What to offer after the payee of a download row was changed in review
/// from the bank's `bank` to `payee`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RuleOffer {
    /// The rule that renames `bank` now, to change to the new payee;
    /// `None` for a new rule.
    pub rule: Option<i64>,
    pub kind: RuleMatch,
    /// Pre-filled, to edit before saving.
    pub pattern: String,
    /// The payee as typed.
    pub payee: String,
}

/// The rule to offer (#110), or `None` when there is nothing to remember:
/// the payee is empty or still the bank's name, or a rule already gives
/// `bank` this payee.
pub fn offer(conn: &Connection, bank: &str, payee: &str) -> Result<Option<RuleOffer>> {
    let (bank, payee) = (bank.trim(), payee.trim());
    if bank.is_empty() || payee.is_empty() || payee.eq_ignore_ascii_case(bank) {
        return Ok(None);
    }
    let rules = repo::list(conn)?;
    Ok(match first_match(&rules, bank) {
        Some(r) => {
            let now = payees::get(conn, r.fields.payee)?.fields.name;
            (!now.eq_ignore_ascii_case(payee)).then(|| RuleOffer {
                rule: Some(r.id),
                kind: r.fields.kind,
                pattern: r.fields.pattern.clone(),
                payee: payee.to_string(),
            })
        }
        None => Some(RuleOffer {
            rule: None,
            kind: RuleMatch::Contains,
            pattern: suggest_pattern(bank),
            payee: payee.to_string(),
        }),
    })
}

/// The rules with their payees' names, oldest first, for renaming rows
/// as they arrive.
pub fn renamer(conn: &Connection) -> Result<Renamer> {
    let rules = repo::list(conn)?;
    let names = rules
        .iter()
        .map(|r| Ok(payees::get(conn, r.fields.payee)?.fields.name))
        .collect::<Result<Vec<_>>>()?;
    Ok(Renamer { rules, names })
}

/// Loaded rules, ready to rename download rows.
#[derive(Debug, Clone)]
pub struct Renamer {
    rules: Vec<PayeeRule>,
    names: Vec<String>,
}

impl Renamer {
    /// The payee name a rule gives `bank`, if any.
    pub fn rename(&self, bank: &str) -> Option<&str> {
        let r = first_match(&self.rules, bank)?;
        let i = self.rules.iter().position(|x| x.id == r.id)?;
        self.names.get(i).map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: i64, kind: RuleMatch, pattern: &str) -> PayeeRule {
        PayeeRule {
            id,
            fields: PayeeRuleFields {
                kind,
                pattern: pattern.into(),
                payee: PayeeId(id),
            },
            created_at: "2026-12-21T00:00:00Z".parse().unwrap(),
        }
    }

    #[test]
    fn contains_and_starts_with_ignore_case() {
        let c = rule(1, RuleMatch::Contains, "costco");
        assert!(c.matches("COSTCO WHSE #1234"));
        assert!(c.matches("  The Costco gas  "));
        assert!(!c.matches("COST CO"));
        let s = rule(2, RuleMatch::StartsWith, "sq *");
        assert!(s.matches("SQ *CORNER CAFE"));
        assert!(!s.matches("PAYPAL SQ *X"));
    }

    #[test]
    fn the_oldest_matching_rule_wins() {
        let rules = [
            rule(1, RuleMatch::Contains, "COSTCO GAS"),
            rule(2, RuleMatch::Contains, "COSTCO"),
        ];
        assert_eq!(
            first_match(&rules, "COSTCO GAS #0567").map(|r| r.id),
            Some(1)
        );
        assert_eq!(
            first_match(&rules, "COSTCO WHSE #1234").map(|r| r.id),
            Some(2)
        );
        assert_eq!(first_match(&rules, "TARGET 00012"), None);
    }

    #[test]
    fn the_offered_pattern_stops_at_a_store_number() {
        assert_eq!(suggest_pattern("COSTCO WHSE #1234"), "COSTCO WHSE");
        assert_eq!(suggest_pattern("AMZN Mktp US*2K4L71 "), "AMZN Mktp");
        assert_eq!(suggest_pattern("SHELL OIL 57444 HOUSTON"), "SHELL OIL");
        assert_eq!(suggest_pattern("SQ *CORNER  CAFE"), "SQ *CORNER CAFE");
        assert_eq!(suggest_pattern("7-ELEVEN 3321"), "7-ELEVEN 3321");
    }
}
