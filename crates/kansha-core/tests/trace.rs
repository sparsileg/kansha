//! Traceability (TEST-070): every [1.0] engine requirement in the TXN,
//! INT, REC, RCN, INV, LOT, POS, and RPT areas is claimed by at least one
//! test or scenario. Run with `just trace`; it lists the IDs no test
//! claims and fails if there are any.
//!
//! A mere mention is no claim. A claim is
//! - the ID in a scenario's `requirements`, under `tests/scenarios/`; or
//! - a comment line `covers: ID, ID` above a test, in
//!   `crates/kansha-core/tests/` or in a `crates/kansha-core/src/` file.
//!
//! An ID the spec does not define fails the check wherever a test file
//! or a scenario names it. The other areas are not required to have
//! claims; the output lists them, so a green check is not taken for more.

// Test helpers panic on setup failure by design.
#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

const AREAS: &[&str] = &["TXN", "INT", "REC", "RCN", "INV", "LOT", "POS", "RPT"];

/// Requirements with nothing to test, and why.
const EXEMPT: &[(&str, &str)] = &[(
    "INT-050",
    "no derived caches exist; every figure is computed from the ledger",
)];

type Ids = BTreeSet<String>;

fn area(id: &str) -> &str {
    id.split('-').next().unwrap()
}

/// Every ID in `text`: 2 to 4 capitals, a hyphen, and 3 digits, as a
/// whole token.
fn ids_in(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, _) in text.match_indices('-') {
        let before = &text[..i];
        let start = before
            .rfind(|c: char| !c.is_ascii_uppercase())
            .map_or(0, |p| p + before[p..].chars().next().unwrap().len_utf8());
        let digits: String = text[i + 1..]
            .chars()
            .take_while(char::is_ascii_alphanumeric)
            .collect();
        let whole = !before[..start]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '-');
        if (2..=4).contains(&(i - start))
            && whole
            && digits.len() == 3
            && digits.chars().all(|c| c.is_ascii_digit())
        {
            out.push(text[start..i + 4].to_string());
        }
    }
    out
}

/// The spec's requirement lines, `- **TXN-010** [1.0]`: every ID it
/// defines, withdrawn ones too, and the ones tagged [1.0].
fn defined(spec: &str) -> (Ids, Ids) {
    let (mut all, mut required) = (Ids::new(), Ids::new());
    for line in spec.lines() {
        let Some((id, after)) = line
            .trim_start()
            .strip_prefix("- **")
            .and_then(|l| l.split_once("**"))
        else {
            continue;
        };
        if ids_in(id) == [id] {
            all.insert(id.to_string());
            if after.starts_with(" [1.0]") {
                required.insert(id.to_string());
            }
        }
    }
    (all, required)
}

/// Claims in Rust: `covers:` lines in the comment above a `#[test]`
/// function, whatever other attributes stand between. A `covers:` line
/// above anything else claims nothing and is an error.
fn rust_claims(text: &str) -> Result<Ids, String> {
    let mut claims = Ids::new();
    let mut open = Vec::new();
    let mut test = false;
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if let Some(list) = line
            .strip_prefix("///")
            .or(line.strip_prefix("//"))
            .and_then(|c| c.trim_start().strip_prefix("covers:"))
        {
            let ids = ids_in(list);
            if ids.is_empty() || !only_ids(list) {
                return Err(format!("line {}: not a list of IDs: {line}", n + 1));
            }
            open.extend(ids);
        } else if line == "#[test]" {
            test = true;
        } else if !line.starts_with("//") && !line.starts_with("#[") {
            if !open.is_empty() && !test {
                return Err(format!("line {}: covers: is not above a test", n + 1));
            }
            claims.extend(open.drain(..));
            test = false;
        }
    }
    Ok(claims)
}

fn only_ids(list: &str) -> bool {
    list.trim()
        .trim_end_matches('.')
        .split(',')
        .all(|p| ids_in(p) == [p.trim()])
}

/// A scenario's `requirements = ["TXN-010", …]`, on one line or several.
fn scenario_claims(text: &str) -> Ids {
    let toml: toml::Table = text.parse().unwrap();
    let mut claims = Ids::new();
    collect_requirements(&toml::Value::Table(toml), &mut claims);
    claims
}

fn collect_requirements(v: &toml::Value, claims: &mut Ids) {
    match v {
        toml::Value::Table(t) => {
            for (k, v) in t {
                if k == "requirements" {
                    for id in v.as_array().unwrap() {
                        claims.insert(id.as_str().unwrap().to_string());
                    }
                } else {
                    collect_requirements(v, claims);
                }
            }
        }
        toml::Value::Array(a) => a.iter().for_each(|v| collect_requirements(v, claims)),
        _ => {}
    }
}

/// IDs of the spec's own areas that it does not define.
fn unknown(text: &str, all: &Ids) -> Ids {
    let areas: BTreeSet<&str> = all.iter().map(|id| area(id)).collect();
    ids_in(text)
        .into_iter()
        .filter(|id| areas.contains(area(id)) && !all.contains(id))
        .collect()
}

