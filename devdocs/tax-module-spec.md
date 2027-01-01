# Kansha Tax Planner — Requirements and Phased Plan

|                      |                                                                                       |
| -------------------- | ------------------------------------------------------------------------------------- |
| **Document version** | 0.6 (draft)                                                                           |
| **Last updated**     | 2027-01-01                                                                            |
| **Owner**            | Stan                                                                                  |
| **Status**           | Draft for Stan's review. Post-1.0.0 work: nothing here goes into 0.9x (spec §21)      |
| **Replaces**         | `devdocs/tax-planning-design.md` (2026-11-02, deleted; in git at 439f4ec). Its content is carried into this file; "design note Qn" below cites its §12 questions |
| **Reference model**  | A private 2026 workbook, not in the repository (the "workbook")                       |

---

## 1. Purpose

Bring the 2026 tax workbook into Kansha as an optional module that
reads the book and answers four questions:

1. What will I owe this year, federal and state?
2. How much must I pay, by when, to avoid an underpayment penalty,
   including by the annualized method?
3. How large a Roth conversion fits under a chosen bracket ceiling,
   and what does it cost?
4. How do a few what-if scenarios compare side by side?

**Scope [S].** Very good estimates of federal and state tax owed
during the year. Nothing more:

- no forms, no e-file, no return preparation;
- one state, full-year resident;
- every screen says "estimate".

**Other states without a release [S].** Kansha will be offered to the
public, and people in other states will want their state. A state
must be addable to an installed Kansha without a new release. So tax
law is not compiled into Kansha: it ships in **tax packs** that
Kansha loads at run time (§5). Federal law is a pack too.

The module must not grow the core. Tax law changes every year, and
the ledger should not change because of it.

## 2. Where this plan comes from

The plan merges four sources:

- **The design note** (`tax-planning-design.md`). This defines the
  engine and year-file approach, the input mapping, scenarios and
  headroom, plus 20 open questions.
- **The workbook as extended in December 2026.** This added the
  bracket-ceiling analysis, the annualized-installment sections
  (federal and Virginia), the daily penalty calculation, and the
  OBBBA rules. It also gave Stan's answers to several of the note's
  questions (§13).
- **A ChatGPT architecture review.** It had no access to the code.
  §2.1 lists what this plan takes from it and what it corrects.
- **The tax-pack design (2026-12-11).** Stan asked for states that
  can be added without a release, and for that to fail as rarely as
  possible. §2.2 gives the reasoning.

### 2.1 The ChatGPT review: kept and corrected

**Kept:**

| Idea                                                                 | Where           |
| -------------------------------------------------------------------- | --------------- |
| Build a first-class built-in module that can be switched off         | TAX-010, TAX-020 |
| Keep a pure engine with no UI or database dependency, so it is testable without the app | TAX-030         |
| Keep the module out of SQL; it uses Kansha's services                | TAX-040         |
| Version the tax rules by year and jurisdiction; each calculation names its rules | TAX-110, TAX-150 |
| Keep facts from the book separate from facts entered for tax         | TAX-300, TAX-320 |
| Save reproducible snapshots, so a past estimate does not change silently when the book is edited | TAX-560 |
| Treat scenarios as first-class; a scenario never writes to the ledger | TAX-520         |
| Give estimated payments their own section (safe harbor, installments, annualized method) | §8              |
| Build the engine before the screens                                  | §12             |
| Use the workbook as the reference, with an ongoing regression test   | TAX-810         |
| Keep the engine independent of how it is presented, so another front end could call it later | TAX-030, §14 |

**Dropped in 0.2.** The review advised against a dynamically loaded
plugin and against a generic form framework. Both are now needed:
packs are loaded at run time (§5), and their inputs and results are
drawn by generic views (TAX-720, TAX-710). The packs hold data and
sandboxed scripts only, never native code or UI code.

**Corrected (assumptions that do not hold for Kansha):**

| ChatGPT assumed                                         | Kansha's actual rule                                                                                       |
| ------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| TypeScript holds domain logic and services              | No logic or money math in TypeScript (D-30, CONVENTIONS §3). Engine and services are Rust. Svelte only displays. |
| Tax rules as `.ts` files (`rules/federal/2026.ts`)      | Tax packs: TOML data plus sandboxed Rhai scripts, run by Rust (TAX-110, TAX-170)                           |
| A `src/modules/tax/{domain,services,repositories}` tree | Rust crate `crates/kansha-tax` plus Svelte views in `src/views/tax/` (TAX-020, §17.4)                      |
| A `tax_rule_versions` table                             | Installed packs are kept in the book by hash; a saved estimate records the hashes it used (TAX-190, TAX-560) |
| Wages, dividends and so on come from "income records"   | They come from **tax lines** (CAT-050), aggregated the same way the Tax Schedule report (RPT-145) does, so the planner and the report always agree (TAX-310) |
| An MCP server was "recently explored" and is the natural next consumer | There is no MCP code or spec. The command line is write-only by design (CLI-050): nothing returns book data. Reading tax figures from outside Kansha would be a new security decision (§14) |
| IRMAA and Social Security are core inputs               | Not needed at first. Both are later phases (§13)                                                           |
| A worksheet upload is needed to start                   | The workbook is already mapped (§15), and its numbers are verified fixtures (TAX-810)                      |

### 2.2 Why tax packs, and what still needs a release

**Options considered** for adding a state to an installed Kansha:

| Option | Verdict |
|---|---|
| Native plug-in (`.so`/`.dll`) | No. Rust has no stable binary interface. It needs `unsafe`, a build per platform, and it runs outside code with full access to an encrypted book. |
| Svelte loaded at run time | No. It loads outside JavaScript into the app, against Tauri's security model. |
| WebAssembly module | Workable and sandboxed, but the toolchain is heavy for volunteer authors and the runtime is a large dependency. |
| TOML only | Safe, but cannot express the odd rules (NY recapture, PA income classes, Virginia's spouse adjustment). |
| **TOML plus a sandboxed script (Rhai)** | **Chosen.** Rhai is pure Rust, needs no `unsafe` from Kansha, and can be built without floats (TAX-170). |

**What forces a release.** A sandboxed script can compute anything,
so computation will not be what forces a release. A release is needed
when a pack needs **data it cannot reach**, an **input it cannot
describe**, or a **result it cannot show**. The design spends its
effort on those three: broad data access (§7), a rich form
description (TAX-720), and generic results (TAX-710).

**Still needs a release:**

- a bug in the runtime or a primitive;
- an input field type or form pattern not covered by TAX-720;
- ledger data in a shape the facts layer does not expose;
- a new pack API version (TAX-180);
- a breaking change in Rhai.

The Phase 0 coverage study (§12) is there to make these rare.

## 3. Conventions

Requirement IDs are `TAX-NNN`, in steps of 10, and are never reused
once this plan is approved. (0.2 renumbered §5; nothing was approved
or built under 0.1.) The ranges:

| Range   | Area                         |
| ------- | ---------------------------- |
| 0xx     | Module boundary              |
| 1xx     | Tax packs                    |
| 2xx     | Primitives and the federal pack |
| 3xx     | Facts from the book and entered facts |
| 4xx     | Estimated payments and penalty |
| 5xx     | Planning                     |
| 6xx     | State                        |
| 7xx     | Screens                      |
| 8xx     | Verification                 |
| 9xx     | Later                        |

Tags:

- **[P0] to [P6]** give the phase (§12). **[Later]** means not
  phased yet.
- **[S]** means Stan said it. **[R]** is a recommendation awaiting
  Stan's decision.

All Kansha conventions apply unchanged, inside scripts too:

- Money is `i64` cents. Intermediate math uses `rust_decimal`, rounded
  half-even at the end of each line unless the pack declares the
  rounding the law requires (TAX-240).
- Dates are date-only. "Today" comes from the injected `Clock`.
- STRICT tables. Writes go through `Db::write`, with an audit entry.
- No `unsafe`.

CONVENTIONS §3 carries the crate and sandbox rules (amended in spec
0.7.136).

## 4. Module boundary (TAX-0xx)

- **TAX-010** [P4][R] **Built-in, switchable.** The tax planner is
  compiled into Kansha and turned on or off in Settings. Off by
  default for a new book. When it is off:
  - no menu entry and no Insights card appear;
  - no tax command runs;
  - the book is unchanged.

  No Cargo feature flag: a second build only doubles the CI matrix
  for no gain.
- **TAX-020** [P1][S] **Its own crate.** `crates/kansha-tax` depends
  on `kansha-core`; core never depends on it. Cargo then enforces the
  boundary: the tax code can reach only core's public API, so it
  cannot use SQL or internals.
  - CONVENTIONS §3 now reads "All financial logic lives in
    `kansha-core` and `kansha-tax`, neither with a Tauri dependency".
  - One crate holds the runtime for every jurisdiction. Federal and
    state law are packs, not crates.
  - Tax commands go in `src-tauri/src/commands/tax.rs` as thin
    handlers.
- **TAX-030** [P1][R] **Pure engine.** `kansha_tax::engine` takes a
  `TaxSituation` (people, facts, entered facts, pack inputs, packs)
  and returns a `TaxResult`. It has no database, Tauri, clock or file
  input/output. Everything else (gathering, projection, scenarios,
  pack install, persistence calls) is in `kansha_tax::service`, which
  uses the engine.
- **TAX-040** [P4][R] **Read-only facts facade in core.** Core gets a
  public module, `kansha_core::facts_api`, that returns dated amounts
  by tax line, lot disposals with dates and holding period, Roth
  conversions, scheduled occurrences with tax lines, and the
  transactions behind any figure.
  - It is read-only, and it reuses the code that RPT-140 and RPT-145
    already use (`reports::facts`, `reports::tax`).
  - A later module (retirement projection, budget forecasting) uses
    the same facade.
- **TAX-050** [P4][R] **Tax tables stay in core persistence.** One
  migration chain and one schema version, so the tables exist even
  when the module is off. Core's `persistence` issues all SQL against
  them, as for every other table (spec §17.2). An empty table costs
  nothing.
- **TAX-060** [P4][R] **Removable data.** Settings > Tax planner >
  "Delete tax planning data…" clears every `tax_*` table after
  confirmation, with a backup first and an audit entry.

## 5. Tax packs (TAX-1xx)

A **tax pack** holds one jurisdiction's law for one tax year:
`us/2026`, `va/2026`. Rust holds the runtime and a library of
primitives (TAX-200). The pack holds the law.

- **TAX-110** [P1][R] **Pack layout.** A pack is a folder in the
  source tree and a single `.ktaxpack` file (zip, using core's
  existing `zip` crate) when distributed:

  ```
  va-2026/
    pack.toml        # meta, inputs, stages, result sections
    rules/*.rhai     # scripts, only where TOML stages do not fit
    tests/*.toml     # worked examples; at least one is required
    MANIFEST         # path and SHA-256 of every file above
    SIGNATURE        # optional: ed25519 over MANIFEST (TAX-160)
  ```

  `pack.toml` follows the scenario TOML rules: amounts and rates are
  strings, inline tables on one line. Its `[meta]` holds:
  - id (`va/2026`), jurisdiction, tax year, and kind (`federal` or
    `state`);
  - pack version (semver; `1.0.2` corrects `1.0.1`);
  - `api` (the pack API version it needs) and `capabilities` (TAX-180);
  - `sources` (the Rev. Proc., the act, the state instructions);
  - `status` (`draft` or `final`);
  - `reads`: the other pack it reads lines from (a state reads
    `us/<year>`).
- **TAX-120** [P1][R] **Stages in TOML, scripts for the rest.**
  - A pack runs a fixed order of stages: income, adjustments,
    deductions, exemptions, taxable income, tax, credits, payments.
  - Each stage is a list of entries. An entry is either a primitive
    with its numbers (`kind = "phaseout"`, `amount = "12000"`) or a
    call to a script in `rules/`.
  - Scripts are thin glue: the arithmetic of brackets, phase-outs and
    the like stays in Rust primitives that scripts call.
  - A year that changes only numbers is a new pack made by copying
    and editing `pack.toml`.
  - A new kind of rule (OBBBA added five) is a script in a pack
    update, not a Kansha release.
- **TAX-130** [P1][R] **Validation on load.** A pack is refused, with
  a clear message naming the file and line, if:
  - its MANIFEST does not match its files;
  - it needs a newer pack API or a capability Kansha lacks ("This
    pack needs Kansha 1.3 or later");
  - it names an unknown primitive, stage or input type;
  - a script does not compile under the sandbox (TAX-170);
  - a filing status lacks a number, brackets do not ascend, or a rate
    is outside 0–1;
  - it reads a pack that is not installed.
- **TAX-140** [P1][R] **A pack must pass its own tests.** Each test in
  `tests/` gives a situation and the expected lines, to the cent.
  Kansha runs them when the pack is installed and when an embedded
  pack first loads; any failure refuses the pack and shows the
  differing lines. The tests are the IRS and state worked examples
  where they exist.
- **TAX-150** [P1][R] **Every result names its packs.** A `TaxResult`
  carries the id, version, status, trust level (TAX-160) and MANIFEST
  hash of each pack used. The screen marks results from a `draft` or
  unverified pack.
- **TAX-160** [P1][S] **Signed packs.** Official packs carry an
  ed25519 signature over their MANIFEST (`ed25519-dalek`, verify
  only).
  - The public keys are compiled into Kansha, each with the tax years
    it may sign. The signing key is kept offline by Stan and never
    enters the repository or CI.
  - **Official:** signed by a compiled-in key. Packs embedded in the
    binary are official.
  - **Community, unverified:** unsigned, or signed by an unknown key.
    Installing one needs a confirmation that names the risk: the
    figures may be wrong. Results from it carry an "unverified"
    badge.
  - A bad signature (the files changed after signing) refuses the
    pack outright.
- **TAX-170** [P1][S] **Script sandbox (Rhai).** Rhai is the only
  scripting language in Kansha. The engine is built with `no_float`,
  `decimal`, `no_time`, `no_custom_syntax` and `sync` (workspace
  Cargo.toml), and configured so that:
  - there are no floats: numbers are `i64` or `rust_decimal`;
  - there is no file, network, clock or database access, and no
    `eval`;
  - imports resolve only to scripts inside the same pack;
  - limits apply to operations, call depth, expression depth, and
    string, array and map size; going over refuses the pack at test
    time and stops a computation with an error, never a partial
    result;
  - scripts see only the pack API (TAX-180): the situation, earlier
    lines, the read pack's lines, and the primitives;
  - `print` and `debug` go to the line trace, nowhere else;
  - each script is compiled once and cached.

  A bad script can give a wrong number. It cannot reach the book.
- **TAX-180** [P1][R] **Pack API versioning.** The pack API (stages,
  primitives, input types, situation fields, script functions) is
  versioned with semver.
  - Kansha supports every pack with API `1.x` up to its own minor.
    A minor version only adds.
  - Capabilities name optional parts (`lot_detail`, `tax_attr`,
    `repeating_inputs`). A pack declares the ones it uses.
  - Breaking the API means a new major and a release. It should
    never be needed for a new state (§2.2).
- **TAX-190** [P4][S] **Install, update, keep.** Packs are installed
  from a `.ktaxpack` file in the pack manager (TAX-760).
  - Installed packs are stored in the book (`tax_pack`, by MANIFEST
    hash), so backup, restore and another computer carry them.
  - For each id the newest valid version is used. An installed pack
    overrides an embedded one of the same id only when its version is
    newer, and the screen says so.
  - Every version a saved estimate used is kept, so the estimate can
    be checked again later (TAX-560). Removing a pack hides it; it is
    deleted only when no saved estimate uses it.
  - No network access. Checking for updates is [Later] (TAX-970).

## 6. Primitives and the federal pack (TAX-2xx)

- **TAX-200** [P1][R] **Primitives**, in Rust, callable from TOML
  stages and from scripts. Each is tested in Rust (TAX-830).
  - **Brackets:** graduated, flat, recapture (NY), and tax tables in
    bands computed at the midpoint (some states require tables;
    federal uses the formula, TAX-250).
  - **Stacking:** preferential income on top of ordinary income, by
    band (the federal capital-gain worksheet).
  - **Phase-outs:** linear, stepped ("per $2,500 or fraction"), cliff.
  - **Rounding** as a parameter: half-even, half-up, truncate, whole
    dollars.
  - **Allocation** between people, with a deterministic remainder.
  - **Age** at year end, using the IRS "day before your birthday"
    rule.
  - **Lookups** by filing status, by count, or by income range.
  - **Standard or itemized**, and **min, max, clamp**.
  - **Estimated payments:** regular and annualized installments,
    day-count penalty (§8).

The federal pack's rules for the first version. Those marked † are
already checked in the workbook. The rest come from the design note.
They are the content of `us/2025` and `us/2026`, not Rust code.

**Income**

- **TAX-210** [P1]:
  - ordinary income †: wages, interest, ordinary dividends, IRA
    distributions, Roth conversions, short-term gains, the taxable
    state refund, other income.
  - capital gains †: net short-term and long-term gains from lot
    disposals, plus capital-gain distributions. The $3,000 loss limit
    applies, with the carryover entered in and shown out.
  - state refund taxability †: the tax-benefit rule, as in the
    workbook's Other Income H1–H9.

**Deductions**

- **TAX-220** [P1]:
  - standard deduction †, with the 65+/blind additions, and the
    dependent's limited standard deduction.
  - senior bonus †: $6,000 per person 65+, 2025–2028, phasing out at
    6% over $150,000 MAGI for MFJ.
  - itemized: SALT under the cap phasedown † ($40,400, phasing down
    30% over $505,000, $10,000 floor); real estate and personal
    property taxes †; mortgage interest; medical over 7.5% of AGI;
    charitable with the 0.5% floor †, the AGI limits and the 2/37
    reduction †.
  - non-itemizer charitable †: $2,000 MFJ.
  - QBI deduction †: an entered amount.
  - The larger of standard and itemized is used, and the screen shows
    both.

**Tax and credits**

- **TAX-230** [P1]:
  - ordinary brackets †, for all five filing statuses (D2).
  - long-term gains and qualified dividends stacked at 0/15/20% †.
  - NIIT † (3.8%).
  - additional Medicare (0.9%).
  - early distribution (10%, an entered exceptions amount).
  - simple foreign tax credit.
  - **dependents [S]:** child tax credit and credit for other
    dependents, with the phase-out and the refundable part; head of
    household status. The workbook has none of this, so the tests are
    the IRS worked examples only.
- **TAX-240** [P1][R] **Lines.** Every computed amount is a **line**:
  - with a stable id matching the form line where there is one
    (`f1040.11`, `schA.5a`, `va760.9`), so a state pack can read any
    federal line, not just AGI;
  - with a **role** where it has one: `agi`, `magi`, `taxable_income`,
    `ordinary_taxable_income`, `total_tax`, `marginal_rate_base`.
    Planning uses roles only (TAX-530), so it works with any state;
  - converted to `Money` when written, with the pack's declared
    rounding (default half-even to the cent);
  - with a **trace**: its inputs, down to the facts and transactions
    (TAX-310).

  `TaxResult` carries each line the workbook shows on Summary and Fed
  Calcs. Tests compare lines, not only the total (TAX-810).
- **TAX-250** [P1][R] **Federal by formula, in cents.** The federal
  pack does not apply the IRS Tax Table ($50 bands, used below
  $100,000 of taxable income). The difference is a few dollars, and
  the workbook uses the formula too (design note Q13).

## 7. Facts (TAX-3xx)

What a pack can read decides whether a new state needs a release, so
this is broad from the start (§2.2).

- **TAX-300** [P4][R] **The book is the source.** No book amount is
  ever typed into the planner. Where each fact comes from (design note
  §4.1):

  | Fact                          | Source                                                                       |
  | ----------------------------- | ---------------------------------------------------------------------------- |
  | Wages, withholding            | W-2 tax lines                                                                |
  | Interest                      | Schedule B Interest                                                          |
  | Dividends, qualified share    | Schedule B Dividends; 1099-DIV Qualified dividends; capital-gain distributions |
  | Capital gains                 | Lot disposals by holding period, taxable accounts only (LOT-160)             |
  | IRA distributions, withholding | 1099-R lines; retirement distributions (migration 0023)                     |
  | Roth conversions              | INV-070: taxable part, nontaxable part, amounts withheld                     |
  | Estimated payments            | "Fed. estimated tax, quarterly" and "State estimated tax, quarterly", **with dates** |
  | State refund                  | 1099-G State and local tax refunds                                           |
  | Itemized deductions           | Schedule A lines: real estate taxes, personal property taxes, state tax, charity cash and non-cash, mortgage interest, medical |
  | DAF gifts                     | Deposits into a DAF-type account (migrations 0006–0007)                      |

- **TAX-310** [P4][R] **Same aggregation as the Tax Schedule.** For
  any tax line and period, the planner's actual figure equals the Tax
  Schedule report's (RPT-145). A test checks this on the sample book.
  Every planner figure opens its transactions, as report drill-down
  does.
- **TAX-320** [P4][R] **Entered facts, per tax year.** These carry
  forward from the prior year and are changed only when edited
  (design note Q16):
  - filing status and state;
  - prior year: total tax, AGI, state tax (the safe harbors), and
    itemized/standard used and SALT deducted (refund taxability);
  - capital-loss and charitable carryovers;
  - QBI amount.

  State-specific entries (Virginia's subtractions, for example) are
  pack inputs (TAX-370), not fixed fields.
- **TAX-330** [P4][S] **Qualified share of dividends during the
  year.** The 1099-DIV arrives only in February. Until it does, a
  per-security "qualified %" estimates the share. The default is 100%
  for stock funds and 0% for bond and money-market funds, from the
  asset class. A 1099-DIV tax-line amount, once entered, replaces the
  estimate. (Design note Q3, D3. The workbook tags each row by hand.)
- **TAX-340** [Later] **Tax-exempt interest.** There is no built-in
  tax line for it. It is needed for IRMAA and Social Security (design
  note Q4), and by states that tax other states' municipal interest.
  Add it with the first rule that needs it.
- **TAX-350** [P2][S] **People.** The situation has people, not just
  a filing status:
  - taxpayer and spouse: birth date, blind;
  - **dependents [S]:** name, birth date, relationship, months lived
    in the home, student, disabled;
  - Kansha has no person yet: they are entered per tax year in the
    Tax facts dialog (TAX-720) and carry forward.

  Book facts are split by person through an **owner** on each account
  (taxpayer, spouse or joint). Retirement accounts must name one
  person; others default to joint. Many state rules apply per spouse
  (Virginia's spouse adjustment, per-person pension exclusions).
- **TAX-360** [P4][R] **What a pack can read.** Through the pack API:
  - every line of the pack it `reads` (a state reads the whole
    federal result);
  - facts by tax line: a map keyed by tax-line id, dated and by
    person, including tax lines the user creates, not a fixed struct;
  - lot detail (capability `lot_detail`): each disposal with its
    dates, holding period, security and account;
  - people (TAX-350);
  - attributes (TAX-380) and inputs (TAX-370).
- **TAX-370** [P4][R] **Pack inputs.** A pack declares the entries
  the book does not hold. Each has an id, a type (TAX-720), a label,
  help text, an optional tax line to prefill from, and a default.
  Values are stored per tax year and pack id (`tax_input`), and carry
  forward like entered facts.
- **TAX-380** [P4][R] **Extensible attributes.** A `tax_attr` table
  (entity kind, entity id, key, value) holds facts a pack declares
  about accounts, securities or categories. Example: "issuing state"
  on a muni bond fund, for a state's in-state exemption. A new
  attribute needs no schema change and no release. The account owner
  of TAX-350 is the first one.

## 8. Estimated payments and penalty (TAX-4xx)

The workbook does all of this, checked by hand. Estimates may be paid
from taxable accounts, with nothing withheld [S]. The calculations are
primitives (TAX-200); each pack supplies its numbers.

- **TAX-400** [P3][R] **The pack declares the schedule.** The
  estimated-tax due dates (already moved for weekends and holidays),
  the safe-harbor percentages and AGI threshold, the de minimis
  amount, the annualization periods and factors, and the
  underpayment interest rate for each quarter. Nothing is computed
  from the calendar.
- **TAX-410** [P3] **Required annual payment.** The lesser of:
  - 90% of the current year's tax;
  - the prior-year safe harbor: 100% of last year's tax, or 110% if
    AGI is over $150,000.

  Virginia uses 90% of current or 100% of prior. The $1,000
  (federal) and $150 (Virginia) de minimis amounts apply.
- **TAX-420** [P3] **Regular installments.** 25% per due date.
  Withholding counts as paid evenly through the year unless dated.
- **TAX-430** [P3][S] **Annualized method** (federal Schedule AI,
  Virginia 760C):
  - **Periods** end 3/31, 5/31, 8/31 and 12/31. **Factors** are 4,
    2.4, 1.5 and 1. **Cumulative percentages** are 22.5/45/67.5/90%.
  - **Dated income.** Income is placed in a period by its transaction
    date. Dates are free in the book, which removes the workbook's
    undated-row problem.
  - **Installment rule.** Each required installment is the lesser of
    the annualized installment and the regular installment plus any
    unused carryover.

  A user may convert large amounts, some early in the year [S]. This
  is what lets the tax follow the conversion date.
- **TAX-440** [P3] **Penalty by day count.** For each installment:
  - The shortfall accrues at the pack's rate for each quarter until it
    is paid, using the dated payments in the book, or until the
    pack's end date (4/15 of the following year for federal).
  - Each state uses its own rate and end date.

  This replaces the workbook's hidden Penalty Days sheet with exact
  arithmetic.
- **TAX-450** [P3][S] **Payment plan.** For each due date the plan
  shows: required (cumulative), paid, shortfall, and "pay by this
  date to owe no penalty". One action, *Schedule these*, creates
  scheduled transactions (REC) for the remaining payments. This is
  the only place the module writes to the ledger, and only when Stan
  asks (design note Q20, D7).
- **TAX-460** [P5][R] **Insights card.** "Next estimated payment:
  federal $X and state $Y, due 1/15" (design note Q12).

## 9. Planning (TAX-5xx)

Planning runs the same packs on adjusted facts. It reads lines by
role (TAX-240), so it works with any state pack.

- **TAX-510** [P5] **Projection.** For the rest of the year, the
  projection uses:
  - scheduled transactions with tax lines;
  - for unscheduled interest and dividends, a method chosen per line:
    none, annualize year to date, same period last year, or an entered
    amount;
  - entered dated estimates (for example, "wages $800, in pieces
    through August", dated 8/3).

  Base = actual + projection (design note §5).
- **TAX-520** [P5] **Scenarios.** A scenario is base plus adjustments:
  - a Roth conversion (amount, date);
  - realized gains or losses (amount, short- or long-term);
  - an IRA distribution;
  - a charitable gift (cash, DAF or shares);
  - a qualified charitable distribution (QCD) from a traditional IRA
    (amount, date): lowers income, no deduction (INV-075);
  - an estimated payment;
  - other income or deduction (amount, tax line).

  Up to three scenarios show beside the base. A scenario never writes
  to the ledger.
- **TAX-530** [P5][S] **Bracket ceiling (the workbook's D60).** The
  user picks the highest bracket to fill (24/32/35/37%). The meaning
  is: fill this bracket, do not go into the next one. 37% means no
  limit. The screen shows:
  - ordinary taxable income (excluding long-term gains and qualified
    dividends);
  - the ceiling;
  - the room left;
  - the bracket of the last dollar now.
- **TAX-540** [P5][R] **"Conversion to fill" solver.** The workbook's
  room left is not the conversion that fills the bracket. Each added
  dollar also shrinks the senior bonus (6% phase-out) and can move
  gains from the 0% band into 15%. The engine therefore finds the
  largest conversion, to the cent, that keeps ordinary taxable income
  at or below the ceiling. It uses bisection on the pure engine,
  which is deterministic. The screen shows the amount found, its
  federal and state tax, and the installments it adds (for
  example, "the 32% bracket fills at about $400,000"; an invented
  figure). The solver runs the packs many times, which sets the speed
  budget of TAX-870.
- **TAX-550** [P5] **Headroom and marginal rate.** These are
  measured from base or from a scenario:
  - **Headroom:** room to the top of the current bracket, to the 0%
    and 15% gain ceilings, to the NIIT threshold, to the start and
    end of the senior bonus phase-out, and to the SALT phase-down.
    A pack may declare more thresholds of its own (Virginia: the end
    of the age deduction).
  - **Marginal rate:** the tax on the next $1,000 of ordinary income
    and of long-term gain. This shows the stacking effects.
- **TAX-560** [P5][R] **Saved estimates (snapshots).** *Save
  estimate* stores the tax year, the scenario, the date, the inputs as
  gathered (facts, people, entered facts and pack inputs as JSON), the
  packs' ids, versions and MANIFEST hashes, and the result.
  - A saved estimate never recomputes.
  - Comparing a saved estimate with now shows what changed: lines
    whose facts were edited, new transactions, and newer packs.
  - Purpose: "on 12/20 I computed $X and paid it" stays true after
    the book is edited or a pack is updated.

## 10. State (TAX-6xx)

- **TAX-600** [P2][S] **One state, full year.** A tax year has one
  state of residence for the whole year. Part-year, nonresident,
  credits for tax paid to another state, reciprocity and separate
  local returns are out of scope (§17).
- **TAX-610** [P2][R] **A state is a pack.** It `reads` the federal
  pack of the same year and runs after it. Conformity to new federal
  rules is part of the state pack's law, decided per year by its
  author.
- **TAX-620** [P2] **Virginia** †, the pack `va/2025` and `va/2026`:
  - starts from federal AGI;
  - additions and subtractions, including the state refund;
  - standard deduction ($17,500 MFJ) or itemized;
  - exemptions ($930 each, plus $800 for each person 65+),
    and for each dependent;
  - age deduction ($12,000 per person 65+, reduced dollar for dollar
    over $75,000 of AGI);
  - brackets of 2/3/5/5.75%, applied across the full ladder;
  - the spouse tax adjustment (an estimate), as a script;
  - estimated tax and its penalty (TAX-410 to TAX-440 with the
    Virginia numbers).

  Virginia ships embedded and goes through exactly the same path as
  an installed pack, which proves the mechanism.
- **TAX-630** [P6][R] **Other states.** Written as packs by anyone and
  installed without a release (TAX-190). Official ones are signed
  (TAX-160). Kansha ships none beyond Virginia at first.
- **TAX-640** [P0][R] **Local tax on the state return.** Where a local
  tax is computed on the state return itself (Maryland's county tax),
  the state pack computes it from a county input. It is one more
  line, not a second jurisdiction.

## 11. Screens (TAX-7xx)

- **TAX-700** [P4][S] **Planning menu > Tax Planner.** This is a
  top-level menu beside Budget (design note Q15, D6), and it is
  hidden when the module is off. Views live under `src/views/tax/`,
  built from existing components and following `UI-conventions.md`.
- **TAX-710** [P4][R] **Tax Planner view, generic.** Choose a year
  (and, from P5, a scenario). The packs declare the sections, their
  labels and which lines appear; no pack has its own screen. Fixed
  sections around them:
  - Federal and state, as the packs declare (income, deductions with
    standard and itemized side by side, tax, credits);
  - Payments and penalty;
  - Headroom (P5).

  Each figure drills down through its trace to its transactions or to
  the entered fact. Results from a draft or unverified pack carry a
  badge.
- **TAX-720** [P4][R] **Tax facts dialog, with a generic form.** It
  holds the entered facts (TAX-320), the people (TAX-350) and every
  pack input (TAX-370), drawn by one generic Svelte component from
  the pack's declaration. Field types:
  - money, integer, rate, date, yes/no, choice, text;
  - one value **per person**;
  - **repeating groups** (dependents; a state's list of pension
    sources);
  - **conditional visibility** (shown only when another field has a
    value).

  Packs may return validation messages from a script. Missing field
  types and patterns are what usually force UI releases, so this list
  is checked by the coverage study (§12).
- **TAX-730** [P3/P4] **Payments view.** The installment tables, one
  per jurisdiction (TAX-450), with the annualized and regular methods
  side by side.
- **TAX-740** [P5] **Scenarios.** Up to three columns beside the base,
  plus the bracket ceiling and the conversion-to-fill solver.
- **TAX-750** [P4] **Print and Save PDF**, as reports do (RPT-050).
- **TAX-760** [P4][R] **Pack manager** in Settings > Tax planner: the
  installed and embedded packs with id, version, status and trust;
  *Install pack…* from a file, with the TAX-160 confirmation for an
  unverified one; the test results of TAX-140; *Remove*.

## 12. Phases

Each phase ends with its exit criteria met, `just check` green, and
Stan's review. Phases 1 to 3 add no screens and change no schema.

| Phase                       | Content                                                                                       | Exit criteria |
| --------------------------- | --------------------------------------------------------------------------------------------- | ------------- |
| **0: Decisions and pack API** | Stan answers §13.2. CONVENTIONS §3 amended (done in spec 0.7.136). Pack format and pack API v1 drafted. Workbook inputs and results exported to a private fixture (TAX-820). **Coverage study:** paper packs for California, New York (recapture), Pennsylvania (income classes), Massachusetts, New Jersey, Maryland with a county, a flat-tax state, and OBBBA written as if it were new law in a federal pack update. Fix the API until each can be written | Every study pack written against API v1 with no "needs new engine code" note |
| **1: Runtime and federal pack** | `kansha-tax` crate; primitives; pack loader, validation and signature check; Rhai host and sandbox; line trace; pack tests on load; a `kansha-tax` command-line tool that runs a pack's tests and prints traces; `us/2025` and `us/2026` packs, dependents included | IRS worked examples pass; the 2026 workbook's federal lines are matched to the cent, without and with a large conversion (private fixture, TAX-820); a 2025 Form 1040 from the private fixture is reproduced line by line; base plus three scenarios plus one solver run fits the TAX-870 budget |
| **2: People and Virginia**  | People and account owners in the situation (TAX-350); reading another pack's lines; `va/2025` and `va/2026` packs | Workbook VA tax matched, without and with the conversion (private fixture); a 2025 Form 760 from the private fixture is reproduced. Two study packs (NY recapture, Maryland county) made runnable with synthetic tests |
| **3: Estimated payments**   | Safe harbor, regular and annualized installments, day-count penalty, as primitives; schedules from each pack | Workbook installments matched, federal and VA, for a conversion late in the year (private fixture); penalties match the Penalty Days sheet within $1 |
| **4: In the book**          | Facts facade (TAX-040); migration with `tax_pack`, `tax_input`, `tax_attr`, `tax_person` and the entered facts; the switch; Tax facts dialog with the generic form; generic Tax Planner view (actual year to date); Payments view; pack manager; drill-down; print | Planner equals the Tax Schedule for every line on the sample book; on a real book, 2026 equals workbook v4 given the same inputs. **First release with the module (1.1.0).** |
| **5: Planning**             | Projection; scenarios; bracket ceiling; conversion-to-fill solver; headroom; marginal rates; saved estimates; Insights card; *Schedule these* | 2027 is planned in Kansha and in the workbook side by side, and they agree. Then the workbook is retired, as Quicken was (spec §15.7) |
| **6: Upkeep and distribution** | `us/2027` and `va/2027` (draft, then final when checked against the Rev. Proc. and the VA instructions) shipped as signed pack files; the signing procedure and key storage; a pack-author guide; an upkeep checklist | The 2027 packs install on 1.1.x **with no app release**; a 2028 draft pack is made by copying and editing only |

**Timing.** Kansha is in the 0.9x freeze, where only fixes go in
(spec §21).

- Phase 0 is documents only, and can happen now.
- Phases 1 to 3 are a crate that the app does not call. They are
  built on a branch during the freeze, since they ship nothing (D5).
- Phase 4 is the first change users see, after 1.0.0.

Until Phase 5 exits, the workbook stays the tool of record,
for estimated payments and for planning conversions.

## 13. Decisions

### 13.1 Settled [S]

From the workbook work (December 2026):

| Design note Q                | Answer                                                                                                   |
| ---------------------------- | -------------------------------------------------------------------------------------------------------- |
| Q10 Annualized method        | Required, in Phase 3, not later. Uneven income during the year makes it matter.                          |
| Q11 IRMAA                    | Not for a long time. Moved to [Later] (TAX-910).                                                         |
| Q7 Self-employment, rental   | Out of scope.                                                                                            |
| Q19 Multi-year conversions   | Wanted eventually. [Later] (TAX-940).                                                                    |
| Test household (invented)    | MFJ, Virginia; one person 65+. Social Security and loss carryover are not needed at first.               |
| Bracket ceiling meaning      | "Fill this bracket, don't go into the next"; 37% = no limit; measured on ordinary taxable income.        |

From the 0.1 review and the pack design (2026-12-11):

| #   | Question                                                    | Answer |
| --- | ----------------------------------------------------------- | ------ |
| D1  | Separate crate or a module inside `kansha-core`?            | Separate crate, one for all jurisdictions (TAX-020) |
| D2  | Filing statuses: all five, or MFJ only to start?            | Packs carry all five. Phase 1 tests MFJ against the workbook, the others by IRS examples |
| D3  | Qualified-dividend estimate during the year (Q3)            | Per-security %, defaulted from the asset class (TAX-330) |
| D4  | Private fixtures (returns, workbook)                        | `ignored/tax-fixtures/` (git-ignored); CI runs only public tests |
| D5  | Build Phases 1 to 3 on a branch during the 0.9x freeze?     | Yes: no app change |
| D6  | Menu                                                        | Top-level Planning menu (TAX-700) |
| D7  | Should *Schedule these* write scheduled payments?           | Yes, only on request (TAX-450) |
| D8  | Loadable files: signed?                                     | Official packs signed with ed25519; unsigned packs allowed as "unverified" (TAX-160). Replaces 0.1's "unsigned but validated" |
| D9  | States without a release                                    | Tax packs: TOML plus Rhai scripts; federal law is a pack too (§5) |
| D10 | Scope                                                       | Estimates of tax owed during the year only; one state, full-year resident (§1, TAX-600) |
| D11 | Dependents                                                  | In scope: people with dependents, child tax credit and credit for other dependents, head of household (TAX-230, TAX-350) |
| D12 | Dependencies                                                | `rhai` 1.27.0 and `ed25519-dalek` 3.0.0, pinned, added to the workspace |
| D13 | Planning (scenarios, bracket ceiling, conversion solver): still in scope under D10? | Yes. They are estimates under what-ifs, run by the same packs, and they are the workbook's main use |
| D14 | Where installed packs live: in the book, or in a folder beside it? | In the book (`tax_pack`), so backup and restore carry them (TAX-190) |
| D15 | Per-person facts: an owner on each account? | Yes, kept as a `tax_attr`; default joint, retirement accounts must name a person (TAX-350) |
| D16 | Community (unsigned) packs: allowed at all? | Allowed with confirmation and an "unverified" badge (TAX-160). Refusing them would make every state wait for Stan |
| D17 | Who holds the signing key? | Stan, offline; one key per period of years, compiled into Kansha; the procedure written in Phase 6 |

### 13.2 Open

None. D13–D17 were settled on 2026-12-11 as recommended.

Design note Q5, Q6, Q8, Q9, Q17 and Q18 are not needed at
first. They go to [Later] with the rules that need them.

## 14. Later (TAX-9xx)

- **TAX-910** IRMAA: MAGI with tax-exempt interest (TAX-340), the
  table for two years out, and tiers in the headroom view.
- **TAX-920** Social Security taxation (Pub 915 worksheet), once
  benefits start.
- **TAX-930** **Code plug-ins for other modules.** Tax packs use Rhai
  scripts (TAX-170). A non-tax module loaded at run time would need
  its own design; WebAssembly with imports limited to the facts
  facade (TAX-040) is the likely route. Native `.so`/`.dll` loading
  stays ruled out.
- **TAX-940** **Multi-year conversion plan.** Over several years:
  - balances growing at an assumed rate;
  - draft packs indexed by an assumed inflation rate;
  - the senior bonus ending after 2028;
  - RMD start, Social Security start, IRMAA;
  - single-filer brackets for a survivor.

  This is retirement planning: it needs its own design.
- **TAX-950** **External read access (MCP or similar).** Answering
  "what if I convert $50k?" from outside Kansha.
  - It would call the same `kansha_tax::service`; the engine is
    already independent of presentation (TAX-030).
  - It reverses CLI-050's principle that nothing reads book data out.
    It needs its own security decision: what is exposed, how it is
    authenticated, and whether it works while the book is locked.
  - Not before Phase 5.
- **TAX-960** AMT, unrecaptured §1250 gain and 28% collectibles, and
  credits other than for dependents (education, saver's, premium,
  elderly, dependent care). Each is a federal pack update.
- **TAX-970** **Pack distribution:** an opt-in check for pack updates,
  and a catalogue of packs on a website.
- **TAX-980** **Disclaimer** for estimates and for community packs,
  reviewed before the module is offered to the public.
- **TAX-990** **QCD checks** (INV-075, #98). Warnings, not blocks,
  when a QCD is saved:
  - the IRA's owner is under 70½ on the QCD's date (birth date from
    TAX-350);
  - the owner's QCDs for the year pass the yearly limit (indexed; from
    the federal pack, never hard-coded).

  Once RMDs are tracked, a QCD counts toward the year's RMD.
- **TAX-995** **529 education savings** (ACCT-020, #96). Category
  reports list every 529 distribution under Education Distributions
  as money to spend, not taxable income (CAT-065). For the estimate:
  - qualified or not: only the earnings part of a non-qualified
    withdrawal is taxable, with the 10% additional tax;
  - the state deduction or credit for contributions, from the state
    pack (it differs by state);
  - Form 1099-Q (gross distribution, earnings, basis): tax lines, or
    entered as inputs.

## 15. Workbook to module map

| Workbook (v4)                                               | Module                                                      |
| ----------------------------------------------------------- | ----------------------------------------------------------- |
| Input tabs: Wages, Interest, Dividends, Capital Gains, IRA, Other Income, Deductions, Taxes Paid | Facts from the book (TAX-300); the Type dropdowns become tax lines |
| Other Income H1–H9 (refund taxability)                      | Entered prior-year facts plus the federal pack's refund taxability rule |
| Federal Tax Brackets tab, Fed Calcs D2–D22 (numbers)        | `us/2026` pack, `pack.toml`                                 |
| Summary D3–D58 (the federal calculation)                    | `us/2026` pack lines (TAX-240)                              |
| Summary D60–D64 (threshold analysis)                        | TAX-530 and TAX-540                                         |
| Fed Calcs 79–109 (federal annualized), 111–134 (Virginia)   | TAX-430                                                     |
| Penalty Days (hidden)                                       | TAX-440, exact day counts                                   |
| Virginia Tax tab                                            | `va/2026` pack                                              |
| Summary Data Checks rows 68–73, B2 warning                  | Not needed: tax lines and transaction dates are structured. The validation that remains is pack validation and pack tests (TAX-130, TAX-140) |

## 16. Verification (TAX-8xx)

- **TAX-810** [P1–P3] **Workbook goldens.** The workbook's results
  are line-by-line fixtures, kept outside the repository (TAX-820).
  The figures below are invented. They only show what is compared;
  they are not a tax calculation and must not be used as expected
  results. Without a conversion: federal $0, Virginia $2,500. With a
  $400,000 conversion late in the year:
  - ordinary taxable income $400,000;
  - ordinary tax $85,000;
  - 15% on $80,000 is $12,000;
  - NIIT $3,000;
  - federal total $100,000;
  - Virginia $25,000;
  - each installment, federal and Virginia.

  These run on every change where the private fixture is present.
- **TAX-820** [P0] **Private fixtures.** The workbook inputs and the
  2025 federal and VA returns go in `ignored/tax-fixtures/` (D4).
  The tests skip, with a note, when the folder is absent, as in CI.
- **TAX-830** [P1] **Tests first** (money logic). Each primitive has
  Rust tests, including property tests, before it is used. Each pack
  rule has a pack test (TAX-140) from the IRS or state worked
  examples: the Qualified Dividends and Capital Gain Tax Worksheet,
  the Pub 526 limits, Schedule 8812, Form 2210 and Schedule AI
  examples, and the Virginia 760C example.
- **TAX-840** [P1] **Pack tests in CI.** Every embedded pack loads,
  verifies its signature and passes its own tests.
- **TAX-850** [P1] **Properties.** Tax never decreases as ordinary
  income rises. The required installments sum to the required annual
  payment. The conversion-to-fill result is at most the ceiling, and
  one more cent crosses it.
- **TAX-860** [P4] **Agreement with reports.** Planner facts equal
  Tax Schedule totals (TAX-310).
- **TAX-870** [P1/P4] **Performance.** Gathering a year's facts and
  computing base plus three scenarios, and one solver run, fit the
  NFR-040 budget, scripts included. `just perf` gets a tax query.
- **TAX-880** [P1] **Sandbox tests.** Each must be refused or stopped
  with an error, never a partial result:
  - a script using a float, `eval`, a file, or an import from outside
    its pack;
  - a script in an endless loop or deep recursion;
  - a pack whose files changed after signing;
  - a pack that needs a newer API.
- **TAX-890** [P2] **API compatibility.** The coverage-study packs
  (§12) stay as fixtures. Every later Kansha must load them and pass
  their tests, so a 1.x change cannot break an existing pack.

## 17. Deferred (outside this plan)

- Filing forms, e-file, carrying results into next year's return.
- Part-year and nonresident returns, credits for tax paid to another
  state, reciprocity, separate local returns (TAX-600).
- Tax-loss harvesting suggestions. Lot choice remains LOT-110's job.
- Syncing or sharing estimates outside the book.

## 18. Change log

| Version | Date       | Changes |
| ------- | ---------- | ------- |
| 0.6     | 2027-01-01 | Wording only: no personal details in the decisions. |
| 0.5     | 2026-12-28 | Examples use invented figures; expected results are read from the private fixtures (TAX-810, TAX-820). |
| 0.4     | 2026-12-20 | TAX-520: a scenario may add a QCD from a traditional IRA (lowers income, no deduction; INV-075, #98). TAX-990 [Later]: QCD age and yearly-limit warnings, and QCDs counted toward the RMD. TAX-995 [Later]: 529 non-qualified earnings, state deduction for contributions, Form 1099-Q. |
| 0.3     | 2026-12-11 | D13–D17 settled as recommended: planning stays in scope; installed packs kept in the book; account owner for per-person facts; unsigned community packs allowed as unverified; Stan holds the signing key offline. TAX-190 and TAX-350 now [S]. |
| 0.2     | 2026-12-11 | Tax packs: federal and state law ship as packs (TOML plus sandboxed Rhai scripts), loaded at run time, so a state can be added without a release (§2.2, §5). Signed official packs (ed25519). §5 renumbered. Primitives (TAX-200); lines with ids, roles and trace (TAX-240). People and dependents (TAX-350, TAX-230). Broad pack data access: tax lines, lot detail, attributes, inputs (TAX-360 to TAX-380). Generic form and results views (TAX-710, TAX-720); pack manager (TAX-760). Scope: estimates only, one state, full year (TAX-600). Phases rewritten, with a Phase 0 coverage study. D1–D8 settled; D9–D12 added; D13–D17 open. |
| 0.1     | 2026-12-11 | First draft, from the design note, the workbook and the ChatGPT review. |