fn files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files(&p, ext));
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
    out.sort();
    out
}

#[test]
#[ignore = "run with `just trace`"]
fn every_engine_requirement_is_claimed_by_a_test() {
    let core = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = core.join("../..");
    let spec = fs::read_to_string(root.join("devdocs/kansha-spec.md")).unwrap();
    let (all, required) = defined(&spec);
    let ids: Vec<&String> = required
        .iter()
        .filter(|id| AREAS.contains(&area(id)))
        .collect();
    assert!(ids.len() > 50, "found only {} IDs; spec format?", ids.len());

    let mut claims = Ids::new();
    let mut wrong = Vec::new();
    // This file's own made-up IDs are not about Kansha.
    let own = Path::new(file!()).file_name().unwrap();
    let rust = files(&core.join("tests"), "rs")
        .into_iter()
        .filter(|p| p.file_name() != Some(own))
        .chain(files(&core.join("src"), "rs"));
    for p in rust {
        let text = fs::read_to_string(&p).unwrap();
        match rust_claims(&text) {
            Ok(c) => claims.extend(c),
            Err(e) => wrong.push(format!("{}: {e}", p.display())),
        }
        for id in unknown(&text, &all) {
            wrong.push(format!("{}: the spec has no {id}", p.display()));
        }
    }
    for p in files(&root.join("tests/scenarios"), "toml") {
        // Its own `id` is a scenario's number, not a requirement's.
        let claimed = scenario_claims(&fs::read_to_string(&p).unwrap());
        let list = Vec::from_iter(claimed.iter().cloned()).join(" ");
        claims.extend(claimed);
        for id in unknown(&list, &all) {
            wrong.push(format!("{}: the spec has no {id}", p.display()));
        }
    }

    let exempt = |id: &str| EXEMPT.iter().any(|(e, _)| *e == id);
    let missing: Vec<&&String> = ids
        .iter()
        .filter(|id| !exempt(id) && !claims.contains(**id))
        .collect();
    println!(
        "{} of {} engine requirements claimed by a test ({})",
        ids.len() - missing.len() - EXEMPT.len(),
        ids.len(),
        AREAS.join(", ")
    );
    for (id, why) in EXEMPT {
        println!("  exempt: {id} ({why})");
    }
    for id in &missing {
        println!("  not claimed: {id}");
    }
    let mut others: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for id in required.iter().filter(|id| !AREAS.contains(&area(id))) {
        let n = others.entry(area(id)).or_default();
        n.0 += usize::from(claims.contains(id));
        n.1 += 1;
    }
    println!("areas not checked (claimed of all [1.0]; frontend tests are not counted):");
    for (area, (claimed, of)) in others {
        println!("  {area}: {claimed} of {of}");
    }
    for w in &wrong {
        println!("  wrong: {w}");
    }
    assert!(wrong.is_empty(), "{} wrong citation(s)", wrong.len());
    assert!(
        missing.is_empty(),
        "{} requirement(s) not claimed",
        missing.len()
    );
}

// The check itself, against made-up files (FA-52).

fn set(ids: &[&str]) -> Ids {
    ids.iter().map(ToString::to_string).collect()
}

#[test]
fn a_mention_is_no_claim() {
    let text = "
        //! About AAA-010.
        /// Also AAA-020.
        /// covers: AAA-030, BB-040
        #[test]
        fn one() { let s = \"AAA-050\"; }

        // covers: AAA-060
        #[ignore = \"slow\"]
        #[test]
        fn two() {}
    ";
    assert_eq!(
        rust_claims(text),
        Ok(set(&["AAA-030", "BB-040", "AAA-060"]))
    );
}

#[test]
fn a_claim_must_stand_above_a_test_and_hold_ids() {
    assert!(rust_claims("/// covers: AAA-010\nfn helper() {}\n").is_err());
    assert!(rust_claims("/// covers: the ledger\n#[test]\nfn a() {}\n").is_err());
    assert!(rust_claims("/// covers: AAA-010 and more\n#[test]\nfn a() {}\n").is_err());
}

#[test]
fn scenario_requirements_are_claims_and_their_names_are_not() {
    let text = "name = \"AAA-010 x\"\nrequirements = [\n  \"AAA-020\",\n  \"AAA-030\",\n]\n";
    assert_eq!(scenario_claims(text), set(&["AAA-020", "AAA-030"]));
}

#[test]
fn the_specs_ids_are_its_requirement_lines() {
    let spec =
        "- **AAA-010** [1.0][S] One, see AAA-030.\n- **AAA-020** **[Withdrawn]** Two.\n**Note** x";
    let (all, required) = defined(spec);
    assert_eq!(all, set(&["AAA-010", "AAA-020"]));
    assert_eq!(required, set(&["AAA-010"]));
    // Another area, as in "UTF-816", is not the spec's.
    assert_eq!(
        unknown("AAA-010 AAA-020 AAA-990 UTF-816 AAA-0100", &all),
        set(&["AAA-990"])
    );
}
