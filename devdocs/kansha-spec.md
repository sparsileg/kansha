# Kansha — Requirements, Functional Specification & Design

|                      |                                                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Document version** | 0.7.237 (draft)                                                                                                                                                  |
| **Target release**   | Kansha 1.0.0                                                                                                                                                     |
| **Last updated**     | 2027-01-01                                                                                                                                                       |
| **Owner**            | Stan                                                                                                                                                             |
| **Status**           | Draft. Every [1.0] area is built and in daily use on Stan's book since 2026-10-01; §23 lists what is not built. 0.90.0 is the release preview before 1.0.0 (§21) |

---

## Part I — Overview

### 1. Purpose and Scope

Kansha is a lightweight, local, single-user personal finance
application intended to replace Quicken 2013 for Windows. Version
1.0.0 must allow Stan to:

1. Import existing Quicken data (income/expense history, account
   structure, categories).
2. Enter and manage day-to-day income/expense transactions, including
   robust recurring transactions.
3. Reconcile accounts against statements.
4. Import or seed current investment holdings (lots, cost basis,
   acquisition dates) and track investment activity going forward.
5. Produce the core reports needed for spending review, net worth,
   and tax preparation.

Once 1.0.0 is stable and trusted, additional reports and modules may
be added. The architecture must allow this without structural
rewrites.

### 2. Document Conventions

**Requirement IDs.** Each requirement has a stable ID of the form
`AREA-NNN` (e.g., `ACCT-030`). IDs are assigned in steps of 10 so new
requirements can be inserted between existing ones (e.g.,
`ACCT-035`). IDs are never reused or renumbered; a withdrawn
requirement is marked **[Withdrawn]** and kept for traceability.

**Release tags.**

- **[1.0]** — required for version 1.0.0
- **[Later]** — deferred; the design must not preclude it
- **[TBD]** — release not yet decided

**Source tags.**

- **[S]** — from Stan's original notes or stated in discussion
- **[R]** — Claude's recommendation, pending Stan's decision

Once Stan accepts a recommendation, its tag changes from [R] to [S].

**Placeholders** are marked `⟨PLACEHOLDER: …⟩` and listed in Part V.

### 3. Goals, Priorities, and Non-Goals

**Priorities (in order)** [S]

1. Data accuracy
2. Data protection (no loss, no corruption, no silent changes)
3. Traceability — every number can be explained by drilling down to
   the transactions that produced it
4. Usability for daily entry
5. Extensibility

**Goals for 1.0.0** [S]

- Replace Quicken 2013 for Stan's actual usage: banking/credit card
  registers, ~40 categories, recurring transactions, reconciliation,
  investment tracking with lots and cost basis.
- Run on Kubuntu and Windows; do not preclude macOS.
- Store data in an open, inspectable format (SQLite).

**Non-goals for 1.0.0** [S]

- Direct download from financial institutions (Direct Connect).
  Files the user downloads can be imported (MIG-205 … MIG-208).
  Modular design must allow adding later.
- Financial and tax planning (projections, Roth conversion modeling,
  etc.).
- Multi-user support, cloud sync, mobile apps.
- Multi-currency (USD only) [R]. Typing a foreign amount (REG-036)
  is entry help: what is saved is in dollars.
- Bill pay, invoicing, business features.

### 4. Glossary

| Term                      | Meaning                                                                                                                             |
| ------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| **Account**               | A container of value: bank, credit card, investment, asset, liability.                                                              |
| **Transaction**           | A dated financial event consisting of one or more postings.                                                                         |
| **Posting**               | One line of a transaction affecting one account or category with a signed amount. Postings of a transaction sum to zero internally. |
| **Split**                 | A user-visible transaction divided across multiple categories/transfers. Implemented as multiple postings.                          |
| **Category**              | Classification of income or expense (e.g., Groceries). Hierarchical.                                                                |
| **Tag**                   | Optional cross-cutting label (Quicken calls these "classes"/"tags").                                                                |
| **Transfer**              | Movement of money between two Kansha accounts.                                                                                      |
| **Security**              | A tradable instrument: stock, ETF, mutual fund, bond, money market fund.                                                            |
| **Lot**                   | A quantity of a security acquired on a specific date at a specific cost basis.                                                      |
| **Cost basis**            | Total cost of a lot for tax purposes, including fees.                                                                               |
| **Position**              | Aggregate holding of a security in an account (sum of open lots).                                                                   |
| **Cleared status**        | Unmarked, Cleared (c), or Reconciled (R).                                                                                           |
| **Scheduled transaction** | A recurring or one-time future transaction template.                                                                                |
| **Tax treatment**         | Taxable, tax-deferred, or tax-exempt.                                                                                               |

---

## Part II — Functional Requirements

### 5. Accounts (ACCT)

#### 5.1 Account types

- **ACCT-010** [1.0][S] Support these account types: Checking,
  Savings, Credit Card, Cash, Money Market, Brokerage (taxable),
  Traditional IRA, Roth IRA, HSA, Other Asset, Other Liability. The
  type is fixed when the account is made, except that Edit… may switch
  an account between Checking and Savings, keeping everything else
  (0.7.188): a Quicken bank account comes in as Checking.

- **ACCT-020** [1.0][S] Add account types 401(k)/403(b) and
  Loan/Mortgage (liability). A loan account may hold loan terms that
  split payments and add its reminder (§5.4, LOAN; 0.7.93). Add account
  type Donor Advised Fund (DAF): an investment account that holds
  securities or only cash, in the Investments group (migration 0007).
  Add account type 529 education savings (`education_529`; 0.7.137,
  #96): an investment account that holds plan portfolios or only cash,
  in the Investments group (migration 0027). Its beneficiary goes in
  the description or notes.

- **ACCT-030** [1.0][S] Each account has a **tax treatment** of
  Taxable, Tax-Deferred, or Tax-Exempt, defaulted by type:
  
  - Traditional IRA, 401(k) → Tax-Deferred
  - Roth IRA, HSA (qualified use) → Tax-Exempt
  - Donor Advised Fund → Tax-Exempt (0.7.79): its income and grants
    are not the donor's for tax; the deduction is the contribution
  - 529 education savings → Tax-Exempt (0.7.137): qualified
    withdrawals are tax-free
  - All others → Taxable
  
  > **Correction to original notes:** the draft listed Roth IRA as
  > tax-deferred. Roth accounts are tax-exempt (qualified withdrawals
  > are tax-free), which matters for tax reports and investment income
  > classification.

#### 5.2 Account attributes

- **ACCT-100** [1.0][S] Common attributes for all accounts: name,
  description, account type, financial institution, account number,
  contact phone, home page URL, tax treatment, opening date, show in
  account list, open/closed status. (The navigation bar's buttons,
  accounts included, are chosen in Edit > Navigation Bar, UI-020;
  the schema's `account.show_in_bar` column is unused.)
- **ACCT-110** [1.0][S] Checking/Savings/Money Market additional
  attributes: interest rate.
- **ACCT-120** [1.0][S] Credit Card additional attributes: credit
  limit.
- **ACCT-130** [1.0][S] Investment accounts (Brokerage, IRA, Roth,
  HSA, 401(k), DAF, 529) additional attributes: account subtype, cash handling
  mode (see INV-300).
- **ACCT-140** [1.0][S] Other Asset additional attributes: asset
  subtype (house, vehicle, other), optional link to an associated
  liability account (mortgage or loan).
- **ACCT-150** [1.0][S] Account numbers are displayed masked (last 4
  digits) by default, with an explicit reveal action.
- **ACCT-160** [1.0][S] Each account has an optional free-form notes
  field.

#### 5.3 Account lifecycle

- **ACCT-200** [1.0][S] Create, edit, and close accounts via an
  account edit modal.
- **ACCT-210** [1.0][S] **Closing** an account hides it from default
  views and blocks new transactions but retains all history. Closing
  requires a zero balance (and no open positions for investment
  accounts), or an explicit confirmation to close with a non-zero
  balance. The confirmation also names the active schedules that use
  the account, on it or as a transfer: they end with it, a loan's
  reminder too, and without that the account stays open. A schedule
  cannot be saved on or to a closed account. Reopening the account does
  not bring the schedules back; editing one does (REC-120). Other
  changes made in the account dialog are saved before it closes
  (0.7.210).
- **ACCT-220** [1.0][S] **Deleting** an account is only permitted if
  it has no transactions. Otherwise the user must close it. This
  protects history (see Section 13). The refusal says to delete the
  transactions first or close the account. A loan's terms and
  payment reminder are deleted with its account (LOAN-090).
- **ACCT-230** [1.0][S] Account balance is always derived from
  transactions, never stored as authoritative data (see Section 15.1).
- **ACCT-240** [1.0][S] Accounts can be reordered and grouped in the
  account list. Groups: Banking, Credit, Investments, Retirement,
  Assets, Liabilities, Other (an HSA's default; migration 0005 moves
  HSAs still in Retirement there). The list shows six sections:
  BANKING, CREDIT, INVESTMENTS, RETIREMENT, ASSETS & DEBT (Assets and
  Liabilities, which the Net Worth report keeps apart), and OTHER. Its
  header ("Accounts" and its toggle at the start) is as wide as the
  list; a gear at its end opens Arrange accounts: every section with
  its accounts, each moved up or down within its section or to
  another, stored on Save (an account's place is its `sort_order`).
  The list ends with "Net worth" and today's net worth (as CARD-010).
  With "Show cents in account bar balances" off (SET-080; default on),
  account balances, section totals, and net worth there are whole
  dollars, each rounded half-even in Rust from exact cents, so a total
  can differ from the sum of the rounded lines.

#### 5.4 Loans (LOAN)

A loan is a Loan/Mortgage account (ACCT-020) with stored terms. The
register holds the real balance; the terms say how each payment
splits into principal and interest and drive the payment reminder
(REC-200). Specified 0.7.93; built 0.7.96 (migration 0020).

- **LOAN-010** [1.0][S] The loan screen holds:
  - **Name** (the account's name) and **Type**: Mortgage, Auto,
    Consumer, Student, Commercial, Business, Construction, Home
    Equity.
  - **Loan details:** opening date, original balance, current
    interest rate (annual, LOAN-050), original length (entered in
    months or years, stored in months), compounding period (daily,
    monthly, semi-annually), payment schedule (twice per year,
    quarterly, every other month, monthly, twice per month, every
    other week, weekly), current balance, and the payment
    (principal and interest only; labeled "Payment", since not
    every loan pays monthly).
  - **Payment:** next payment due date; the next payment's computed
    principal and interest (LOAN-030); Other lines (fees, escrow,
    insurance), each a category and an amount; extra principal paid
    with each payment. The total is shown: principal and interest
    plus Other plus extra principal.
- **LOAN-015** [1.0][S] The screen also asks for the lender (the
  reminder's payee, chosen or typed), the account payments come
  from (an open checking, savings, cash, money market, or credit
  card account), and the interest category (any expense category;
  none is built in). Saving a new Loan/Mortgage account in New
  Account opens the loan screen; a loan's register has a Loan
  details… button that opens it again.
  Twice per month asks for its two days, as REC-020 does.
- **LOAN-020** [1.0][S] Rate per payment. With annual rate r,
  compounding m times a year (daily 365, monthly 12, semi-annually 2)
  and p payments a year (twice per year 2, quarterly 4, every other
  month 6, monthly 12, twice per month 24, every other week 26,
  weekly 52), the rate per payment is i = (1 + r/m)^(m/p) − 1. When
  m = p this is r/m exactly. Fractional powers use `rust_decimal`'s
  `maths` feature (D-190). No floats (§19).
- **LOAN-025** [1.0][S] The payment (principal and interest) is
  computed as B·i / (1 − (1 + i)^−n), rounded half-even to cents,
  where B is the original balance and n the original length in
  payments. It shows as soon as the original balance, rate, length,
  compounding, and payment schedule are typed, before the rest of
  the screen is filled in. Stan may type the lender's figure
  instead: "Use the lender's payment figure" opens a field for it;
  a typed payment is kept and marked as typed. A rate change
  (LOAN-050) recomputes a computed payment from the balance before
  the first payment at the new rate (the register's, when that
  payment is past) and the payments left then. When the register had
  no balance yet that day, the first payment it has one for is used
  (0.7.201).
- **LOAN-030** [1.0][S] Each payment's split is worked out from the
  loan account's register balance B on the day before the payment
  date, so extra, late, or missed payments show in the next split:
  - Interest, monthly or semi-annual compounding: B·i.
  - Interest, daily compounding: B·((1 + r/365)^d − 1), where d is
    the actual number of days since the previous payment (the first
    payment: since the opening date). 365 also in leap years.
  - Interest is rounded half-even to cents. Principal is the payment
    less interest; extra principal is added to principal.
  - The last payment is the balance plus its interest when that is
    no more than the payment plus extra principal. Its principal is
    never below zero: when the interest is more than the payment, the
    extra principal pays off the balance. Payment number n
    (the loan's length) always pays off what is left, so the
    rounding of the payment is settled there, as published tables
    do. The schedule then ends.
  - When interest exceeds the payment, the payment is the interest
    alone, principal is 0, and the loan screen warns (no negative
    amortization).
  - Payments are numbered from the first one due after the opening
    date, counting back from the next due date by the payment
    schedule. Days are counted between nominal due dates, before
    any weekend shift. A loan keeps its due day after a shorter month
    (REC-040): due on the 31st, it is due on 28 February and then on
    31 March, also when it is saved in February (0.7.201). A next due
    date typed on another day changes the due day.
- **LOAN-040** [1.0][S] The current balance, what is owed before
  the next payment: when it differs from the register's balance the
  day before the next due date, saving asks, then adds a transaction
  to Opening Balance (the built-in equity category) for the
  difference, so the register's past is left as it is and no expense
  or income is recorded. It is dated today or, when the next payment
  is overdue (the usual case when setting up from a statement), the
  day before it, so the reminder's first split starts from the
  balance typed (0.7.106). Entries after that day are not counted
  into the difference. The screen fills in what the register says is
  owed the day before the next due date; left as it is, it is not
  compared, and nothing is asked (0.7.201). A new loan with an empty register gets its
  whole balance this way. Saving never ends the reminder while a
  balance is owed.
- **LOAN-050** [1.0][S] Rates are kept as a history: each rate has
  the date it takes effect (the first is the opening date). A
  payment uses the rate in effect on its due date. The screen shows
  the current rate; changing it asks for the date it takes effect.
- **LOAN-060** [1.0][S] Saving the loan adds or updates its
  reminder: a schedule (REC-010) in remind mode from the paying
  account to the lender, with the loan's frequency, next due date,
  and an end after the payments left (REC-030, "# left"). Its lines:
  principal and extra principal to the loan account, interest to the
  interest category, and each Other line to its category. Line
  amounts are not fixed: each occurrence is computed by LOAN-030 when
  it is shown or entered; the Calendar's projections (CAL-050)
  assume each earlier payment is made on time. Its amounts and lines
  are edited only on the loan screen; dates, skip, and enter work as
  for any schedule. Editing it from the Reminders list or a
  calendar day opens the loan screen; deleting it is refused. It is
  a fixed, Remind me schedule, shown 7 days before it is due. The
  principal and extra principal are one line, "Principal" (or
  "Principal and extra principal"); the interest line is left out
  when it is 0.00. After each payment is entered, skipped, or given
  back, "# left" is set from the balance, so an extra payment
  shortens it; once the loan is paid off the reminder ends.
- **LOAN-070** [1.0][S] The loan screen shows, on request, the
  amortization table
  from the current balance on: payment number, date, payment,
  principal, interest, extra principal, balance; and the payoff date
  and total interest, with and without the extra principal.
- **LOAN-080** [1.0][S] Loan math is tested first, with expected
  results checked against published amortization tables (monthly,
  biweekly, semi-annual compounding, daily compounding with actual
  days), to the cent (TEST).
- **LOAN-090** [1.0][S] Storage (migration 0020): `loan` (account,
  type, opening date, original balance, original length in months,
  compounding, payment frequency and its days, typed payment or
  none, extra principal, lender, paying account, interest category,
  schedule), `loan_rate` (loan, effective date, rate × 10^6), and
  `loan_other` (loan, category, amount). A closed loan account keeps
  its terms; a deleted one takes its terms and reminder with it,
  once its transactions are gone (ACCT-220). The loan is keyed by
  its account; a NULL payment is computed. Changes are audited
  under the entity `loan`. Merging categories or payees carries the
  loan's along.

### 6. Categories, Payees, and Tags (CAT, PAY, TAG)

#### 6.1 Categories

- **CAT-010** [1.0][S] Categories are either Income or Expense and
  support subcategories (at least two levels; recommend unlimited
  depth [R]). A name cannot contain `:`, which separates the levels
  of a path (`Food:Dining`); a subcategory is made by choosing its
  parent (0.4.1). Names under one parent are unique, ignoring case and
  whatever the kind; a clash names the category in the way, its kind,
  and whether it is hidden or built in (0.7.171). A category's kind is
  fixed once it is created.
- **CAT-020** [1.0][S] Create, rename, move (re-parent), and merge
  categories. Merging reassigns all postings from the source to the
  target and is recorded in the audit log.
- **CAT-030** [1.0][S] Categories cannot be deleted while in use; they
  can be hidden/archived. A payee's memorized default is not a use:
  deleting the category clears that default (0.5.1). Tags likewise.
  Tools > Categories and Tools > Tags show a Used column: transactions
  with a line in the category or carrying the tag (each once),
  schedules with such a line, and for a category loans using it for
  interest or other costs. A subcategory's uses aren't added to its
  parent's. A row used 0 times that could be deleted shows inverted
  with "0 unused"; a parent with subcategories or a built-in category
  does not. The Tags list, like Payees, is only as wide as its longest
  name, Used next to it (0.7.133, #80).
- **CAT-040** [1.0][S] Category flag **Tax-related** (used by tax
  summary reports). The tithable-income and charitable-giving flags
  are **[Withdrawn]** (0.3.22): giving is reviewed with existing
  reports. Their `category` columns were dropped in migration 0008
  (0.7).
- **CAT-050** [1.0][S] Map categories to tax form lines (W-2, 1099-R,
  Schedule A, B, …; built-in list, migration 0003). An account maps
  transfers out of it and transfers into it to a line each (an IRA
  distribution to 1099-R). Schedule D comes from lot disposals, not a
  category. A Roth conversion (INV-070) goes to 1099-R by itself, and
  a QCD (INV-075) to 1099-R Qualified charitable distrib. (0.7.140,
  migration 0028). Money out of a sheltered account goes on its line
  only as far as it is a distribution (CAT-065), tax withheld
  included. A cash account without a line of its own takes the one the
  accounts linked to it share. Tax withheld from a distribution goes on
  its category's line, else on 1099-R's IRA (from a 401(k), Pension)
  federal tax withheld (0.7.204).
  Forms list as Quicken lists them (0.7.6, migration 0010): Form 1040,
  Schedule A, Schedule B, Schedule D, 1099-DIV, W-2, SSA-1099, 1099-R,
  1099-G, 1099-SA, Form 8889. Quicken's tax codes (the QIF category
  list's `R` field) map to built-in lines (`import/tax_codes.rs`); the
  import sets them on the categories it creates (MIG-020).
- **CAT-060** [1.0][S] Built-in system categories for investment
  income and transfers (Dividends, Interest, Capital Gains
  Distributions, Realized Gain/Loss, Investment Fees) that cannot be
  deleted. Retirement Distributions (0.7.120, migration 0023) is one
  too; reports list distributions under it (CAT-065). Education
  Distributions (0.7.137, migration 0027) is one too, for
  distributions from a 529.
- **CAT-065** [1.0][S] A **sheltered account** is one whose tax
  treatment is tax-deferred or tax-exempt, or a cash account linked
  only to such accounts (0.7.120). Its money is not the owner's to
  spend until it leaves. Both rules below apply wherever category lines
  are read: Income/Expense, Itemized Categories and Payees, the Insights
  income figures, and budgets.
  1. A Realized Gain/Loss line in a sheltered account is left out. The
     ledger still holds the posting; lot records, Capital Gains with a
     sheltered account chosen, and the Investments screen still show the
     gain. Dividends and other income stay in reports (budgets: BUD-030).
  2. Money leaving a sheltered account for a non-sheltered one, or as
     tax withheld, is a **distribution**: Income, under Retirement
     Distributions (from a 529, or a cash account linked only to 529s:
     Education Distributions; 0.7.137), on the date it moved, in place
     of the transfer lines.
     The amount is what left that account for non-sheltered ones, plus
     the tax withheld from it: not the other lines of a split deposit,
     nor what the sheltered account's own entry put to a category
     (0.7.204).
     It is listed under the account the money reached (tax withheld:
     under the sheltered account). Tax withheld also stays an expense.
     A trade's linked cash, a Roth conversion, money between sheltered
     accounts, and shares moved in kind are not distributions, except
     that cash to a donor advised fund (or a cash account linked only
     to DAFs) from a sheltered account that is not a DAF is one
     (INV-076, 0.7.140). A QCD (INV-075) is not: it is the charity
     category's expense. The tax reports list the same distributions
     on the account's tax line (CAT-050); a rollover between sheltered
     accounts is on none, out or in (0.7.204).
     A distribution is money now the owner's to spend, not taxable
     income: a qualified Roth or 529 withdrawal is tax-free and is
     still listed (0.7.141, #96).

#### 6.2 Payees

- **PAY-010** [1.0][S] Maintain a payee list built from entered and
  imported transactions.
- **PAY-020** [1.0][S] **Payee completion** (0.7.131, #76, #77;
  replaces QuickFill): typing in Payee offers the visible payees whose
  name starts with the text, ignoring case, that a transaction,
  schedule, or loan uses (0.7.133: a payee Find/Replace moved every
  transaction off is not offered; it stays in Tools > Payees until
  deleted) (REG-120 limits them further). As
  the user types (not after a deletion), the first one completes the
  text in its own spelling, the part not typed selected. Tab or Enter
  takes an exact match, in any case, or else the only payee the text
  starts; the payee's spelling replaces what was typed.
  *Tab rule* (0.7.236, #178), the same in every field that completes
  names: when one name is left in the list for the text typed, or one
  is exactly the text, ignoring case, Tab fills it in, in its own
  spelling. With none or several left nothing more is filled in, an
  empty field stays empty, and text not typed there (a stored name) is
  left alone. When the last change was Backspace or Delete, Tab keeps
  the text, so a new name can be the start of an old one; typing more
  turns the rule back on. It covers the register, schedules (REC-010),
  a loan's lender (LOAN-015), investment transactions (INV-300),
  Review entries, and Find/Replace (REG-170). A payee fills
  in only its name. A payee with a scheduled transaction on this
  account (the schedule's next occurrence however far ahead, not only
  one in REC-130's list (0.7.133); not one that moves investment cash)
  asks "Is this the scheduled payment to X due DATE
  for AMOUNT?": Yes fills the entry from the schedule, the cursor on
  the amount, and saving enters the occurrence (REC-110); No keeps just
  the name. Several ask with a list and None of these. A payee's stored
  defaults (`default_*`) are kept but no longer used or learned.
- **PAY-025** [1.0][S] Tools > Payees lists every payee; "Show hidden
  payees" adds the hidden ones. Rename, hide, merge, and delete work
  from the list (0.7.131; was Memorized Payees, 0.6.12). A Used
  column counts the transactions, schedules, and loans (as lender)
  using each payee, beside the name (the list only as wide as its
  longest name); a row used 0 times shows inverted, the theme's text
  and background swapped, with "0 unused" (0.7.133, #80).
- **PAY-030** [1.0][S] Rename and merge payees (with audit logging).
- **PAY-035** [1.0][S] Edit > Data Cleanup… opens a dialog of
  cleanup actions, each with a checkbox; Clean up (enabled once one is
  checked, "This can't be undone." beside it) runs the checked ones.
  One action: "Clean up unused payees (N)", deleting every payee no
  transaction, schedule, or loan uses, hidden ones included, in one
  write after a bulk backup, each audited and dropped from saved
  report filters as a single delete is. Show… lists them. With none
  it reads "(none)" and can't be checked. The dialog stays open,
  says how many were deleted, and recounts. No undo (0.7.133, #78).
- **PAY-040** **[Withdrawn]** (0.7.121) Payee renaming rules for
  imported transactions (e.g., "COSTCO WHSE #1234" → "Costco").
  Find/Replace (REG-170) renames payees on existing transactions and
  merge (PAY-030) joins the variants; no ongoing import feeds new
  ones. Rules come back with MIG-200 if it is built.

#### 6.3 Tags

- **TAG-010** [1.0][S] Transactions and individual split lines may
  carry zero or more tags. A one-line entry keeps its tag on the
  transaction itself; one found on its category line shows in the
  entry row's Tag box, and saving moves it there, so the box, the
  register, and what is saved agree (#70, 0.7.127). The Tag box's New
  tag… makes the tag on Enter, Tab, or leaving the box with a name
  typed (a name in use, any case, picks that tag); Esc, or an empty
  box, goes back to the list. Save waits for the tag (#67, 0.7.127).
- **TAG-020** [1.0][S] Tags can be created, renamed, merged, and
  hidden.
- **TAG-030** [1.0][S] Reports can filter and group by tag. Group
  by tag: Tax Summary (RPT-140), the comparison reports (RPT-210),
  and the itemized reports (RPT-205). A line's tag group is its set
  of tags, names in order ignoring case ("Trip, Work"), whatever order
  they were added in, so a line counts once and the groups add up to
  the total; untagged lines are under "(No tag)", last (0.7.59).

### 7. Transactions and Register (TXN, REG)

#### 7.1 Transaction content

- **TXN-010** [1.0][S] A banking transaction has: date, payee, amount
  (payment or deposit), category or transfer account, tag(s), memo,
  check number, cleared status, notes. No single amount may be above
  10,000,000,000.00, typed or read from a file, here and in every other
  place an amount is entered; one already in a book is still read, and
  may stay in a transaction that is edited (0.7.210).
- **TXN-020** [1.0][S] **Splits:** a transaction may be split across
  multiple categories and/or transfers, each line with its own amount,
  category, tag, and memo. Split lines must sum to the transaction
  total; the UI must show any unassigned remainder and prevent saving
  until it is resolved. A line the app filled with what was left
  follows the total and the other lines, worked out by Rust, until
  the user types in it; when nothing is left it goes empty (0.7.131,
  #74). While the remainder is zero and every line with an amount
  has a category or transfer account, the split panel's Add line
  button is Enter (Save when editing), saving as the row's does; it
  is Add line again once the remainder isn't zero or is unknown, or a
  line with an amount has none (0.7.133, #79).
- **TXN-030** [1.0][S] **Transfers:** a transfer between two Kansha
  accounts is a single transaction appearing in both
  registers. Editing either side updates both; deleting either side
  deletes (or voids) the whole transaction.
- **TXN-040** [1.0][S] **Void:** a transaction can be voided (amount
  zeroed, marked VOID, original values preserved in the audit log) as
  an alternative to deletion.
- **TXN-050** [1.0][S] Deleting or editing a **Reconciled**
  transaction requires explicit confirmation and is recorded in the
  audit log with before/after values. Every question and message names
  a record by its name, date and amount, never by a number of the
  program's own, and holds no text of the database's (0.7.215).
- **TXN-060** **[Withdrawn]** (0.7.159) Attachments (receipts,
  statements) linked to transactions. Scanned receipts kept in a
  folder beside the book serve; the memo can name the file. Not
  planned (#53).
- **TXN-070** [1.0][S] Every transaction has an immutable internal ID
  and creation timestamp, and records its origin (manual entry, import
  batch ID, scheduled transaction ID).

#### 7.2 Register view

- **REG-010** [1.0][S] Register columns: Date, Num (check number) [R],
  Payee, Payment/Charge, Deposit [R], Category, Tag, Memo, Clr, Balance.
  
  > **Decided (D-10):** separate Payment and Deposit columns (as in
  > Quicken), which reduces sign errors during entry. The entry row has
  > both fields; typing an amount in one clears the other. Stan's draft
  > had a combined column.
  > The two columns are named for the account as in Quicken (0.7.65,
  > 0.7.70): a credit card's Charge and Payment; a cash account's Spend
  > and Receive; a loan's or other liability's Increase and Decrease; an
  > other asset's Decrease and Increase; others Payment and Deposit. The
  > entry row and its messages use the same names, and the schedule
  > dialog's Transaction type names them so for its account (an
  > investment account's: Cash out and Cash in).
- **REG-020** [1.0][S] Running balance is computed in date order
  (tie-broken by entry order) and reflects all transactions up to that
  row.
- **REG-030** [1.0][S] Inline entry and editing at the bottom of the
  register, keyboard-driven: Tab moves between fields; Enter saves;
  Esc cancels; `+`/`-` adjusts date; `t` sets today. A short date
  ("3/5") is written out in full, year from today, on leaving the
  field (0.7.51); so are schedule start and end dates, an occurrence
  date, the filter From/To, and since 0.7.165 every other field that
  takes a typed date (in Review entries the year is the entry's own).
  Text that is not a date is left as typed. In the Category field, when exactly one category name fits
  the path level being typed, the rest of it is filled in and
  selected (0.7.51): "Car:B" shows "Car:BlueWagon" when Car has one
  child starting with B. Typing goes on over it, `:` keeps it and
  starts the next level, Backspace or Delete removes it. Top level
  too; accounts and split are not filled in. Register lines, split
  lines, and the schedule form alike. Tab follows PAY-020's rule: after
  Backspace or Delete, text that is no category highlights the create
  row, so Tab asks to create it (0.7.236, #178). Leaving the field takes a row of
  the list only when something was typed or a row was moved to; an
  emptied field stays empty (0.7.199). With nothing typed the list
  shows every category and account (0.7.199).
  - *Not saved yet* (0.7.199). What was typed in the entry row, or
    changed in a row being edited, is kept in memory while another
    account, view, or filter is shown, and is there on coming back.
    Opening another row for editing asks before changes to the first
    are dropped; Esc and Cancel drop them. Exit, and New, Open,
    Rename Book and closing the window, first name what is not saved
    and ask. The schedule and investment dialogs ask on Esc or × when
    something was changed. Once a transaction is stored its form is
    let go of, so a list that then fails to load is only a message
    and a second Enter cannot store it again.
  - *What the row does not show stays* (0.7.199): editing keeps a
    transaction's further tags and the memo and tags of its one line.
- **REG-035** [1.0][S] **Amount sums** (0.7.50). The Payment and
  Deposit fields and split line amounts take a sum: numbers joined by
  `+`, `-`, `*`, `/` ("2.99+3.39"). `*` and `/` go before `+` and
  `-`, each left to right; no parentheses. Numbers may have commas, a
  `$`, and any number of decimals; the exact result is rounded to
  cents half-even once, at the end. `=` works the sum out at once;
  leaving the field, or Enter, does too. Rust does the arithmetic. A
  negative result in Payment or Deposit is an error; in a split line
  it is the line going the other way (TXN-020). Divide by zero or a
  malformed sum is an error, and the field keeps what was typed.
  Every character typed or pasted stays in the field; text that is not
  an amount ("2x3", "12..5", "(10+5)/4") is refused on leaving it or
  saving, never reduced to its digits (0.7.199).
- **REG-036** [1.0][S] **Foreign amounts** (0.7.113). The same fields
  take an amount or sum then a three-letter currency code, in any case
  ("85 eur", "60+25 CHF"). `=`, leaving the field, or Enter fetches the
  rate for the transaction's date (the European Central Bank reference
  rate through Frankfurter; the last rate before a weekend or holiday;
  the latest for a date after today) and puts the dollars in the field.
  Rust does the arithmetic: the exact amount times the rate as written,
  rounded to cents half-even once, at the end. The memo (a split line's
  own) gains the original amount and rate, "EUR 85.00 @ 1.1193", after
  anything already there, with the rate's date in parentheses if it is
  not the transaction's. A memo a scheduled transaction filled in
  (PAY-020) and left unchanged is replaced instead (0.7.114). Changing the date afterwards
  changes nothing. USD needs no rate and adds no note. With "Allow currency rate lookup
  (internet)" off, no connection, or an unknown code, the field shows
  an error and keeps what was typed, and the transaction cannot be
  saved until the amount is dollars. The figure is an estimate: a
  card's real charge differs by the bank's rate and fee, and is typed
  over it from the statement.
- **REG-040** [1.0][S] Sort by any column; filter by date range,
  payee, category, tag, and cleared status. Text search is the
  navigation bar search (UI-070), which can be limited to the open
  account.
- **REG-050** [1.0][S] Split transactions show "--Split--" in the
  Category column with an expander to view/edit lines. Their Tag
  column shows only the transaction's own tag; each line's tag shows
  on its line (the Tag filter still finds a split by a line's tag). A
  Split button (two arrows forking up from one point) before Enter turns the
  entry into a split, the category chosen so far becoming its first
  line; it is off while the split lines are open. With "First split
  line category" set (Settings > Register; default none), a new
  split's line 1 has that category and the cursor goes to its amount,
  selected: --Split-- in Category leaves line 2 empty, and the Split
  button puts the category chosen so far on line 2 (0.7.131, #75). A
  hidden or deleted category is not used.
- **REG-060** [1.0][S] Footer shows current balance, cleared balance,
  and (for credit cards) available credit.
- **REG-070** [1.0][S] Future-dated transactions are visually
  distinguished and a line separates today from future entries. In
  every register (banking and investment) future rows are italic
  and their alternate rows use their own tint; their text is not
  dimmed. The today line has no label, so it covers no amount
  (0.7.129). Reconciled rows have gray text (a setting; default on).
- **REG-080** [1.0][S] Right-click/context menu: Edit, Split (opens
  the edit with its split lines, the category so far as line 1), Mark
  cleared or unmarked, Go to other side of transfer, Move… (REG-085),
  Schedule this… (REC-140), History… (AUD-020), Void, Delete.
- **REG-085** [1.0][S] Move… moves a transaction entered in the wrong
  account (#64). The Move transaction dialog has one Account list and
  OK and Cancel. The list holds the open checking, savings, cash, and
  credit card accounts other than this one; Move… is greyed out in
  every other register, and on a void or reconciled row. The line in
  this account becomes a line in the chosen one, unmarked; date, payee,
  check number, memo, split lines, tags, and the other side of a
  transfer stay. A reconciled transaction is refused (unreconcile it
  first), as is a move to the transfer's other side; another side
  reconciled asks first (TXN-050). One audited change; Edit > Undo
  puts it back (UI-060). The register stays on this account.
- **REG-100** **[Withdrawn]** (0.7.131) "Recall memorized payees" and
  "Automatically memorize new payees": QuickFill is gone (PAY-020).
- **REG-110** [1.0][S] "Capitalize payees and categories" (default off)
  upper-cases the first letter of each word of a payee or category name
  as it is saved; the rest of each word stays as typed. It applies
  wherever a name is typed: a register, a schedule, a loan's lender, a
  rule, and an entry approved in Review entries (0.7.209).
- **REG-120** [1.0][S] "Suggest payees used in last N months" (default
  0 = all): payee completion (PAY-020) offers only payees on a
  transaction dated on or after N months before today, added since
  then, or with a schedule. Nothing is removed (0.7.131; was removing
  memorized defaults).
- **REG-130** [1.0][S] Settings > Notifications: warn, with a choice to
  save anyway, when a transaction is dated more than 30 days before
  or after today (default on; 0.7.113, was 7 days before; 0.7.47, was
  any past date or more than a year ahead). A scheduled item entered
  from its occurrence is not warned about.
- **REG-140** [1.0][S] Warn, with a choice to save anyway, when a check
  number is already on another live transaction in the same account
  (default on). `ATM` and `DEP`, in any case, repeat by design and are
  not check numbers (0.7.113).
- **REG-145** [1.0][S] In a checking account's register, `n` or `N`
  alone in Num becomes the next check number as soon as it is typed
  (looked up again on save, if that failed) (#111): the highest all-digit check number
  on any transaction in the account (void ones count, deleted ones do
  not), plus one, keeping its leading zeros. `ATM`, `DEP`, `EFT` and
  other words are not numbers. With no number yet, Num is emptied and
  a note asks for the first one. So a Num of a lone `n`, or a word
  starting with `n`, cannot be typed in a checking account. Not in
  other account types.
- **REG-150** [1.0][S] Ask "Save the changes to this transaction?"
  before saving a changed transaction (default off). Setting: "Ask
  before saving changes to an existing transaction".
- **REG-160** [1.0][S] Warn, with a choice to save anyway, when a line
  of the transaction, split lines included, is in the top-level
  Uncategorized category (default on). A line with no category at all
  is still refused.
- **REG-170** [1.0][S] **Find/Replace** (0.7.60). Edit >
  Find/Replace… (0.7.62; was File) finds register rows and changes one
  field on the rows the user checks.
  - **Find:** a row of field, comparison, and value, then Find and Add
    Row. Fields: Amount, Category, Check #, Cleared status, Date,
    Memo, Payee, Tag. Comparisons: Contains, Exactly, Starts with,
    Ends with, Greater, Greater or equal, Less, Less or equal; all
    apply to every field. Add row adds a row below, with a remove (×)
    button; after the second row one Or/And choice joins all rows. A
    blank value leaves its row out. Payee and Category offer the names
    that match as text is typed (0.7.189, #132), hidden ones and
    accounts as `[Account]` too; the text is never filled in or
    changed unless a name is chosen, so part of a name still works. Only
    with Exactly does Tab fill in the one name left, Tag too (PAY-020's
    rule; 0.7.236, #178). Text ignores case; Greater and
    Less on text are alphabetical. Amount is signed (a payment is
    negative) and Date is a date for Exactly, Greater, and Less; for
    Contains, Starts with, and Ends with both are the text the
    register shows. A date typed there with separators (`/`, `-`, `.`)
    compares number by number in the user's date format, so leading
    zeros do not matter: 2/1/2021 finds 02/01/2021 and not 12/01/2021,
    and 2/1 finds February 1 of any year. A whole date's two-digit year
    is 20yy (0.7.236, #179). A check number compares as a number when both
    sides are whole numbers. Cleared status compares its name
    (Unmarked, Cleared, Reconciled). Tag matches when any one of a
    row's tags does; a row with none is blank.
  - **Found:** one row per transaction per account register (a
    transfer shows in both), newest first, any column sorts. Columns:
    Select, Date, Account, Num, Payee, Category, Tag, Memo, Clr,
    Amount. Every row starts checked; Select all, Clear all. "Show
    matches within splits" (default on) adds each line of a split as
    a row of its own, matched on its category, memo, amount, and
    tags. "Found in N transactions". Voided transactions and any
    transaction touching an investment account are never found.
  - **Replace:** field (the same eight), With, Replace all. Find row
    1 and Replace both start as Payee; changing a Find row's field
    sets Replace to the same field, With emptied (Cleared for Cleared
    status); changing Replace changes no Find row (0.7.133, #81).
    Tag adds the tag; the row's other tags stay. A new tag, payee, or category
    name is created (a new category is income when the line brings
    money in, else expense). Category changes a split line row's
    line, or every category line of a split; a transfer line is never
    changed. Amount changes only a transaction with one category
    line; splits and transfers are skipped. Cleared status sets
    Unmarked or Cleared, never Reconciled. Memo on a split line row
    is the line's memo. A blank With clears Memo, Check #, or Payee.
    With completes a payee or category as the register does (0.7.189,
    #132); Tab fills in the only name left, a tag too (PAY-020's rule;
    0.7.236, #178); a new name can still be typed.
  - Replace all asks once for the batch when the date changes or any
    checked transaction is reconciled (TXN-050). It takes a bulk
    backup first (BAK-020), saves every change in one write, one
    audit entry per changed transaction, and says how many changed,
    already had the value, or were skipped (split, transfer, closed
    account, voided). One Undo puts every changed transaction back
    (UI-060) and deletes the tags, payees, and categories the replace
    created (0.7.61).

### 8. Scheduled and Recurring Transactions (REC) and Calendar (CAL)

Stan uses this heavily in Quicken; it must be robust and cover all
common patterns.

#### 8.1 Schedule definition

- **REC-010** [1.0][S] Each scheduled transaction has: payee, account,
  amount, category (or split), tag, memo, transaction type (payment
  or deposit; a transfer is a line to another account), next due
  date, frequency, end condition, and reminder lead time (days before
  due to notify). A split line may go the other way from the
  transaction type (a paycheck deduction), typed with a leading `-`
  (0.5.1). The transaction type is stored, so a 0.00 schedule (a bill
  whose amount is known when it comes in) keeps it; a non-zero amount,
  one-time amount, or amount typed on entry must go its way (0.7.3).
- **REC-020** [1.0][S] Supported frequencies:
  - Only once
  - Daily [R]
  - Weekly; every N weeks (covers bi-weekly)
  - Twice a month on two specified days (e.g., 1st and 15th)
  - Monthly on a specific day; every N months
  - Monthly on the last day of the month [R]
  - Monthly on the Nth weekday (e.g., second Tuesday) [R]
  - Quarterly
  - Twice a year
  - Yearly; every N years
- **REC-030** [1.0][S] End conditions: never, on a specific end date,
  or after N occurrences ("# left," e.g., for loans). The remaining
  count decrements as occurrences are entered or skipped.
- **REC-040** [1.0][S] Day-of-month overflow handling: if a scheduled
  day does not exist in a month (e.g., the 31st), use the last day of
  that month.
- **REC-050** [1.0][S] Weekend/holiday adjustment option per schedule:
  none, move to previous business day, or move to next business
  day. 1.0 uses weekends only; a US bank holiday calendar is [Later].
  The schedule dialog no longer offers the choice (0.7.45): a new
  schedule has none, and one already set is kept on save.
- **REC-060** [1.0][S] Amount type: fixed, or estimated (the user
  confirms the actual amount when entering). The schedule dialog's
  Amount choice is Fixed or Average of past payments (REC-065), an
  average being stored as estimated; a typed estimate is no longer
  offered (0.7.44). An estimated split or auto-entry schedule from
  before keeps "Estimate (confirm each time)" in the choice, and
  loses it once changed to another.
- **REC-065** [1.0][S] An estimated amount may be the average of the
  schedule's last N payments (N 1 to 99, default 3; 0.7.43). The
  schedule dialog's Amount choice "Average of past payments … of the
  last N payments" (0.7.44; "payments" is the transaction type's
  name for the account, as in REG-010: charges, deposits,
  increases, amounts spent; 0.7.68) is for a one-line, Remind schedule (Split
  and automatic entry are then unavailable); its amount field shows
  the average and is not typed. Only payments this schedule entered
  count (REC-160), latest by occurrence first, in the schedule's
  account; void ones are left out. With fewer than N it averages
  those there are; with none the amount is 0.00 until the first. The
  average is rounded half to even and kept as the schedule's amount,
  so the calendar, Upcoming, the projected balance, and spending
  cards use it. It is worked out again when the schedule is saved,
  when an occurrence is entered, and when one of its payments is
  edited, voided, deleted, or undone. An average going the other way
  from the transaction type (refunds outweighing payments) is 0.00. A
  one-time amount (REC-110) is not changed. Splits and auto-entry
  cannot average.
- **REC-070** [1.0][S] Entry mode per schedule: **Remind** (user must
  confirm entry) or **Auto-enter** (entered automatically on the due
  date, flagged for review). Default: Remind.

#### 8.2 Schedule operations

- **REC-100** [1.0][S] Create, view, edit, and delete schedules from a
  dedicated Scheduled Transactions list and from the calendar.
- **REC-110** [1.0][S] For a single upcoming occurrence: **Enter**
  (with optional edits to amount/date), **Skip**, or **Edit this
  occurrence only** without changing the series. Enter, in the
  Calendar's day dialog (CAL-030) and the Due and overdue dialog,
  records the occurrence as scheduled at once and stays there
  (0.7.113); a cash in or out of an investment account (REC-115) does
  too, without asking. An estimated amount (REC-065) instead opens the
  account's register with the entry prefilled, focused on the amount;
  saving it enters the occurrence and leaves it selected there. An
  estimated cash in or out asks, is entered as scheduled, and opens
  the investment register with it selected, to change it there.
- **REC-115** [1.0][S] A schedule may be on an investment account, or
  transfer into one (a quarterly dividend moved to Savings, a monthly
  IRA contribution): one line, no split, and the investment account's
  cash its own (with linked cash, schedule on the linked account).
  Entering an occurrence records a cash in or cash out there, in the
  amount and on the date scheduled, with no register to edit it in
  first; it is changed afterwards in the investment register. Its
  payee name goes in the memo. An investment account's balance is not
  projected on the calendar. (0.6.13)
- **REC-120** [1.0][S] Editing a schedule offers "this occurrence
  only" vs. "this and all future occurrences."
- **REC-130** [1.0][S] On app startup, show a "Due and Overdue" list
  of occurrences within their reminder windows, including any missed
  while the app was closed. Nothing is ever silently entered for past
  dates without appearing in this list.
- **REC-140** [1.0][S] Create a schedule from an existing transaction
  ("Schedule this").
- **REC-150** [1.0][S] Scheduled transfers and scheduled splits are
  supported.
- **REC-160** [1.0][S] Each entered transaction records the schedule
  and occurrence it came from. Deleting such a transaction gives the
  occurrence back: the schedule's latest one (remind mode, schedule not
  deleted) returns to Due, pending with its one-time edits, and "# left"
  counts it again; an ended schedule comes back. Otherwise it becomes
  skipped: an earlier one (occurrences are handled in order), one a
  series edit left out of the series (0.4.3), an auto-entry one (it
  would only be entered again), or one of a deleted schedule.
- **REC-200** [1.0][S] Loan schedules that split each payment into
  principal and interest (was [Later]; 0.7.93): see §5.4, LOAN-030
  and LOAN-060.

#### 8.3 Scheduled transaction list

- **REC-300** [1.0][S] List columns: Date Due, Payee, Amount, Account,
  Method, Frequency ("How often"), Remind Days, # Left, End Date,
  Mode. Method is the transaction type, Payment or Deposit, transfers
  included (0.7.3); named for the schedule's account as in the
  schedule dialog (0.7.67, REG-010; 0.7.70): Charge or Payment for a
  credit card, Spend or Receive for cash, Increase or Decrease for a
  loan or other liability, Decrease or Increase for an other asset,
  Cash out or Cash in for an investment account.

#### 8.4 Calendar

- **CAL-010** [1.0][S] Month calendar view showing upcoming scheduled
  occurrences on their due dates. It keeps the month it last showed
  until the book closes; Today goes back to this month (0.7.113). An
  overdue item reads OVERDUE before its payee, in white on a solid
  dark red band (0.7.129): a band, not a text color, so red-green
  colorblind eyes see it too; 4.5:1 or better in every theme.
- **CAL-020** [1.0][S] Toggle to also show completed (entered)
  transactions: entered and skipped occurrences, and every register
  transaction on its date, scheduled or not (investment accounts and
  voids left out). A transfer between two cash accounts shows once per
  account, as each register does. The day dialog (CAL-030) always
  lists them.
- **CAL-030** [1.0][S] Click a day to see its items; enter, skip, or
  edit occurrences directly from the calendar; create a new schedule
  on a chosen date. Clicking a transaction, or clicking a day's blank
  space (or Enter on the day), opens a dialog listing that day's
  transactions:
  scheduled ones, open and done (entered or skipped), and register
  transactions (CAL-020), with Enter, Edit, Skip, and Close, and New
  Schedule set apart. Enter records the occurrence (REC-110). Edit
  opens an entered or register transaction in its register, the next
  occurrence there prefilled to change it before saving, and otherwise
  its schedule (0.7.113; a series is changed from Scheduled
  Transactions or the Loan screen). A double click is Edit, so it
  records nothing. Entering or skipping the day's last pending
  occurrence closes the dialog; one that can't be entered from here
  yet still counts (0.7.131, 0.7.132, #73). The month fills the window's
  width and height; there is no day panel beside it (0.6.2).
- **CAL-040** [1.0][S] Filter the calendar by account(s). The Account
  list offers All accounts and the open spending accounts: Checking,
  Savings, Cash, and Credit Card (0.7.55); scheduled items of other
  accounts show under All accounts. The bar has the account list (no
  label word) and Projected balance (CAL-050) on the left, the month
  with its arrows (and Today) centered, and Show entered transactions
  on the right; a side too wide for its half moves the month off
  center rather than wrapping.
- **CAL-050** [1.0][S] Optional projected daily balance for a selected
  account, based on current balance plus scheduled items.
- **CAL-060** **[Withdrawn]** (0.7.121) Week and agenda (list)
  views. The month view (CAL-010), the day dialog (CAL-030), the Due
  and overdue dialog (REC-110), and Scheduled Transactions cover
  them.

### 9. Reconciliation (RCN)

- **RCN-010** [1.0][S] Reconcile any banking, credit card, or
  cash-bearing investment account against a statement.
- **RCN-020** [1.0][S] Reconcile workflow:
  1. Enter statement ending date, ending balance, and (optionally)
     interest earned and service charges, which are created as
     transactions.
  2. Display uncleared and cleared transactions up to the statement
     date, split into payments and deposits, named as in Quicken
     (0.7.70): Payments and checks, Deposits; on a credit card,
     Charges and cash advances, Payments and credits, and its
     interest is Finance charges, entered with the memo Finance
     charge (0.7.71); on a cash account, Amounts spent and Amounts
     received; on an investment account, Cash out and Cash in.
  3. User checks off items; the app shows the running cleared balance
     and the difference from the statement.
  4. **Finish** is enabled only when the difference is zero; on
     finish, all checked items become Reconciled (R).

  The actions read, left to right, Abandon, Balance Adjustment…, New,
  Finish (0.7.131, #72). A date typed in the start form or the session
  completes as the register's do (1/31 → 01/31 of this year) when the
  field is left (#71).
- **RCN-030** [1.0][S] The opening balance shown at reconciliation
  start must equal the prior statement's ending balance. If it doesn't
  (because a reconciled transaction was changed), the app shows which
  reconciled transactions changed since the last reconciliation.
- **RCN-040** [1.0][S] If the user cannot resolve a difference, the
  app may create an explicit, clearly labeled **Balance Adjustment**
  transaction only after confirmation. It is never created
  automatically.
- **RCN-050** [1.0][S] Save and resume an in-progress reconciliation.
- **RCN-060** [1.0][S] Keep a reconciliation history per account
  (date, statement balance, items reconciled) viewable later.
- **RCN-070** **[Withdrawn]** (0.7.121) Share/position reconciliation
  against brokerage statements. The Investments screen's shares as of
  a date (POS-040) is checked against the statement by eye, and lot
  true-up (MIG-115) sets a holding's lots to the broker's list.
- **RCN-080** [1.0][S] Add and fix from Reconcile (#69, 0.7.127).
  **New** in the actions opens the account's register with the entry
  row ready, Date empty for the statement's date; the entry saves
  cleared, so it comes back checked. A double click on a row in
  either list, or Enter on its checkbox, opens the register on that
  transaction, selected and in its edit; a single click still checks
  or unchecks, Space still checks, and a double click leaves the
  check as it was. A click shows its check at once and saves it a
  moment later, once no second click came; checks save in the order
  made, a failed one shows the saved state again. A check reads no
  balances again (it moves none); an open register of the account
  reads its marks when next shown (0.7.129). While the
  account has a reconciliation in progress its register shows **Back
  to Reconcile**; it and Back (UI-025) resume the session, its lists
  read again, so the cleared balance and difference count what was
  added or changed.
- **RCN-090** [1.0][S] The download beside the register (0.7.195).
  When rows downloaded for the account (MIG-207) bear on the
  statement, one table takes the place of the two lists: the bank's
  date, name, and amount, then the register's transaction, its
  checkbox, and how the two compare. The rows are those the bank
  dated after the last finished statement through the statement date,
  and any whose transaction is listed.
  - *In both.* Same amount: starting the session checks it, and
    **Check all in both** checks those unchecked since. Amounts that
    differ, or a row the bank posted after the statement date, are
    flagged and not checked.
  - *Register only.* "Not in download" when dated within the
    downloaded rows' dates, or before the first by no more than the
    match window (MIG-207); otherwise "outside the download's dates".
    Not checked by this; a mark it already has stays.
  - *Download only.* Flagged with why: in Review entries, rejected,
    its transaction deleted, void, dated after the statement, or moved
    to another account. It has no checkbox.
  - *Dates.* A warning when the first downloaded row leaves days after
    the last statement, or the last is before the statement date. A
    file's own period is not stored, so quiet days count too.
  - Nothing here changes a figure: the statement date and ending
    balance are typed, and Finish needs a zero difference (RCN-020).
    RCN-080 applies to its rows.

### 10. Investments

#### 10.1 Security master (SEC)

- **SEC-010** [1.0][S] Maintain a list of securities with: name, ticker
  symbol, security type (stock, ETF, mutual fund, bond, money market
  fund, CD, other; a donor advised fund is an account type, ACCT-020),
  asset class, and notes. Asset classes (0.7.122), named short so a
  graph's bars can carry them: US equity, US small/mid, Intl equity,
  Emerging mkts, Short-term bonds, Intermed bonds, Long-term bonds, Intl
  bonds, TIPS, Muni bonds, Cash, Real estate, Commodities, Other. A new
  CD starts as Short-term bonds, a new bond as Intermed bonds, a money
  market fund as Cash, the rest as US equity. Migration 0024 made every
  Bonds security Intermed bonds.
- **SEC-020** [1.0][S] Optional CUSIP field (helps match brokerage
  cost-basis reports).
- **SEC-030** [1.0][S] Per-security default cost-basis method (see
  LOT-100).
- **SEC-040** [1.0][S] Securities can be hidden but not deleted while
  referenced by any transaction.
- **SEC-050** [1.0][S] Multiple asset-class allocations per security
  (e.g., a balanced fund that is 60% equity/40% bond), built 0.7.122
  (#54). One current mix, not dated: Split across classes in the
  security editor replaces Asset class with a list of classes and
  percents. Two or more distinct classes, each above 0% with at most two
  decimals, totalling exactly 100% (checked in Rust; stored ×10^6 in
  `security_class_mix`, migration 0025). The security's asset class
  becomes the class of its largest share. The securities list shows the
  mix ("US equity 60%, Intermed bonds 40%"). Clearing the box removes
  the mix.
- **SEC-060** [1.0][S] **Security details**: clicking a security on the
  Investments screen opens a window with a dropdown of every security,
  set to the one clicked, and three cards: the security's name, ticker,
  and type, with Edit; a graph of Market value (shares held in every
  account × the price on each price date) or Price history over Week,
  Month, Three Months, Year to Date, Year, 2 Years, 5 Years, or Custom
  (two dates); and its transactions in every account. The graph's
  "Fit graph to data" box (on to start) sizes the money axis to the
  data's own range, in steps down to a cent, so a price that moves a few
  cents shows the movement; off, the axis reaches zero.

#### 10.2 Prices (PRC)

- **PRC-010** [1.0][S] Store historical prices per security (date,
  closing price) separately from the security master.
- **PRC-020** [1.0][S] Manual price entry and editing.
- **PRC-030** [1.0][S] Import a price list, started by hand (File >
  Import > Prices…, or Import prices… in Securities): one price per line,
  ticker, price, and optionally a date as `MM/DD/YYYY`, separated by a
  comma or by spaces and tabs. The dialog has a date picker (default
  today); a line without a date takes that date. The file is chosen
  with a file picker or dropped on the dialog. A preview lists every
  line; tickers not in the book are skipped; nothing is stored unless
  every other line is good; a price already stored for that date is
  replaced. Quicken's QIF price history is read only by the Quicken
  import (MIG-140).
- **PRC-040** [1.0][S] Download a price for every security that is
  not hidden and has a ticker (Download prices, beside Customize on the
  Investments screen), for the screen's As of date: the latest price
  when that date is today, else the close of the last trading day on
  or before it (0.5.2). Each price is dated the market day it belongs
  to and rounded half-even to 4 decimals (0.5.2; closes carry float
  noise, 312.4700012207031). Off until turned on in Settings
  (SECU-070). The provider sits behind an interface, since free quote
  sources change or disappear: Yahoo Finance's chart service now (no
  key; stocks, ETFs, mutual funds), a keyed provider later (D-40). The
  status bar reports the prices stored and names the tickers that got
  none. A money market security the provider answers it has no price
  for is not named: it is worth $1.00 without one (PRC-050), and no
  price is made up for it (0.7.197, #137); any other failure still
  names it. A quote in a currency other than US dollars (a `.TO` or `.L`
  listing; London quotes in pence) is not stored: its ticker is named
  with "the price is in GBp, not US dollars; check the ticker"
  (0.7.104). A reply without a currency is taken as dollars. The
  prices are stored only in the book the download was started from: if
  another one was opened meanwhile, nothing is stored (0.7.207). The
  provider divides its past closes by every split since; a close from
  before a split entered in the book is multiplied back to what the
  shares traded at that day (0.7.205). Manual
  entry and PRC-030 remain the fallback.
- **PRC-050** [1.0][S] Market value uses the most recent price on or
  before the valuation date; reports show the price date used and flag
  stale prices (older than the stale-price setting, SET-040, unless the
  security sets its own): Holdings marks them ⚠ and says so under the
  report; the Investments screen and the Needs attention card warn
  too. A price is per share as shares were on its date: one from before
  a stock split is divided by the split's ratio, rounded half-even to
  six places, when it values a day on or after the split (LOT-120). A
  price dated the day of the split is a new one. The splits are those
  entered in any account; the same ratio in another account within 10
  days is the same split (0.7.205).
- **PRC-060** **[Withdrawn]** (0.7.121) **Price pruning:** reduce a
  security's stored prices to one per week, the close of the week's last
  trading day (normally Friday), to cut the data kept, shown, and
  searched. Also kept: the last trading day of each month and of each
  year. Every other price in a week is deleted, whatever its source
  (downloaded, imported, or entered by hand); a kept price keeps its own
  date. Prices within a recent window (a setting, e.g. the last 90 days)
  stay daily. Pruning runs by hand (Tools) or automatically (a setting,
  e.g. after each download); which, or both, is decided when built. A
  backup is made first. Market value (PRC-050) then uses the most recent
  kept price on or before the valuation date. Withdrawn: a price takes
  about 31 bytes and is read by security and date, so pruning saves
  little, and daily prices serve the price history graph (SEC-060) and
  performance (POS-030).
- **PRC-070** [1.0][S] **Prices from trades** (0.7.226): a buy, sell, or
  reinvestment of a security with no ticker (a 529 or donor advised fund
  portfolio), whose price can't be downloaded, adds its price per share
  to the price history, dated the trade date, entered or imported. A
  price already on that date stays. Changing the trade's price changes
  the price it added; a changed date adds one there and leaves the old
  one; deleting or undoing the trade leaves the price. It is stored as
  a manual price. Not for a security with a ticker, whose close can be
  downloaded, nor for Shares added, a trade without a price, or trades
  already in the book.

#### 10.3 Investment transactions (INV)

- **INV-010** [1.0][S] Supported investment transaction types:
  
  | Type                                          | Effect on shares             | Effect on cash                          | Effect on basis/income                                    |
  | --------------------------------------------- | ---------------------------- | --------------------------------------- | --------------------------------------------------------- |
  | Buy                                           | + (new lot)                  | −                                       | Lot basis = cost + fees                                   |
  | Sell                                          | − (from lots)                | +                                       | Realized gain/loss                                        |
  | Dividend                                      | none                         | +                                       | Dividend income                                           |
  | Interest                                      | none                         | +                                       | Interest income                                           |
  | Reinvest dividend                             | + (new lot)                  | none                                    | Dividend income + new lot                                 |
  | Reinvest capital gain (ST/LT)                 | + (new lot)                  | none                                    | CG distribution income + new lot                          |
  | Capital gain distribution (cash, ST/LT) [R]   | none                         | +                                       | CG distribution income                                    |
  | Return of capital                             | none                         | +                                       | Reduces lot basis                                         |
  | Stock split / reverse split                   | ± quantity                   | none                                    | Per-share basis adjusted; total basis and dates unchanged |
  | Transfer shares in/out                        | ±                            | none                                    | Lots transferred with original dates and basis            |
  | Shares added / removed (opening position) [R] | ±                            | none                                    | Creates a lot with user-supplied date and basis           |
  | Transfer cash in/out                          | none                         | ±                                       | none                                                      |
  | Fee                                           | none                         | −                                       | Investment expense                                        |
  | Tax withholding (federal/foreign)             | none                         | −                                       | Recorded for tax reporting                                |
  | Miscellaneous income/expense [R]              | none                         | ±                                       | Categorized                                               |
  | Roth conversion (INV-070)                     | − here, + Roth IRA (in kind) | − tax withheld (and the value, in cash) | New Roth lot at value; 1099-R distribution                |
  | QCD (INV-075)                                 | none                         | −                                       | Charity category; 1099-R Qualified charitable distrib.    |
  
  A dividend names the security that paid it, or none when the
  account's cash paid it (a settlement fund, 0.7.8), as interest may.
  A reinvested dividend with no security is reinvested in the cash:
  no shares or lot, cash in and Dividends out, as a cash dividend
  (0.7.10). Only where the account holds money market funds as cash
  (INV-050): one holding them as securities names the fund, and a new
  or changed reinvested dividend with no security is refused there;
  one already entered so may still be edited (#112, 0.7.158).
  Reinvested capital gains still name the fund.

- **INV-020** [1.0][S] Each investment transaction records trade date
  and, optionally, settlement date.

- **INV-030** [1.0][S] Entry forms are type-specific (e.g., Sell
  prompts for lot selection); the register shows Date, Action,
  Security, Quantity, Price, Commission, Amount, Cash Balance. A
  reinvestment's Amount is the amount reinvested, though no cash
  moves (0.7.10). A date typed without its year ("9/28") is written
  out in full, with today's year, when the field is left. The entry
  form saves only by its buttons: Enter/Next (save, then a new one
  with the same action and date), Enter/Done (save, close); Cancel;
  Reset (the stored values when editing, else the defaults). After a
  new transaction the register shows its bottom (0.7.10). Buy and
  Sell keep Amount = Shares × Price ± Commission (0.7.143): of Price
  and Amount, the one typed last stays and the other is worked out
  again when Shares, Commission, or it changes; until either is
  typed (a new form, an edit, Reset), Price stays. A filled Amount
  changes; an empty one stays empty and shows the figure. The field
  worked out is shown in italics. The reinvestments keep their
  Amount (the dividend paid): when Shares or the Amount is changed
  and both are filled, Price is worked out again, and a price typed
  after that is kept (#66, 0.7.126). Price is Amount ÷ Shares (Buy:
  (Amount − Commission) ÷ Shares; Sell: (Amount + Commission) ÷
  Shares), to six decimals, half-even; Amount is Shares × Price ±
  Commission; both worked out in Rust. Lots and basis are saved as
  entered.

- **INV-040** [1.0][S] Every investment transaction that affects cash
  also produces the corresponding ledger postings, so investment
  income appears in income/expense reports.

- **INV-050** [1.0][S] Money market funds held as "cash" can be
  treated either as a security (with $1.00 price) or as the account's
  cash balance, configurable per account (D-50, decided).

- **INV-060** [1.0][S] **Gift of shares** (built, 0.7.1), such as a
  donor advised fund contribution: Shares removed with a price per
  share and a recipient (a category such as Charity:Noncash, or a
  non-investment account). The chosen lots leave at basis with no
  gain (disposal kind `removed`); the recipient gets shares × price;
  the difference goes to Opening Balance. A recipient needs the price.
  A gift saved with an empty memo gets the memo "Gift / noncash
  donation" (0.7.2); the action stays Shares removed.

- **INV-070** [1.0][S] **Roth conversion** (built, 0.7.6): entered in a
  traditional IRA or 401(k), into a Roth IRA. In cash (an amount) or
  in kind (security, shares, and a price per share or the value; one
  security per entry). In kind, the chosen lots leave at basis with
  no gain (disposal kind `removed`) and the Roth IRA gets one new lot
  at the value converted, dated the conversion (as brokers record
  it); Opening Balance takes the difference. Optional federal and
  state tax withheld, paid from the converting account's cash on top
  of the value converted (many pay the tax from elsewhere and leave
  these empty), go to the built-in Tax Withheld category. Optional
  nontaxable part (basis: nondeductible IRA contributions or after-tax
  401(k) money, from Form 8606 or the plan's 1099-R); Kansha does not
  work out Form 8606 itself. The distribution is the value converted
  plus the tax withheld; its taxable part is that less the nontaxable
  part, which cannot be more. The Tax Schedule and Tax Summary list a
  conversion on 1099-R whatever the account's transfer tax lines:
  the taxable part on Total IRA taxable distrib. (from a 401(k), Total
  pension taxable distrib.), and the tax withheld on the matching
  federal and state withheld lines. The Tax Summary by Category lists
  the taxable part under INCOME, as Roth conversion [Roth IRA name]
  (0.7.28).
  The registers show Roth conversion in the IRA and Conversion in in
  the Roth IRA. Accounts that share one linked cash account can
  convert cash between them: it is posted out of that account and into
  it, and the integrity check allows the pair (0.7.203).

- **INV-075** [1.0][S] **Qualified charitable distribution** (built,
  0.7.140, #98, migration 0028): action QCD, entered only in a
  traditional IRA. Cash only: no security or shares, no tax withheld.
  The money goes from the IRA's cash (or its linked cash) straight to
  a category (Charity), never an account, so it cannot go to a donor
  advised fund. The charity is the transaction's payee (optional; a
  new name joins the payee list, and a known payee's default category
  fills an empty category). Of the other investment actions, only Cash
  in and Cash out with a bank account take a payee (INV-300).
  An edit changes the charity, or clears it when the entry becomes
  another action (0.7.203).
  The investment register shows it in the Security column. Reports: Charity spending, as any gift
  (Income/Expense, budgets); not Retirement Distributions income. Tax
  Schedule: on 1099-R Qualified charitable distrib. (new built-in
  line), never on Schedule A, whatever the category's tax line; the
  Tax Summary leaves it out of its sections. Performance counts it as
  money out. Not checked: the owner's age (70½), the yearly limit.

- **INV-076** [1.0][S] **Retirement to DAF** (built, 0.7.140, #99):
  money from a traditional IRA, Roth IRA, 401(k), or HSA (or a cash
  account linked only to one kind of them) to a donor advised fund (or
  a cash account linked only to DAFs) is a taxable distribution, not a
  QCD. Saving one asks first, in the register and in the investment
  form (warning `retirement_to_daf`; Cash out, Cash in, Shares removed
  to an account, Transfer shares); it is not refused. Reports count
  cash moved so as a distribution (CAT-065 rule 2); the Tax Schedule
  counts it by the source account's transfer tax line (CAT-050).
  Shares moved in kind are warned about but not counted.

- **INV-080** [1.0][S] **Investment transactions export** (built,
  0.7.126, #65): File > Export > Investment Transactions (CSV)…
  (0.7.188; was on the account's ☰ menu) writes an investment
  register's transactions in a date range to a CSV file, to check them
  against the broker's. The dialog asks for the account (investment
  accounts only, closed ones last; the register's at first, if it is
  one) and the date range, with the reports' choices
  (RPT-040), Year to date first. Every transaction from From through
  To, both included, in date order, whatever the register shows. The
  columns are the register's: Date, Action, Security, Ticker, Shares,
  Price, Comm., Amount, Cash, Clr, Memo. Shares and prices at the
  precision stored (87.251, 15.39643), not as displayed; shares
  leaving the account negative (0.7.192); amounts as plain decimals;
  dates ISO. Cash is the register's running balance,
  so the first row's includes everything before From; empty with
  linked cash (INV-300). The file goes to the Downloads folder, never
  over an existing file, with the quoting and formula guard of
  RPT-050, and the app says where it went. Every account together is
  RPT-055.
- **INV-085** [1.0][S] **Holdings file** (built, 0.7.160, #56) for a
  spreadsheet to link to, so its shares and prices follow the book:
  `kansha-holdings.csv`, a header line then one line per investment
  account (account list order) and security with open shares today
  (entries dated later left out; sold out and never held left out):
  Account, Account number, Ticker, Security, Asset class, Shares,
  Price, Price date. Price is the latest on or before today; a money
  market fund valued at $1.00 without a price shows 1, no date. The
  account's own cash (INV-300), when not zero, follows as a Cash row:
  the amount as Shares, Price 1. Shares and prices as stored, cash a
  plain decimal, dates ISO, the quoting and formula guard of
  RPT-050. File > Export > Holdings writes it now. With **Write the
  holdings file after each change** on (SET-040, default off), every
  saved change (entries, imports, rollback, undo, schedules, price
  downloads, settings) and opening the book wake a background
  writer; after a quiet moment it rewrites the file if its text
  changed (shares or a price), through a temporary file and a
  rename, so a spreadsheet never reads half a file. Saving never
  waits on it; a missing folder or a write that fails is shown on
  the status line, once until a write works again. The folder is a
  setting (default Downloads); a missing one is refused, not made.
  The file is not encrypted, which the setting says.

#### 10.4 Cash handling

- **INV-300** [1.0][S] Each investment account has a cash handling
  mode:
  - **Internal cash** — the account holds its own cash balance
    (default).
  - **Linked cash account** — cash effects post to a designated
    checking/money-market account ("show cash in checking account" in
    the original notes).

  Cash in and Cash out may name another open investment account that
  keeps internal cash: the cash moves between the two accounts, and
  the other account's register shows the move as the opposite action
  (a Cash out arrives as Cash in). It is changed or deleted only in
  the account it was entered in. Between two sheltered accounts it is
  not a distribution (BUD-030); from a traditional IRA or 401(k) into a
  Roth IRA it is refused (a Roth conversion, INV-070). An account with
  a linked cash account is reached through that account (#100).

  Cash in and Cash out with a checking or savings account may have a
  payee, which both registers show and Edit > Find finds. A new one
  offers the investment account's institution, whichever way the
  money goes; it can be changed or cleared, and a stored transaction's
  payee is never filled in or replaced by itself. With any other
  account, or a category, there is none. It stays a transfer: no
  report's figures change (0.7.225, #175).
- **INV-310** [1.0][S] Negative cash balances are allowed but flagged.

#### 10.5 Lots and cost basis (LOT)

- **LOT-010** [1.0][S] Every acquisition (buy, reinvest, shares added,
  transfer in) creates a lot with: security, account, acquisition
  date, quantity, and total cost basis.
- **LOT-020** [1.0][S] Sales reduce lots according to the
  lot-selection method; partial lot sales split the lot, allocating
  basis proportionally.
- **LOT-030** [1.0][S] Rounding: when basis is split, cents are
  allocated so the parts always sum exactly to the original basis (no
  penny drift).
- **LOT-040** [1.0][S] Each realized gain/loss record stores: sale
  date, acquisition date, quantity, proceeds, basis, gain/loss, and
  holding period (short-term if held one year or less, long-term
  otherwise).
- **LOT-100** [1.0][S] Lot selection methods: **FIFO** and **Specific
  Identification**. Default method configurable per account and per
  security; overridable on each sale. A specific pick names the lot, so
  an edit of the transaction that made the lot (a buy's cost, shares,
  or date; a reinvestment) keeps the lot's ID while it stays in the
  same holding, and the later sale keeps its pick with basis from the
  new cost; an edit leaving the lot fewer shares than a later pick is
  refused (0.7.110).
- **LOT-110** [1.0][S] **Average cost** method for mutual funds
  (D-60). Before a disposal, every open lot of the holding takes its
  share of the holding's total basis by shares (lot adjustments of
  kind `average`, migration 0004; they sum to zero), so each share
  carries the average; shares then leave oldest first, which sets the
  holding period.
- **LOT-115** [1.0][S] **HIFO** (highest cost first) and **minimum
  tax** lot selection. Minimum tax picks lots in this order, without
  needing tax rates: short-term losses, long-term losses, long-term
  gains (smallest first), short-term gains (smallest first). The
  engine resolves either method to specific lots at sale time and
  records them as ordinary disposals. HIFO ranks by basis per share,
  ties to the older lot. Minimum tax without a sale price (a share
  transfer, shares removed) takes the oldest lots first.
- **LOT-120** [1.0][S] Stock splits adjust quantity and per-share
  basis of every open lot while preserving acquisition dates and total
  basis.
- **LOT-130** [1.0][S] Return of capital reduces basis across open
  lots pro rata by quantity; if basis would go below zero, the excess
  is a capital gain.
- **LOT-140** [1.0][S] Share transfers between accounts carry lots
  intact.
- **LOT-150** [1.0][S] Lot view per account/security: open lots with
  acquisition date, quantity, basis, per-share basis, market value,
  unrealized gain/loss, holding period.
- **LOT-160** [1.0][S] Tax-deferred and tax-exempt accounts track lots
  the same way (for record-keeping), but gains from those accounts are
  excluded from taxable gain reports.
- **LOT-200** **[Withdrawn]** (0.7.121) Wash sale detection and basis
  adjustment. The broker reports wash sales on the 1099-B and adjusts
  basis; lot true-up (MIG-115) brings that basis into Kansha. A wash
  across accounts (a loss in one, a buy in another) is the owner's to
  catch.
- **LOT-210** **[Withdrawn]** (0.7.121) Inherited shares (stepped-up
  basis, automatic long-term holding). Enter them as Shares added with
  the date-of-death value as basis; if they are sold within a year,
  date the lot more than a year back so the sale counts as long-term,
  as the broker's 1099-B reports it.
- **LOT-220** **[Withdrawn]** (0.7.121) Spinoffs, mergers, and other
  corporate actions. After the event, lot true-up (MIG-115) sets the
  new holding's lots from the broker's cost-basis file, and Shares
  removed takes out the old holding.
- **LOT-230** **[Withdrawn]** (0.7.121) Roth contribution basis
  tracking. The register keeps each contribution (transfer in) and
  conversion (INV-070); tax software keeps Form 8606 basis.

#### 10.6 Positions and derived values (POS)

- **POS-010** [1.0][S] Derive per account and across accounts: shares
  held, cost basis, market value, unrealized gain/loss, realized
  gain/loss, income by security.
- **POS-020** [1.0][S] Asset allocation by asset class, across all or
  selected accounts. A security with a class mix (SEC-050) counts in
  each of its classes: its market value split by the percents to the
  cent, the cents left over to the largest remainders (§19), so the
  parts add up to its value (0.7.122).
- **POS-030** [1.0][S] Investment performance for a period, by account
  and security, in the Investment Performance report: starting and
  ending value, net money in, income, gain, annual internal rate of
  return (money-weighted, 365-day years), and the time-weighted return
  for the whole period. A security's money in and out is its trades'
  cash (reinvested income moves nothing); an account's is money crossing
  its edge (cash in and out and register transfers, or with linked cash
  every trade's cash); shares moved without cash count at market
  value. For the time-weighted return, a day that starts with nothing
  held starts from the money put in that day, so a commission and that
  day's price change count; and income paid after everything was sold
  counts on the day of the sale (0.7.202). Every other figure keeps the
  payment date. The rest of an account (its cash, or with linked cash its other
  income and fees) is its own row, so the rows add up to the account.
- **POS-040** [1.0][S] The Investments screen replaces per-account tabs.
  It lists the chosen investment accounts as collapsible rows; under
  each, its current equities, then its cash; under each equity, its open
  lots. Columns: Name (always), Ticker Symbol, Quote/Price, Shares, Cost
  Basis, Market Value, Gain/Loss, Gain/Loss % (0.7.54), Day Gain/Loss,
  Day Change (%) (0.7.105). Gain/Loss % is gain ÷ cost basis, two
  places, half-even; on an account row and Totals it counts only priced
  equities (cash and equities with no price are left out); on a sale
  it is realized gain ÷ basis; it is blank with no price or a basis of
  zero or less. An account row, collapsed or expanded, shows rolled-up
  Cost Basis, Market Value (cash included), Gain/Loss, Gain/Loss %, Day
  Gain/Loss, and Day % (0.7.13); a collapsed equity shows every column
  it has data for; an expanded equity shows its lots instead; Totals
  close the list. Day Gain/Loss is of the shares held on the date, since
  the price before it, adjusted for a split; shares acquired that day
  count from their cost, and shares sold that day do not count (0.7.205).
  An as-of date (default today) sets the valuation; a
  date with no price uses the latest earlier price, and the day columns
  are blank unless a price is dated exactly that day and an earlier one
  exists. Five named views (Default, Custom 2 to Custom 5, renamable)
  keep the columns and their order, the accounts and their order, the
  equities shown, and the sort; Reset view restores a view. A column
  heading sorts by that column, ascending, then descending on a second
  click (▲/▼; ⇅ on the others) (0.7.54): equities within each account,
  lots and sales within each equity; accounts keep the view's order.
  Name ascending is the default (equities by name, lots by acquisition
  date, sales by sale date); blanks go last either way and ties keep the
  default order; Ticker sorts lots and sales in the default order, and a
  sale sorts by proceeds under Market Value. A ☰ at the end of the
  screen's bar opens a menu: Customize (the view dialog; its tabs are
  Columns, Accounts, and Securities) and Show closed lots, which each
  view keeps for itself. With Show closed lots, each sale from a lot
  shows under its equity after the open lots, even when only part of the
  lot was sold (the rest stays an open lot): sale and acquisition dates,
  shares, cost basis, proceeds, and realized gain; equities sold out
  show with no shares. They change no total. An investment account opens
  as a register like a checking account's; typing in its empty line
  opens the entry dialog. Income, Performance, and realized gains move
  to the reports (Phase 7).
- **POS-050** [1.0][S] Share balance per security must equal the sum
  of open lot quantities at all times (integrity invariant; see
  INT-030).

### 11. Data Migration from Quicken (MIG)

Decided 2026-09-30 (`devdocs/phase-notes/import-proposal.md`, Part A);
built in Phase 9 (`devdocs/phase-notes/phase-9.md`) except where a
requirement says not built. P-02 is closed (0.7.29); P-04 is settled
(0.7.2).

#### 11.1 Known facts and decisions

- Stan has used Quicken for about 20 years with cutoffs: at each one
  the data file was saved and a new one started. The current file
  holds every transaction of the active banking and credit card
  accounts (some back to 2015), hidden accounts kept for net worth
  history, and the full investment history (a brokerage account back
  to 2000) [S].
- Quicken 2013 exports QIF and QXF. QXF is undocumented [S].
- A per-account QIF holds only that account's transactions
  (`!Type:Invst`, `!Type:CCard`, …), with no account name, categories,
  tags, securities, or prices. A whole-file QIF holds the account list,
  categories, tags, securities, prices, memorized transactions, and
  every account's transactions, so both sides of each transfer (P-05,
  P-01 settled) [S].
- The import source is **one whole-file QIF** of the current file, all
  of it: no start date, no stitching of older archive files (archive
  books maybe later, separately) [S].
- Hidden (dead) accounts are left out. QIF has no hidden flag, so
  Stan unticks them in the mapping step; transfers to them go to
  Opening Balance. Long-term net worth stays in Stan's spreadsheet [S].
- Investment history is imported in full and Kansha's lot engine
  rebuilds the lots. QIF carries no lot IDs, so rebuilt lots can differ
  from the broker's; at cutover they are compared with each broker's
  cost-basis CSV and trued up (MIG-115) [S].
- Each trial imports into a throwaway named book (UI-080); to rerun,
  delete the book. The live book gets the final import only [S].
- Scheduled transactions are re-entered by hand; they are not
  imported (P-04 settled 0.7.2) [S].

#### 11.2 Requirements

- **MIG-010** [1.0][S] Import income/expense history (banking, cash,
  credit card, other asset and liability accounts) from a Quicken
  whole-file QIF export (File > Import > QIF…). A per-account QIF also
  imports (its records go to an account named after the file), for
  trials.
- **MIG-020** [1.0][S] Import the category list, including hierarchy
  (`Parent:Child`) and the tax-related flag. A category missing from
  the list takes its kind from the file's `I`/`E` mark, else from the
  sign of its amounts. Lines with no category go to `Uncategorized`.
  A category the import creates gets the tax line of its Quicken tax
  code (CAT-050) and becomes tax-related; an existing one keeps its
  own (0.7.4).
- **MIG-030** [1.0][S] Import tags (QIF classes, `Category/Tag`;
  several separated by `:`). A simple transaction's tag goes on the
  transaction, a split line's on the line.
- **MIG-040** [1.0][S] All imports go through a **staging area**:
  parse → preview → map/resolve → commit. The file waits in memory;
  nothing touches the book until the user imports. A **test import**
  runs the whole import and rolls it back, to show the result.
  Import is offered only after a test import of the answers as they
  stand: the window opens with Test import, which becomes Import;
  any answer that changes the preview brings Test import back
  (0.7.144; QIF and Vanguard). A file over 256 MB is not read, nor a
  number no real file holds (0.7.208).
- **MIG-050** [1.0][S] Preview shows the date range and order, counts
  (transactions, transfers matched, new payees, prices, memorized
  skipped), per account its records, dates, and what it adds to the
  balance (cash for an investment account), plus notes (sections not
  imported, transfers to accounts left out, one-sided transfers,
  ambiguous dates, a credit limit that cannot be read, and the first
  20 such prices with a count of the rest, 0.7.208) and records that cannot be imported with their line
  numbers. Day/month order comes from the file's dates (a day over 12
  decides), or is chosen; when no date decides, month first is assumed
  and the preview says so.
- **MIG-060** [1.0][S] Mapping step: each QIF account is skipped,
  mapped to an existing account, or created with a chosen name and
  type (default: the book's account of that name, else the only one
  with the same letters and digits (a file name drops the spaces:
  `FidelityIRA123.QIF` is "Fidelity IRA 123"), else a new one of the
  QIF type if the file has transactions for it, else skipped). In a
  per-account export, the account the file names by its file name and
  transfers name as Quicken writes it is one account, with the name
  transfers use.
  Each category maps to an existing category (rename or merge on the
  way in) or a path to create. Each security maps to an existing one
  (default: by ticker, then name) or a new one with ticker and type.
  Only what imported transactions use is created; the preview lists
  the unused categories, tags, and securities unticked, to keep if
  wanted. Mapping problems (two QIF accounts onto one account, a
  banking account onto an investment one, a taken name or ticker, a
  category under one of the other kind) stop the import.
  Each QIF account mapped to an existing account is checked for
  overlap: the file's transactions in it (its own lines and transfers
  into it) whose date and amount match one already there, each
  existing posting counted once. The mapping row says "⚠ N of its
  transactions look like ones already in <account>", and Import asks
  once before going on. Nothing is skipped. A new account is not
  checked; neither are investment trades.
- **MIG-070** [1.0][S] Transfers exported from both sides are matched
  (same date, opposite amounts, each naming the other) and imported
  once. Rules in §18 (import rules).
- **MIG-080** [1.0][S] Each import commit is atomic and tagged with an
  import batch ID; a whole batch can be rolled back (File > Import > QIF… >
  All imports…, which lists QIF and Vanguard or Fidelity imports
  alike, the ten newest until Show all). An import can be rolled back
  unless a newer one still in place touches the same accounts: one it
  imported into, created, or changed an entry in (both sides of a
  transfer), or the same download account id (#114). A later import
  leaves out rows already in those accounts, so rolling back an
  earlier one under it would leave a hole; the list and the refusal
  name the newest such import ("Roll back <file> (<date>) first: it
  imported into <account> after this one."). A newer import that
  wrote nothing traceable (every row left out as already there) holds
  back every older one. Before asking, the rollback counts the batch's
  transactions changed by hand since (not by an import or a
  rollback; a cleared mark alone, or a change undone again, does not
  count), card download entries approved from it included; the
  question names the count and up to five (date, payee, account), and
  its button reads "Roll back and lose the changes" (#113). A record
  that cannot be imported stops the whole
  import unless the user chooses to leave such records out; they are
  then listed. Both an import and a rollback back up the book first.
- **MIG-090** [1.0][S] Imported cleared/reconciled status is
  preserved, on both sides of a transfer (`*`/`c` cleared, `X`/`R`
  reconciled).
- **MIG-100** [1.0][S] **Verification after import** (done,
  0.7.29): compare Kansha account balances as of the export date and
  category totals by year against Quicken reports. The import result
  lists each account's balance (cash for investment accounts) before
  and after, against what the file says it adds, marking any
  difference; the existing reports (Net Worth, Income/Expense by
  Category by year, Holdings) do the rest. No matching report layouts
  are needed: Stan verified his import this way (P-02 closed).
- **MIG-110** [1.0][S] Investment data: the full QIF investment
  history is imported and lots are rebuilt by the lot engine, with each
  account's lot method (P-03 settled: no seeding for Stan's accounts;
  MIG-120 stays for anyone who needs it).
- **MIG-115** [1.0][S] **Lot true-up** (built, 0.7): set one
  holding's open lots to the broker's cost-basis list as of a date
  (Tools > Securities > True up lots…). The CSV has acquired (or date), shares
  (or quantity), and basis (or total cost); lines of notes before the
  header are skipped and, with a symbol column, only the chosen
  security's rows are read, so a Vanguard cost basis download works as
  it is. A Kansha lot open at the end of the date with the same
  acquisition date, shares, and basis is kept; the rest are closed
  (disposal kind `true_up`, no gain) and the broker's unmatched lots
  opened. One audited transaction (action `true_up`, "Lot True-up")
  records it; the holding's basis changes by the difference, against
  Opening Balance. Tax-deferred and tax-exempt accounts compare shares
  only. The true-up may be dated before later sales: those are taken
  out and put back after it, each choosing its lots again by its own
  method, and can then be re-picked (Specific). It is refused when a
  later share transfer or true-up exists, or when a later sale's
  chosen lots were closed (nothing changes). Only its memo can be
  edited; deleting it puts later sales back the same way. A backup is
  made first. Migration 0008.
- **MIG-120** [1.0][S] Lot seeding via CSV template (account,
  security, acquisition date, quantity, cost basis), with preview and
  validation, creating "shares added" transactions dated at the
  seeding date with original acquisition dates preserved on the lots.
- **MIG-130** [1.0][S] Tax-deferred/exempt accounts may be seeded with
  position totals only (quantity and total basis per security) rather
  than lot detail.
- **MIG-140** [1.0][S] Import securities list and price history from
  QIF where available: prices only of the securities kept (an option),
  source `qif`, one per security and date. Thinning them by the PRC-060
  rule waits for PRC-060. A security the import creates that no account
  holds once the import is done (an old holding) is created hidden
  (SEC-040), so price download passes it over; the import result says
  how many. The mapping step can keep any such security shown. Records
  that say nothing to import, Quicken's empty opening `Cash` (no amount)
  and a `ShrsIn` with no shares, are warnings, not bad records.
- **MIG-150** ~~Scheduled transactions~~ Closed 0.7.2, not needed:
  Stan re-entered his schedules by hand; no import, no checklist.
- **MIG-160** [1.0][S] Known QIF pitfalls the parser must handle:
  two-digit-year and apostrophe date formats (`1/5'26` is 2026,
  `1/5/98` is 1998; padded `1/ 5'26`), locale-dependent date order,
  amounts with commas, split lines (`S`/`E`/`$`), bracketed transfer
  categories (`[Account Name]`), category/tag syntax (`Category/Tag`),
  and memorized-transaction sections that must not be imported as
  transactions. Also: Windows-1252 text, fractional prices
  (`12 1/2`), voids (`**VOID**` payee, zero amount: imported void),
  sections Kansha does not import (budgets and the like: skipped with
  a note).
- **MIG-170** [1.0][S] Keep original import files in a protected
  import archive alongside the database for audit purposes: each
  committed import's file, encrypted to the backup key like a backup,
  in `<book>-imports/` beside the book, named
  `<UTC stamp>-<file name>.age`; the batch records the name and the
  file's SHA-256. In a book without a passphrase (SECU-015) the file is
  kept as it is, named `<UTC stamp>-<file name>`. The preview warns when a file with that SHA-256 was
  imported before.
- **MIG-200** [Later][S] OFX/QFX/CSV import of new transactions from
  institutions, with duplicate detection and matching (shares the
  staging area of MIG-040). Matching also covers approved entries
  from the command line or a file (CLI-040), so a purchase entered
  on the road is not entered again from the statement. Payee
  renaming rules for downloads are in MIG-207 (formerly PAY-040,
  #110).
  Not in 1.0.0 (#57, closed), except Vanguard's transaction CSV
  (MIG-205), Fidelity's account history CSV (MIG-206), card, checking
  and savings OFX/QFX into the review list, matched first against
  entries typed by hand (MIG-207, #107, #131), and investment OFX/QFX
  (MIG-208, #109). Bank downloads in CSV come after 1.0.
- **MIG-205** [1.0][S] **Vanguard transaction download** (#97, a
  first piece of MIG-200): File > Import Vanguard… takes Vanguard's
  transaction CSV (`OfxDownload.csv`; CSV despite the name) and adds
  its transactions to investment registers, leaving out what is
  already there. One file may hold several accounts; several files
  may be chosen at once and are one import. Through the staging area
  (MIG-040): preview, test import, commit as one batch (MIG-080),
  archive (MIG-170).
  - *File.* Two parts separated by empty rows, each found by its
    header: holdings (`Account Number, Investment Name, Symbol,
    Shares, Share Price, Total Value`) and transactions (`Account
    Number, Trade Date, Settlement Date, Transaction Type,
    Transaction Description, Investment Name, Symbol, Shares, Share
    Price, Principal Amount, Commissions and Fees, Net Amount,
    Accrued Interest, Account Type`). Dates ISO; numbers read as
    decimal text, never floats. Rows need not be in date order. A
    file with other headers is refused.
  - *Accounts.* Any book: each Vanguard account number goes to the
    investment account whose account number (ACCT-100) has the same
    digits. One with no match is mapped to an investment account or
    skipped in the preview, and the account number is not changed.
  - *Securities.* By ticker; an unknown ticker is mapped to a
    security or created (ticker, name, type) in the preview.
  - *Money market.* In an account that holds money market funds as
    cash (INV-050), the settlement fund (`VMFXX`) is the account's
    cash: its dividends are Dividends to cash, its Reinvestment rows
    (no shares) and Sweep in / Sweep out rows are left out. In an
    account that holds them as a security, `VMFXX` is a fund like any
    other, and the holdings line `VANGUARD CASH DEPOSIT` (symbol
    `null`) is the cash.
  - *Amounts.* Shares and Net Amount are taken as given; Vanguard
    rounds price to 2 places and shares to 3, so shares × price is
    often a few cents off. Price is worked out from them (six places,
    half-even, as INV-030), with Commissions and Fees as the
    commission (Principal Amount is already net of it). A row is
    listed when the gap is more than the rounding of the shown shares
    and price explains.
  - *Mapping.*

    | Vanguard type | Kansha |
    |---|---|
    | Dividend + Reinvestment of the same fund and amount | Reinvest dividend on the Reinvestment's date |
    | Dividend alone | Dividend to cash |
    | Buy, Buy (exchange) | Buy |
    | Sell, Sell (exchange) | Sell, lots by the account's lot method |
    | Contribution, Funds Received | Transfer cash in from the money source |
    | Withdrawal | Transfer cash out to the money source |
    | Transfer (Outgoing) (cash: no fund, no shares) | Transfer cash out to the money source, like Withdrawal (0.7.147) |
    | Sweep in, Sweep out | Left out (money market held as cash) |
    | Transfer (Outgoing) (shares, no amount) | Gift of shares (INV-060), or chosen per row: Transfer shares out to an account in the book (LOT-140) |
    | Conversion (outgoing) (shares and value) | Roth conversion in kind (INV-070) into the conversion target |
    | Conversion (incoming) | The other side of a conversion: matched, not imported again |

    The Reinvestment of a pair may be dated after its Dividend (the
    Dividend's settlement date); the pair is the same fund and
    amount, the Reinvestment dated from the Dividend's trade date to
    its settlement date. An unpaired Reinvestment or any other type
    stops the preview, listed by line ("unknown type X"); nothing is
    guessed. A Conversion (incoming) whose outgoing side is in
    neither the book nor the import is left out with a warning
    (import the traditional IRA's file too). A conversion of a money
    market fund follows how each IRA holds it: in kind when both hold
    it as a security; else in cash, at the row's amount ($1.00 a share
    if it has none), with a Sell of the shares first where the
    traditional IRA holds them as a security, or a Buy after where the
    Roth does. One the register already has in kind stays in kind.
    Cash converted into an account counts in its cash-below-zero
    check. Capital gain distributions, IRA distributions, and tax
    withheld are added when a file shows Vanguard's names for them.
  - *Gift of shares.* A Transfer (Outgoing) with no match is a gift
    by default (Shares removed, INV-060), as the guide's "Give Shares
    to Charity": cash does not change; a DAF kept in the book is
    updated by hand, as before. The row has no value, so the preview
    asks for the price per share (fair market value on the receipt),
    filled from the price list for that day if it has one and marked
    to check; and for Given to, filled with a category named
    Charity:Noncash if the book has one. Without a price it cannot be
    imported.
  - *Reversed rows* (0.7.199). A row whose sign is the opposite of
    its type's (a Dividend below zero, a Buy that brings money in)
    takes back or corrects another. It is listed as an error with its
    amount, to leave out and enter by hand, and is never paired or
    entered as if it were the usual kind. Before the start date, or a
    settlement fund row left out anyway, it is just left out.
  - *Lots.* The file does not say which lots a Sell or a gift used.
    They are taken by the account's lot method; where that method is
    specific identification they are taken first in, first out, and
    the preview and the result list those Sells and gifts, to choose
    lots by editing each one (as for any investment transaction).
  - *Dates.* Vanguard's trade dates are kept. A Buy placed before
    the contribution that pays for it settles takes cash below zero
    for those days; it is allowed (INV-310), and the preview names
    the days ("cash below zero 2026-02-24 to 2026-02-25").
  - *Money source.* The file does not say where money came from or
    went (`CASH` is the settlement fund). Each investment account
    remembers a money source (a setting,
    `import.vanguard.source.<account id>`, saved with the import), asked
    the first time a file needs it:
    an account in the book (a transfer; checking, savings, cash, or
    money market) or a category (money from outside the book, e.g. a
    gift; the giver's book records its own side). It serves
    contributions, deposits, and withdrawals; money leaving a
    retirement account this way is a distribution (CAT-065). The
    preview shows it on each row and can change it for one row. A row
    not changed names the account's choice, "Savings (from section
    1)", and follows it (0.7.225, #172).
  - *Payee.* Cash moved to or from a checking or savings account gets
    the investment account's institution as its payee (INV-300); none
    when the account has no institution. An entry already in the
    register keeps the payee it has (0.7.225, #175).
  - *Conversion target.* The Roth IRA a traditional IRA converts
    into: the book's only Roth IRA, else chosen in the preview and
    remembered (setting `import.vanguard.roth.<account id>`). The value is Net Amount; no tax withheld unless the
    file shows it. When both sides are in the import, or one is
    already in the register, it is one conversion.
  - *Start date.* Each account has a start date in the preview:
    rows dated before it are left out and counted, so history entered
    in another shape (a Cash out on the dividend's date for the
    dividend's amount, where Vanguard's withdrawal follows days later
    with the interest in it) is not imported again. It defaults to
    5 days before the newest transaction already in the account, not
    counting any dated after today (0.7.174) (the duplicate window),
    so rows from those days are still checked against the register and
    a trade typed by hand just before it (a Sell without its fee)
    shows as a near match (0.7.142); or none for an account with no
    transactions. It can be changed or
    cleared. Rows before it are still compared with the register, by
    the duplicate rules below: those neither there, not even as a near
    match, nor imported before may have been posted late. They stay
    left out, but are counted, listed with the rows to import, and
    named in one note per account (0.7.174). A register entry that
    such a row stands for is taken by it, nearest date first, and not
    by a later row like it (0.7.199).
  - *Repeated files.* A row that repeats, field for field (all but
    the file and line), a row of another file chosen in the same
    import is entered once: each copy is kept as many times as the
    file with the most copies has it (two identical withdrawals in one
    file stay two), and the rest are left out, "also in" the other
    file (overlapping downloads; 0.7.149).
  - *Duplicates.* A row is already there when the register holds a
    transaction of the same account, kind, and security, matching
    as follows, from any origin: typed, QIF, command line, a
    transfer or conversion entered from the other side, an earlier
    import.
    1. *Date:* the same, or within 5 days (a dividend entered on
       the fund's month-end date, an exchange on its settlement
       date); a match by a different date says so in the preview.
    2. *Totals:* rows of the same account, kind, security, and date
       match one register entry equal to their total (a buy of
       174,000 entered once for two of 114,000 and 60,000).
    3. *Shares:* equal when they differ by less than one unit of the
       fewer decimal places of the two, each counted as at least two
       (91.19 against 91.195, 10 against 10.004; not 2 against 2.5).
    4. *Amount:* exact cents.
    5. *Kind,* matched loosely where Kansha has several ways to
       enter one thing: a Transfer (Outgoing) matches Shares
       removed or Transfer shares out; a Reinvest dividend matches a
       Dividend and a Buy of the same amount on the same day; a
       money market Dividend to cash matches a Reinvest dividend
       with no security.

    Counted: two such rows and one register entry add one. Those are
    left out and counted. Near matches (the same but for shares
    beyond rounding, or an amount off by the commission) are listed
    to leave out, import as well, or update, never left out silently.
    *Update* gives the register entry Vanguard's shares, price,
    commission, and amount; its date stays, and its cash is cleared.
    Refused for that row, which is listed, when the entry is
    reconciled, or its lots were chosen by hand and the shares differ
    (0.7.146, #101). Rollback puts the old figures back from the
    import's audit entries, refused when the entry was changed or
    reconciled since.
  - *Status.* Imported transactions are cleared (`c`); a transfer's
    other side is left as it is entered.
  - *Prices.* The holdings' share prices are not imported.
  - *Check.* The test import and the result compare, per account,
    shares of each fund and the cash with the holdings part, marking
    each difference (MIG-100). Where money market funds are held as
    cash, every such fund counts as cash, not only `VMFXX` (0.7.199).
    When several files list an account's holdings, one file's are
    checked, never their sum: the newest, where each gives the day its
    holdings are of (`DTASOF`; the CSV gives none); else any of them
    when they agree. A note names the file used. When they differ and
    no day tells which is newer, that account is not checked or
    adjusted, and a note names the files and what differs (0.7.225,
    #173).
    Import is offered only after a test
    import of the answers as they stand: the window opens with Test
    import, which becomes Import; any answer that changes the preview
    brings Test import back (0.7.144).
  - *Adjust* (0.7.144). A fund whose shares differ can be brought to
    the file's: ticked, the import adds Shares added (basis = shares
    × the holdings part's price, against Opening Balance) or Shares
    removed (no gain; lots chosen by hand are taken first in, first
    out), dated today, memo "Match Vanguard holdings", in the same
    batch, so a rollback takes it away. Nothing is adjusted unless
    ticked. After a test import, a gap under 0.01 share is ticked
    (rounding, likely; under one share before 0.7.172); a larger one
    is not and is marked as likely a missing transaction. A gap equal
    to the shares of one of the fund's transactions in the file, or of
    all of them from some day on, dated within 5 days of today and
    imported or already in the register, is never ticked, whatever its
    size: the row names them, as the file's balance probably does not
    include them yet (0.7.172). A fund the book has no security for, or
    shares to add with no price, cannot be adjusted. Cash is never
    adjusted. The check shows the book before the adjustment.
  - *Rollback.* All imports… rolls the whole batch back, every
    account at once, after a backup (MIG-080): transfers and
    conversions on both sides, lots by the lot engine, securities
    created unless used since. Refused once a posting of the batch
    is reconciled.
- **MIG-206** [1.0][S] **Fidelity account history** (#103): the same
  window, renamed File > Import > Vanguard or Fidelity…, also takes
  Fidelity's Activity & Orders history CSV. Its rows are given
  Vanguard's types and go through MIG-205 unchanged: accounts by
  number, start dates, money sources, duplicates, near matches and
  updates, test import, one batch, rollback.
  - *File.* A byte-order mark and blank lines, then the header `Run
    Date,Account,Account Number,Action,Symbol,Description,Type,Price
    ($),Quantity,Commission ($),Fees ($),Accrued Interest ($),Amount
    ($),Settlement Date`; rows newest first, every account in one
    file; the rows end at the first blank line (a notice and the
    download time follow, not read). Dates M/D/YYYY; Settlement Date
    empty but on trades (then the trade date is used). Quantity
    signed (negative on sales, zero on dividends); Amount net of
    commission and fees, read as both net and principal. No holdings
    part: no holdings check.
  - *Types.* Action is free text: the words before the fund's name
    (Description) give the type; the fund comes from Symbol, never
    from Action.

    | Action starts with | Read as |
    |---|---|
    | DIVIDEND RECEIVED | Dividend |
    | REINVESTMENT | Reinvestment (paired as MIG-205) |
    | YOU SOLD (EXCHANGE among the words: an exchange) | Sell |
    | YOU BOUGHT (words such as PROSPECTUS UNDER SEPARATE COVER may follow) | Buy |
    | PURCHASE INTO CORE ACCOUNT, of a Dividend's account, day, fund and amount that no Reinvestment takes | Reinvestment of that Dividend |
    | PURCHASE INTO CORE ACCOUNT, any other (MORNING TRADE after sales) | Sweep in |
    | REDEMPTION FROM CORE ACCOUNT | Sweep out |
    | NORMAL DISTR, RETURN EXCESS CONTR (no fund) | Withdrawal: Cash out to the money source; the money a distribution pays out, its tax withheld in the rows below |
    | FED TAX W/H, STATE TAX W/H (TAX W/H among the words; no fund) | Tax withheld: the action Tax withheld, to the built-in Tax Withheld category; no money source. With the withdrawal it is the distribution (CAT-065) |
    | TRANSFER OF ASSETS, no fund | Funds received: Cash in from the money source |
    | TRANSFER OF ASSETS with a fund and shares; ROLLOVER SHARES | Shares received: Shares added, cost basis the row's Amount (its value), price that over the shares; dated the Action's "as of YYYY-MM-DD" when earlier than Run Date. A money market fund held as cash: Cash in |
    | anything else | not understood: listed as an error, never imported |

  - *Money market.* SPAXX, FDRXX, FZFXX, and SPRXX are money market
    funds (INV-050) like VMFXX, whatever the book calls them.
  - Built from eight real downloads of a rollover IRA and an HSA
    (dividends, reinvestments, sales, exchanges, sweeps, a rollover
    in kind, an HSA transfer in, an excess contribution returned,
    distributions with tax withheld; 0.7.149). Other Actions
    (contributions, capital gain distributions) are added when a real
    row is seen.
  - *Reversed rows* (0.7.199). A dividend taken back is a MIG-205
    reversed row; a PURCHASE INTO CORE ACCOUNT is never read as its
    reinvestment.
  - *Register matching.* Tax withheld matches a register Tax withheld
    by amount; Shares received matches Shares added or an incoming
    share transfer by shares.
- **MIG-207** [1.0][S] **Bank and card downloads into review** (#108,
  #131, a piece of MIG-200): File > Import > Bank or Card (OFX/QFX)…
  takes one OFX or QFX file (SGML 1.x or XML 2.x) and adds its rows to
  the review list (CLI-040) as pending entries, not to the ledger.
  - *Statements.* A card statement (`CCSTMTRS`, or a bank statement
    `STMTRS` whose `ACCTTYPE` is `CREDITLINE`) goes to a credit card
    account; any other bank statement to a checking, savings, or
    money market account (0.7.189, #131), which review offers for a
    download's rows only. These are tested with made-up files only: no
    real sample was available. The import window and the guide call
    them experimental and not very well tested yet.
  - *Account.* In order: the account chosen in this import; the one
    chosen before for this statement account (setting
    `import.ofx.account.<bank>|<ACCTID>`, bank = `FID`, `INTU.BID`,
    `BANKID` or `ORG`; a bank statement's key also ends in
    `|<ACCTTYPE>`); the only open account of the statement's kind whose
    account number ends in the same last four digits as `ACCTID`
    (banks mask the rest). When a checking and a savings account end
    the same, `ACCTTYPE` decides. Several or none: the user chooses, or
    leaves the statement out. A choice is remembered. A statement with
    no `ACCTID` is refused (0.7.208).
  - *Currency.* A statement whose `CURDEF` is not `USD` is refused, by
    account and currency; without `CURDEF` it is taken as dollars. A row
    whose `CURRENCY` is another one is listed and left out;
    `ORIGCURRENCY` only says what the bank converted from (0.7.208).
  - *Rows.* Each `STMTTRN` becomes a pending entry: date `DTPOSTED`
    (date part only), payee `NAME` (else `MEMO`, else `TRNTYPE`),
    amount the negated `TRNAMT` (a charge is positive, a payment or
    credit negative, as CLI-040; so a deposit is negative, and Review
    entries says Money in), memo `MEMO`, no category yet. The check
    number is `CHECKNUM` on a row of money out or `TRNTYPE` `CHECK`,
    leading zeros dropped, when it is one to six digits; anything else
    there is a bank's reference and is left out. Zero amounts are
    skipped. What cannot be read is listed and left out, never guessed
    at: a row with a bad date or amount, a row or statement whose end is
    missing, a ledger balance (0.7.208). A tag with no value is an empty
    field.
    The entry's From is the file name.
  - *Duplicates.* A row is known by its statement account id,
    `DTPOSTED`, `TRNAMT` and name (else memo, else type; case and
    spacing aside), counted: each row received before accounts for one
    row of the file, one decided before one waiting (#118). These are
    kept as the bank gave them, apart from edits in review. A name not
    kept (before 0.103.0) may be any. The bank's own id is
    not compared: one card's OFX and QFX may differ in it (`BANKID`,
    `FID`, none). `FITID` is kept but
    decides nothing between downloads: some banks number the rows of
    each file anew. A row received before whose entry was approved, rejected,
    or matched is skipped. A rejection undone (UI-060) makes the
    entry pending again, so the row waits. A row whose approved
    entry's transaction was deleted since is shown "Imported before,
    since deleted" and skipped by default; "Add to Review entries
    again" adds a new entry (the old one gives up its `FITID`), never
    two. One whose entry still waits in review is
    not added again. It is matched anew, and a match takes that entry
    out of review (audited), so a row never waits twice. Nothing marks
    a row done until it is decided.
    Within one file, a charge given twice under one `FITID` is one
    row; two charges under one `FITID` are two.
    An entry waiting in review that repeats a row of the file (left by
    the rule before 0.7.163) is listed in the preview and removed
    (audited) by the import, but only down to the most such charges
    any one download gave, and never one dated the file's first day,
    which a bank may give in part.
  - *Matching* (#107), before review. A new row matches a
    transaction in the statement's account whose posting there
    equals `TRNAMT` (a split matches by its total), dated within the
    match window of `DTPOSTED`, not void, reconciled or not (a download
    may reach back past what was entered and reconciled), and not tied to a row of the same account's downloads already
    (matched, or approved from review). Of several, the closest date wins, then the
    earliest entered; each transaction takes one row, closest pairs
    first. The match window is 10 days unless set: the preview takes
    0 to 30 days, checks every row again at once, and the window used
    by an import is kept for the book's next. A wider one catches
    late posting; a narrower one is safer with repeat charges of one
    amount. A chosen match the window no longer offers is dropped.
    A transaction on the row's date whose payee shares a word
    (three or more letters or digits) with `NAME` but whose amount
    differs is a near match: shown, never taken unasked. The user
    may match a row to any of its candidates or near matches, or
    send it to review. A match marks an unmarked card posting
    cleared, leaves a cleared or reconciled one as it is, and records
    the row as an approved entry tied to the transaction
    with the posting's cleared status before (reconciled kept as
    cleared), so the row is received
    once; no amount, payee or category changes, unless the user
    chooses to match a near match with the bank's amount: the card
    posting becomes `TRNAMT` and the one other line its negation, the
    amount before kept on the entry. Refused for a split entry (more
    than one other line) or a reconciled one: change it in the
    register.
  - *Check numbers* (0.7.189, #131). A row whose check number an entry
    of the same amount has matches that entry first, up to 180 days
    back, whatever the match window. An entry with another check number
    is never its match nor a near match. A match does not fill a check
    number in on an entry typed without one; an approved new row
    carries its own.
  - *Transfers in two downloads* (0.7.189, #131). A transfer between
    two accounts, such as a card payment, is in both accounts'
    downloads. Each account's side takes one row, so the second
    download's row matches the transfer the first one entered. When
    both rows are in review, approving the first as `[Account]` enters
    the transfer; approving the second as a transfer back joins it: no
    second transaction, its side cleared, and Review entries says so.
    Joined: a transfer of the same amount between the same two accounts,
    within the book's match window, whose side in the row's account no
    download row holds. One Undo of an approval takes back what it
    joined too.
  - *Not in the download* (#107). The preview lists, per statement,
    transactions in its account dated within its rows' first and
    last dates, unmarked, that no row matches: not posted yet, or
    mistyped.
  - *Reconcile from the file* (#107). The result offers, per
    statement with an account and a `LEDGERBAL`, to open Reconcile
    (RCN) for that account. The start form's statement date and ending
    balance are empty, to type from the statement (0.7.189; was filled
    from the file). Below them it gives the download's balance
    (`BALAMT`, as the statement prints it: a card's balance owed
    positive) and its date (`DTASOF`), and **Use this balance** fills
    both in, to reconcile to the download with no statement. Offered
    also when nothing was new. A session already in progress is shown
    as it is. Matched entries are already checked, being cleared; those
    dated after the statement date are not listed. The offer and the
    form say how many of the statement's rows wait in Review entries
    (#108): the difference may not reach zero until they are approved
    or rejected. Reconcile shows the rows beside the register
    (RCN-090).
  - *Lost marks* (0.7.195). Importing a file again clears again the
    entries its rows were matched to or approved as that are no longer
    cleared; reconciled and void ones are left alone. The result says
    how many. With nothing else new, no batch is written.
  - *Import.* One import batch (format `ofx` or `qfx`), after a
    backup, the file archived (MIG-170). Nothing new: nothing is
    written. The preview shows per statement its account, how it was
    found, rows matched, to review (near matches counted) and
    received before, dates, and the statement balance (`LEDGERBAL`);
    then each row with what happens to it, several candidates or a
    near match flagged.
  - *Payee rules* (#110). A row going to review gets the payee of the
    first renaming rule, oldest first, whose text the row's payee
    contains or starts with (as the rule says), case ignored. The
    bank's own name is kept on the entry and shown under the payee.
    Rules set the payee only; the category stays blank and nothing is
    suggested. Matched rows, rows already in review, and entries from
    the command line or a file are not renamed; a new or changed rule
    changes no row already waiting. After a download row's payee is
    changed in Review entries, a rule is offered: the bank's name up to
    its first word with a digit (or starting `#`), the new payee; the
    user may change the text, the kind (contains, starts with) and
    payee, or decline. When a rule already matches with another payee,
    the offer is to change that rule; when one already gives that
    payee, nothing is offered. Nothing is learned unasked. Tools >
    Payees lists the rules: add, change, delete. A rule's text and
    kind are unique (case ignored); a payee with a rule counts as used,
    and a merge (PAY-030) moves its rules.
  - *Approval.* As CLI-040, once a category is chosen; the posting in
    the statement's account is cleared. A download row's category may
    also be an income category (0.7.189): one by its full path is taken
    first, then a spending one, then an income one by its last part.
  - *Rollback* (MIG-080, per account): the batch's entries are
    deleted, pending or not, and the transactions approved from them
    too, with the categories and splits chosen in Review entries; each matched posting gets its cleared status from before
    back, the transaction kept, unless it is reconciled, which stays.
    An amount changed to the bank's is put back, unless the
    transaction was changed again or reconciled since.
    Refused once a transaction approved from the batch is reconciled.
    A transfer another import's row also holds is not deleted: it stays
    as that import's, and this batch's side goes back to uncleared
    (0.7.189).
- **MIG-208** [1.0][S] **Investment downloads in QFX/OFX** (#109, a
  piece of MIG-200): File > Import > Vanguard or Fidelity… also takes
  investment OFX or QFX files (SGML 1.x or XML 2.x; an `INVSTMTRS`
  statement). Each transaction becomes the MIG-205 row it stands
  for, so accounts, start dates, money sources, sweeps, reinvestment
  pairing, register matching, near matches, holdings check and
  rollback are MIG-205's. The CSV stays.
  - *Accounts.* By `ACCTID`, as the CSV's account number, so a
    mapping made for the CSV carries over.
  - *Currency, and what cannot be read* (0.7.208). As MIG-207: a
    statement in another currency, or without an account number, is
    refused; a transaction or position in one, with a value that cannot
    be read, without its end, or (a position) without its security is
    listed as an error and left out whole.
  - *Funds.* By the `SECLIST` ticker; a security with no ticker is
    an error row and its transaction left out. A security listed more
    than once takes a real ticker over its id given as ticker, or none,
    whichever comes last (0.7.173).
  - *Types.* `BUY*` Buy; `SELL*` Sell, with tax withheld `WITHHOLDING`
    a Tax withheld row; `REINVEST` Dividend + Reinvestment; `INCOME`
    Dividend (every `INCOMETYPE`), with tax withheld; an `INCOME` with
    nothing withheld and a `REINVEST` of the same fund and amount,
    dated from the `INCOME`'s trade date to its settlement date, are
    one Dividend + Reinvestment (0.7.175); `INVBANKTRAN`
    Funds received or Withdrawal; `TRANSFER` with a security Shares
    received (value `AVGCOSTBASIS`, else units × price) or an outgoing
    share transfer, without one Funds received or Withdrawal. A sell
    and buy of other funds on one date for the same cash is an
    exchange. Other types (splits, return of capital, margin
    interest…) are error rows naming the type.
  - *Settlement fund.* A buy or sell of the settlement fund is a
    sweep: matched to a row it pays for or takes in, within MIG-205's
    window, one to one by amount, nearest first, else against one
    day's total, else several sweeps in a row within the window
    against one transaction they add up to, else several sweeps in a
    row against several transactions in a row of the same total, all
    within the window (0.7.175). The settlement fund's own
    dividend paid in cash is swept in like any. A sweep matched by
    nothing stands for money moved in
    or out: Funds received before it, or Withdrawal after it.
  - *Cash deposit.* Vanguard's bank sweep, a security named "Cash
    Deposit" with its id, or nothing, for a ticker, is the cash itself:
    its buys and sells are sweeps with no fund, matched as the
    settlement fund's, and left out; its interest is a Dividend in
    cash. One matched by nothing else is matched to the settlement
    fund's opposite sweep of the same amount within the window. It is
    never offered as a security (0.7.182).
  - *Reversed transactions* (0.7.199). One with the sign opposite to
    its type is a MIG-205 reversed row, listed as an error; it takes no
    part in pairs or exchanges. A reversed sweep of the settlement fund
    is the opposite sweep.
  - *Missing conversions.* Vanguard's QFX can leave out Roth
    conversions that its CSV has. When the QFX rows to enter sell or
    send out more of a fund than a Roth IRA holds that day, counting
    the register and the import, by 0.01 share or more, the preview
    warns by fund and says to use the CSV or enter the conversion
    first. A conversion of cash alone is not detected (0.7.184). The
    window says, before a file is chosen, to use Vanguard's QFX, or
    its CSV when the dates include a Roth conversion (0.7.186).
  - *Holdings.* `INVPOSLIST` and `AVAILCASH` are the file's holdings
    for the check after import. `AVAILCASH` is the money in the
    settlement fund or bank sweep, which is also a position: the
    position worth exactly `AVAILCASH` is counted once. A sweep with no
    ticker is dropped for the cash line; a settlement fund stays and
    the cash line becomes zero.
    Vanguard's cash deposit is cash, never a security, whatever
    `AVAILCASH` says. Where the two differ, cash is `AVAILCASH` if the
    file's purchases traded by `DTASOF` and settling on or after it
    make up the difference, which a note states; else the deposit,
    so that the cash check shows the difference (0.7.225, #174).
  - *FITID.* Each row taken (written, updated, or found already in
    the register) is kept with its statement account (`BROKERID|ACCTID`)
    and `FITID`. A later download leaves out a row whose `FITID` an
    import still in place took, even if its date or amount moved, or
    its transaction was deleted since (noted so); a
    near match not chosen keeps nothing. A row left out so whose
    register entry has another amount, other shares, or a date more
    than 5 days off (corrected by the broker, or changed by hand) is
    counted, listed, and named with both figures; rows that went to one
    entry as its total are compared as their total. The entry is not
    changed (0.7.174). Rollback, and clearing history
    (a new book from this one, UI-085), drop them. Batch format `qfx`.

### 12. Reports and Insights (RPT, CARD, INS)

#### 12.1 General report features

- **RPT-010** [1.0][S] Reports offer both tables and graphs where
  meaningful. A graph's date axis names days (a span of three months
  or less), months, or years (a span over three years, or points most
  of a year apart), each at its first point, at most twelve labels,
  spaced along the axis so they never crowd. Days and months name the
  year on a second line, under the first label and where the year
  changes ("Nov" over "2025", then "Dec", "Jan" over "2026").
  The money axis labels carry the dollar sign ($0, $250K, $5M, -$400).
  An axis that reaches a million is in millions throughout, whatever
  its step ($9.4M, $9.5M); steps under $1,000 are in full dollars
  (0.7.185).
  A graph with one series has no legend; the report names it. Bar
  names (asset classes) slant at 45° (0.7.122).
- **RPT-020** [1.0][S] Report settings (date range, accounts,
  categories, tags, grouping, columns) can be saved as named reports
  and rerun. Every report has one Customize dialog: date range, a
  Display tab (title, grouping, show options, columns with Reset
  Columns), and a tab per filter (Accounts, Categories, Payees,
  Securities, Tags as the report uses them), each with Select all and
  Clear all, which act on the rows shown while Contains holds text, here
  and in the spending card's and the budget's category lists (0.7.215). Ticking or unticking a category on a Categories tab does
  the same to its subcategories, which can then be changed one by one
  (0.7.78; a spending card's too). Closing a report whose settings
  changed since it was opened or last saved asks whether to save it.
  Merging or deleting an account, category, payee, security, or tag
  updates saved reports' filters: a merged record's ID becomes the
  survivor's, a deleted one is dropped, and a filter left empty
  becomes no filter (0.4.1). Display option **Totals on group heading**: a group's
  totals sit on its heading line and no closing "Total …" line
  follows; CSV export does the same. On by default for every report
  (0.7.170), so no "Total …" line breaks the names' order; a saved
  report without the setting takes the default. A group's line is bold, open or
  closed, and its name is the toggle: a click on it (its whole cell in
  the name column; the name alone in a compact report), or Enter or
  Space, shows or hides its rows. A faint arrow follows the name, ▾
  open or ▸ closed; Save PDF, which prints groups as the window shows
  them, keeps only the closed ones' arrows (0.7.170). Opening or
  closing a group never moves the columns: they keep the room every
  row needs, and the page's scrollbar is always there (0.7.170). The
  row under the mouse is shaded from its name to its last column, so
  the eye can follow it across; clicks do what they did (0.7.170).
  A closing label never reads "Total Total …" (0.7.5). A saved report
  is headed by its name, not its title and date range. A report chosen
  from the Reports menu replaces the menu's open copy of that report
  (asking first to save its changes; Save of a report with no name
  keeps it as a saved report and opens the new copy beside it); saved
  reports and drill-down reports stay. A saved report opened again
  replaces its open copy the same way (0.7.11). Saved reports sit in
  folders, one level, each report in one folder (0.7.12). "Unfiled"
  is permanent (never renamed or deleted); a newly saved report goes
  there. Reports > Saved Reports lists each folder by name as a
  submenu of its reports by name, then Manage Saved Reports…, a
  dialog with the folders as toggles over their reports and buttons
  Open, Create folder, Move to folder (a menu of the folders), Rename
  (the selected report or folder), and Delete (the selected report,
  after asking, or a folder with no reports).
- **RPT-030** [1.0][S] Every number in a report can be drilled into to
  show the contributing transactions (traceability principle). The list
  keeps the report's filters, so it adds up to the figure (0.7.206); a
  transfer row opens the other account's register for the column's
  dates.
- **RPT-040** [1.0][S] Date range presets: this month, last month, YTD,
  last year, last 12 months, custom; plus comparison to a prior period.
  The Date range dropdown (0.7.15), on the report bar and in Customize,
  lists in groups, in this order (no line between them, since the native
  dropdown draws one as a tall blank row): Include all dates; Monthly,
  Quarterly, Yearly (Tax Schedule only); Month to date, Quarter to date,
  Year to date; Last month, Last quarter, Last year, Last 30 days, Last
  12 months, Custom dates. Monthly, Quarterly, or Yearly shows a second
  dropdown beside it: this month back to the same month a year ago (13),
  this quarter back to the same quarter last year (5), or the last five
  years with this one. The current period is picked first. A saved
  report keeps the period it was saved with; one no longer in the list
  is added at its end. This month, This quarter, and This year are no
  longer offered (they differ from "to date" only by future-dated
  transactions); a report saved with one still opens with it, shown at
  the end of the list. Budget vs. Actual (BUD-090) lists whole-month
  ranges only (0.7.166). The comparison reports (RPT-210) list their own
  presets instead (0.7.32): Current week, Current month, Current
  quarter, Current year (each from its first day to today); Last
  week, Last month, Last quarter, Last year, Custom dates. A week
  starts on the Settings' first day of the week (SET-030). Include all
  dates, and Custom dates with no start, begin at the first normal
  (not void) transaction, or at the range's end when that is later:
  a book whose first transaction is dated ahead shows an empty report,
  not a range error (0.7.112).
  A report opened from the Reports menu starts at the period last
  chosen for it there, each report its own, kept in the book (0.7.187).
  Only the preset is kept: Last year stays last year, and Monthly,
  Quarterly, or Yearly opens on the current one. Custom dates are not
  kept; the last period before them is. No other setting is kept. Saved
  reports, and reports opened from a figure or a budget, neither use
  nor change it.
- **RPT-050** [1.0][S] Export to CSV and PDF; print. CSV goes to the
  Downloads folder, every group expanded. A text cell a spreadsheet
  would run as a formula (starting with `=`, `+`, `@`, tab, carriage
  return, or `-` not followed by a number) gets a leading apostrophe,
  so it opens as text; amounts, shares, percents, and dates are
  unchanged (0.7.112). Every text field is in quote marks, so a
  spreadsheet told to split on spaces keeps it in one cell; numbers,
  percents, and dates are not (0.7.126). Printing and PDF show only
  the report. Save PDF… asks Portrait or Landscape (remembered while
  the report is open), saves the PDF to the Downloads folder, and
  opens it in the PDF viewer, which is the preview and prints to
  paper. Kansha has no print-to-paper button: WebKitGTK prints blank
  pages in landscape through its print dialog (even with the
  orientation preset) and ignores CSS `@page` size, so Kansha sets the
  orientation itself and prints only to a file. On Windows, WebView2's
  PrintToPdf writes the file with the same settings (orientation,
  backgrounds, no header or footer). Save PDF is not built on macOS
  yet. On screen and on paper a report is a white page
  with dark text in every theme; its table's heading row stays in view
  while the report scrolls. A report with a graph can hide the graph
  or the table. Printing leaves the graph out and sets the report in
  9 pt (title 12 pt), whatever the screen font size. WebKitGTK does
  not repeat a table's heading row on later pages and ignores page
  breaks inside a table; a compact report (RPT-145) is therefore
  printed as one table per page, each with the heading row, split by
  Kansha so that a group heading never ends a page. Other reports do
  not yet repeat the heading row (0.7.5). Negative amounts show in
  the theme's negative color (red-brown on the report's white page),
  minus sign kept, on screen and on paper (0.7.5).

- **RPT-055** [1.0][S] **Export all transactions** (0.7.189, #130).
  File > Export > All Transactions (CSV)… writes every account's
  transactions, closed accounts included, in a date range (the reports'
  choices, All dates first) to one CSV file, so the user's data can
  always be taken elsewhere. One row per account and category line: a
  split has a row for each line, a transfer a row in each account. The
  columns: Transaction (a number the rows of one transaction share),
  Date, Account, Check number, Payee, Category or transfer account,
  Tags, Memo, Amount, Cleared (R, c or blank), Action, Security, Ticker,
  Shares, Price, Commission. An account's amounts add up to its balance
  (an investment account's to its cash). A voided transaction is there
  at 0.00 with "Void" under Cleared. Transaction notes are not in it.
  Shares leaving an account are negative (0.7.192), a split's ratio is
  under Action, and a conversion in kind entered by its value shows
  the price that gives. All dates has transactions dated after today
  too, unlike the reports.
  The dialog says that the file is not encrypted. The file goes to the
  Downloads folder, never over an existing one, with the quoting and
  formula guard of RPT-050, and the app says where it went.

#### 12.2 Reports in 1.0

- **RPT-100** [1.0][S] **Spending/Income by category** — for a period,
  with subcategory rollup; optionally by period (columns: week, two
  weeks, half month, month, quarter, half year, year) to show
  trends. The same report **by payee** totals each payee.
- **RPT-110** [1.0][S] **Net worth** — as of a date and over time
  (graph), by account group.
- **RPT-120** **[Withdrawn]** (0.7.121) **Account balances/status** —
  all or selected accounts as of a date. The Net Worth report
  (RPT-110) covers it with Interval None and chosen accounts (0.7.48);
  the Needs attention card names accounts with activity since their
  last reconcile, and the reconcile history (RCN-060) has the rest. A
  per-account status table would be a requirement of its own.
- **RPT-130** **[Withdrawn]** (0.3.22) Tithing report. Existing
  reports (Itemized Categories, Income/Expense by Category) cover it.
- **RPT-140** [1.0][S] **Tax summary** — totals of tax-related
  categories, investment income (dividends, interest, capital gain
  distributions), taxable realized gains (short/long-term), and
  withholdings, for a tax year. This supports tax estimation; it does
  not compute tax (planning is out of scope). Compact layout, as
  RPT-145 (0.7.5); Tax Item is cut with Account. Column S marks a
  split transaction (more than one category or transfer line); shown
  by default in the two tax reports, hidden by default in Itemized
  Categories and Payees; the tax reports hide Tag by default (0.7.5).
  Subtotal by (0.7.14): Category (the default: INCOME, EXPENSES, and
  TRANSFERS, then the category tree), Tax line (form, then line, in
  Tax Schedule order; lines with no tax line last), Account, Payee,
  Tag, Month, Quarter, Year, or Don't subtotal; every choice but
  Category has no sections, as Quicken. Subtotal by and Sort by are on
  the report bar. Defaults: Year to date (Tax Schedule and Capital
  Gains too; 0.7.187), sorted Account/Date.
- **RPT-145** [1.0][S] **Tax Schedule** — amounts by tax form and line
  (CAT-050) with their transactions, from taxable accounts; Schedule D
  by holding period from lot disposals, following the category filter
  (as Realized Gain/Loss) and the payee filter (0.7.206). A sheltered account's
  (CAT-065) distributions and the tax withheld from them are listed
  too; its own income never is, whichever accounts are chosen (Tax
  Summary too; 0.7.204). No overall total. Its Date
  range also offers Monthly, Quarterly, and Yearly (RPT-040). When
  Schedule A "Non-cash charity contributions" is over $500 for the
  period, its label adds "(Form 8283 needed)" (0.7.2); Kansha does not
  fill Form 8283. Compact layout, as Quicken's (0.7.5): no separate
  label column; a group's label spans the columns before Amount, and
  a transaction's first column (Date) sits under it; form rows are
  shaded; totals on the heading lines (RPT-020). Every row is one
  line and the table fits the page width, on screen and in the PDF
  for the chosen orientation, with every selected column: Description,
  Memo, and Tag are cut with "…" first, then Account, each to no less
  than 5 characters' width; Category and the other columns are never
  cut. What still does not fit is scaled down on paper and scrolls on
  screen. Cut text shows in full on hover.
- **RPT-150** [1.0][S] **Realized gains detail** (Capital Gains) —
  lot-level sales for a period, suitable for checking against broker
  Form 1099-B. Subtotal by short vs. long-term, month, quarter, year,
  account, or security, or none.
- **RPT-160** [1.0][S] **Investment income** — by security and
  account, for a period: dividends, interest, short- and long-term
  capital gain distributions, other; cash and reinvested alike.
- **RPT-170** [1.0][S] **Holdings/portfolio value** — positions,
  market value, basis, unrealized gain, as of a date. An account's own
  cash is a row; a holding with no price has no market value. Such a
  holding shows its basis on its row but is left out of the account
  and overall totals for basis, value, and gain alike, so they agree
  (0.7.109). Limited to some securities, it leaves the cash out unless
  Cash is ticked with them (0.7.206).
- **RPT-180** [1.0][S] **Asset allocation** — table and chart, by asset
  class as of a date; investment cash counts as Cash. A class opens
  Holdings for its securities (Cash: with the accounts' cash), a mixed one (SEC-050) included in each of
  its classes. The graph's bar names slant at 45° (0.7.122).
- **RPT-190** [1.0][S] **Cash flow** (0.7.49) — an option on
  Income/Expense by Category and by Payee, "Cash flow (transfers to
  other accounts)" in Customize. Besides income and expenses, it lists
  a TRANSFERS section with one row per account not chosen on the
  Accounts tab that money moved to or from (a loan's principal, a
  brokerage, a retirement account), in account-list order; a row opens
  that account's register. Transfers between two chosen accounts are
  left out, so the overall total is what the chosen accounts gained or
  lost (opening balances aside). By month with Interval Month. With
  every account chosen there is nothing to list, and the report is
  plain income and expense. Off by default.
- **RPT-200** [1.0][S] **Transaction report** — filtered list of
  transactions (general-purpose query tool). Not a new report (0.7.121):
  Itemized Categories and Itemized Payees (RPT-205), with their filters
  and saved reports, and the search box (UI-070) cover it, with these
  additions (0.7.122, #58). Subtotal by None (one list): every
  transaction in one list, no groups, one overall total; Itemized
  Categories adds a Category column after Memo, Itemized Payees a
  Description column after S. Customize > Display > Transactions:
  Uncleared, Cleared, and Reconciled (the account's own posting; all
  ticked is no filter), and Amount from … to …, by size with the sign
  ignored (blank is no limit). The tax reports ignore these filters.
- **RPT-205** [1.0][S] **Itemized Categories** and **Itemized Payees**
  — transactions grouped under INCOME, EXPENSES, and TRANSFERS by
  category (with subcategories) or by payee, with totals. Transactions
  sort by date then account, account then date, amount, or check
  number, ascending or descending. Compact layout, as RPT-145
  (0.7.11): INCOME, EXPENSES, and TRANSFERS are the shaded rows;
  categories, subcategories, payees, and accounts carry their totals
  on their heading lines; the overall total stays at the end.
  Subtotal by: Category (Payee) or Tag, then category (payee): one
  section per tag set (TAG-030) holding INCOME, EXPENSES, and
  TRANSFERS as above (0.7.59). A new one starts with Transfers off;
  Customize turns them on, and a saved report keeps its choice
  (0.7.80). The tax reports always count mapped transfers (CAT-050).
- **RPT-210** [1.0][S] **Current Spending vs. Average Spending** by
  Category and by Payee (Reports > Comparison, 0.7.32): spending in the
  date range against the average spending of the periods before. The bar
  has Date range (RPT-040), Compare to, and Subtotal by. Compare to
  offers the last 4, 8, or 12 weeks for a week range; the last 3, 6, or
  12 months for a month; the last 4, 8, or 12 quarters for a quarter;
  last year, the last 3 or 5 years for a year; all of these for Custom
  dates. The compared periods end on the range's last day, so they
  include it: Last month (September) against the last 3 months averages
  July–September; Current month on October 5 averages July 6–October 5.
  For Custom dates they are the whole periods before the current one on
  today's date instead: in 2026, last year is 2025 and the last 3 years
  2023–2025, whatever the range. Last year against last year is the year
  before it: in 2026, 2025 against 2024 (0.7.33). Average = the periods'
  total ÷ their number (periods with nothing count), rounded half-even;
  a group's or the total's average comes from its own total, not from
  its rows' rounded averages. Under the title, two lines, colons lined
  up: the Date range text and its dates ("Last quarter: 7/1/2026 -
  9/30/2026"), then the Compare to text and its dates ("Last 4 quarters:
  10/1/2025 - 9/30/2026"). Columns, kept close together: the row; the
  range's total, headed with the Date range text on one line ("Last
  quarter"); the average, headed "Avg spending" over the Compare to text
  on one line, with weeks, quarters, and years shortened ("Last 4 qtrs",
  "Last 12 wks", "Last 3 yrs", "Last 6 months") (0.7.33); Difference =
  range − average (positive: more spent than usual; the sign shows it,
  no color). Only expense categories count, as spending (positive; a
  refund lowers it); income and transfers are left out. By Category: the
  expense category tree, a parent's line carrying its subcategories. By
  Payee: one row per payee name, ignoring case, "(No payee)" last. Rows
  with nothing in the range or the compared periods are left out.
  Subtotal by: Don't subtotal, Payee (category report) or Category
  (payee report), Tag, Account, Tax Schedule (by tax line, in form
  order; categories with no tax line under "Not tax-related"). Amounts
  are per split, so a split counts once; a split with several tags
  counts under its tag set (TAG-030), "(No tag)" last. Customize has the
  Accounts, Categories, and Payees tabs; Totals only, save, CSV, and PDF
  as the other reports.
- **RPT-300** **[Withdrawn]** (0.7.121) Budget-vs-actual reports.
  Absorbed into BUD-090 (Budget reports: Current budget, Historical
  budgets). Budgets themselves: §12.5 (BUD-010 … BUD-090).
- **RPT-310** [1.0][S] Performance reports (TWR/IRR): Investment
  Performance (POS-030).

#### 12.3 Household cards (was Dashboard)

The cards the Insights view shows (§12.4). Until 0.7.21 these were
DSH-010 … DSH-040, from when they made a fixed dashboard; older
entries in Appendix A and migration 0014 use those IDs.

- **CARD-010** [1.0][S] Household cards showing net worth with
  breakdown and this month's income, expenses, and net. The Net worth
  card (double width, 0.7.40) lists one row per account group with an
  account, in the account list's order (Banking, Credit, Investments,
  Retirement, Assets, Liabilities, Other; ACCT-240), then a bold Net
  worth row, in three columns headed by year: December 31 two years
  ago, December 31 last year, and today (2024, 2025, 2026 in 2026).
  Every account counts, closed ones too, in the group it is in now;
  investments at market value as the Net Worth report has them; money
  owed is negative, so the rows add up to net worth. Cents are shown
  whatever SET-080 says.

- **CARD-020** [1.0][S] Upcoming scheduled transactions (next 14 days,
  configurable) and overdue items.

- **CARD-030** [1.0][S] Needs attention card: only problems are
  shown (0.7.25). With none: "✓ As of 2:32 PM: No problems found.
  10 checks passed." Otherwise "⚠ As of 2:32 PM: N problems found"
  and one notice per problem: what is wrong, the accounts or securities it is about (at
  most five, then "and N more", each linked to where it is fixed),
  and what the user can do. "Show checks" lists every check with ✓
  or ⚠ and words, not color alone. The checks, in order:
  
  - Database integrity: the number of problems, with a link to the
    details (File > Integrity Check). The check runs when the card
    is first shown after the book opens; after that the card uses
    the last result, which each backup's snapshot check (BAK-080)
    and File > Integrity Check replace.
  - Changes backed up: a change (any audit entry not made by the app
    itself) from before Kansha was started must have a backup made
    after it; changes made since it started are not counted yet. The
    notice gives the last backup's age ("12 hours", "3 days", "2
    weeks"). A last backup made with integrity problems is a notice
    too.
  - Last backup verified: the check at startup (BAK-080) failed, with
    the file and the reason; or the backup that was last when Kansha
    started has not been checked at startup. Verify backup… does not
    count. Nothing is said while the check runs.
  - Backup folder: none chosen, or the chosen one missing (BAK-030);
    backups go to Downloads. Links to Settings.
  - Security prices: out of date or missing, once per security held
    in an open investment account.
  - Overdue reminders (REC-130), with a link to Reminders.
  - Old uncleared transactions: checking, savings, and credit card
    accounts with uncleared transactions more than 60 days old (61 or
    more).
  - Accounts reconciled: the same account types, not reconciled in
    60 days (the last finished statement, or the last reconciled
    transaction for imported ones) and with a transaction dated after
    that (any, if never reconciled), so an idle account is not named
    (0.7.26).
  - Uncategorized transactions: transactions with a line in the
    top-level Uncategorized category (MIG-020), by account. The
    headline counts one that touches two accounts once (0.7.206).
  - Investment cash: open investment accounts with cash below zero.
    "As of" is the local time the checks ran (0.7.26). The card
    itself loads only on an insight that shows it.

- **CARD-040** [1.0][S] Each card has a stable ID and name: Net
  worth, This month, Net worth over time, Due soon, Needs attention,
  Budget (CARD-090), and each spending card (CARD-060) by its own name, ID
  `spending:<id>`.
  Insights choose and order them (INS-030). Migration 0014 turned the
  old fixed dashboard's card choice (`dashboard_cards`) into the first
  insight; migration 0015 names it "Status".

- **CARD-050** [1.0][S] The Net worth over time card graphs net worth
  at each month end over the last 1, 2, or 5 years, chosen on the
  card, with a "Fit graph to data" checkbox that sizes the money axis
  to the figures instead of reaching zero. Both choices are book
  settings; a new book shows 1 year from zero. The heading names the
  span: "Net worth, last 12 months", "…, last 2 years", "…, last 5
  years".

- **CARD-060** [1.0][S] Spending cards (0.7.36; was the one Auto
  Expenses card): the user makes any number, each with a name (unique,
  any case; its heading), chosen accounts, and chosen spending
  categories, kept in the book (`spending_card` table). Each card
  (double width) lists its categories, one row each by full name
  ("Car:BlueWagon:Gas", cut short with "…" when long), with Year
  (January 1 through the end of this month), Month (the 1st of this
  month through its end), and Monthly Avg (Year over the months begun
  this year, this one included, as Quicken does: 10 in October), then
  a bold Total row whose average is its own Year over the months.
  Year and Month count past and scheduled transactions (0.7.39):
  transactions through the month's end (later-dated ones too) and this
  month's pending scheduled occurrences from schedules whose register
  is a chosen account, overdue ones included (one from an earlier
  month is not); a split counts its lines for the chosen categories,
  an estimated amount counts as scheduled, and an entered occurrence
  counts once, as a transaction. A figure with scheduled spending in
  it says how much in its tooltip ("120.00 scheduled"). The heading
  reads "Name – Includes past and scheduled transactions", the note in
  lighter type. Expenses are positive; refunds reduce them. Each row is exactly the category
  checked; its subcategories are not added in. A chosen category with
  no transactions in the columns shown is left out (0.7.35, CARD-070);
  one whose purchases and refunds net to zero is listed. Only spending (expense)
  categories can be chosen. New spending card… on the insight's ☰ menu
  (INS-030) opens the card's Customize, titled New spending card, with
  Name blank, every open account checked, nothing else chosen, and the
  starting columns. OK needs a name and, in one step, makes the card
  and puts it last on the insight shown; Cancel makes nothing. A card
  with no category or tag says how to choose. The card's gear
  opens its Customize (0.7.187), with a Name
  field and an Accounts tab and a Categories tab as a report's
  Customize has (a refused name keeps it open with the reason), and
  Delete card… at the bottom left, not on a new card, which asks first
  (No returns to Customize as edited), naming the insights the card is on,
  and takes it off them. Taking a card off one insight keeps it.
  Merging a category or tag moves a card to the target, listed once;
  deleting a category, tag, or account takes it off the card (0.7.117).
  With no account or no category checked, it lists nothing (tags aside,
  CARD-070); with nothing in the columns shown, it says "No spending in
  the columns shown for what is chosen." Migration 0016 made the Auto
  Expenses card, if customized or shown, the spending card "Auto
  Expenses". A card shows at most "Rows shown on spending cards"
  category rows (Settings > Interface, 3–50, default 10; a book
  setting) (0.7.37); the rest scroll between the fixed header and
  Total row, by wheel, touchpad, or keys, with no scrollbar taking
  room. The edge with more rows past it fades, and two arrows there,
  about a capital letter high, a third and two thirds across (0.7.38),
  pulse from nearly unseen to unseen (still, when the desktop asks for
  less motion); clicking one scrolls a page. "Rows 1–10 of 24"
  under the table counts the rows in view; clicking it shows every
  row until clicked again. Printing shows every row.

- **CARD-070** [1.0][S] Spending card columns, tags, and the longer
  average (0.7.115). Purpose: spending cards keep the user aware of
  spending and of where to cut it, so a card should show whether this
  year is better or worse than usual. Customize gains a Tags tab and a
  Columns tab.
  
  Tags: a tag filter, as a report's. None checked counts every line;
  otherwise a line counts when it has any checked tag, its own or the
  transaction's, and a scheduled line by its tag. Tags with no category
  checked list every spending category with such a line; new ones join
  without choosing them.
  
  Columns: each card checks any of six, at least one, always shown in
  this order: Last Year, Year, Last Month, Month, Monthly Avg, 3 Yr Avg.
  A card starts with Year, Month, and Monthly Avg. Last Year is the
  whole of last calendar year, its tooltip giving January through this
  month a year ago ("Through Oct 2025: 8,200.00"). Last Month is the
  whole of last month (December in January). Both are transactions
  only, as is 3 Yr Avg. 3 Yr Avg is the monthly average over the last 3
  full calendar years (in 2026: 2023–2025, over 36 months). With less
  history it covers the months since the book's first transaction,
  headed by when ("Avg since Mar 2024"); with none before this year it
  is 0.00. Monthly Avg stays as CARD-060 has it, the unfinished month
  included. Each average's tooltip gives its months and total. With 3 Yr
  Avg shown, Monthly Avg above it shows ▲, below it ▼ (a symbol, not a
  color). A category is listed when it has a transaction in a period
  shown (Monthly Avg's period is the year), so CARD-060's "no
  transactions this year" becomes "none in the columns shown"; the empty
  card says "No spending in the columns shown for what is chosen." The
  heading's scheduled note shows only with Year, Month, or Monthly Avg.
  Only the periods shown are read.

- **CARD-080** [1.0][S] Spending card rows by tag (#68, 0.7.127).
  Customize gains **Rows by**: Category (as before; every existing
  card) or Tag. By Tag the card has one row per tag group as TAG-030
  has it ("Trip, Work"), by name, headed Tag, with the same columns,
  scheduled rule, Total row, and row limit: a line counts once, by
  its own tags and the transaction's (a scheduled line by its tag).
  Categories: none checked counts every spending category; checked
  ones only those. Tags: none checked lists every tag group and, last,
  "(No tag)" for untagged lines, so the rows add up to Total; checked
  ones count only lines with one of them, and "(No tag)" is not
  listed. No categories under the tag rows. Merging or deleting a tag
  changes the card's tags as CARD-060 has it.
- **CARD-090** [1.0][S] Budget card (#59, 0.7.166). This month of one
  budget: the summary band (BUD-040) with LEFT or OVER in words; the
  pace, "72% spent, day 22 of 31" (no percent without an expense
  budget); and up to three expense categories most over budget, worst
  first. Everything Else counts in the band but is not a category, so
  it is not named there. The card has a list to choose the budget,
  kept in the book; none chosen, or one since deleted, is the first by
  name. Clicking the card opens the budget at the year shown. It says
  so when there are no budgets, and when the budget has no years.
  A budget that lacks this year (#123, 0.7.178) shows the nearest year
  it holds, the earlier of two as near: dates, spending, budget, and
  categories are all that year's. This month is then January of a
  coming year or December of a past one, and Year to date is the whole
  year. In place of the pace, a coming year says "Starts" and its
  January 1; a past one, only the percent spent.
  The gear opens its **Customize** (#119, 0.7.167), which sets, in the book
  (`budget_card`):
  - Period: This month (default), or Year to date, January through this
    month as BUD-060's; the pace then counts days from January 1 to the
    end of this month.
  - Categories listed: Most over budget (default); Closest to the
    limit, those with spending, highest percent of budget first, over
    or not, and spending with nothing budgeted before all; or Ones I
    choose, the checked expense categories in the budget's order. The
    last two show the percent and what is left or over.
  - How many: 3 (default), 5 or 10. Ones I choose lists every checked
    one, and passes over those not in the budget shown. A merged
    category stays chosen as its target; a deleted one is dropped.

#### 12.4 Insights

- **INS-010** [1.0][S] Insights are views made of cards the user
  chooses, giving quick answers about income, spending, investments,
  and planning. The Insights view is in Tools > Insights, after
  Investments, and can be put on the navigation bar. It is one outlined sheet;
  its shaded title band holds the title "Insights", one tab per insight
  in the user's order with a ☰ on the one shown (every tab keeps room
  for it), and a + that makes a new one (0.7.187). Opening Insights shows the first
  tab. A book always has at least one insight; a new book's first is
  named "Status" and holds every card (CARD-010 … CARD-050).
- **INS-020** [1.0][S] An insight is a name (unique, any case) and an
  ordered list of card IDs, kept in the book (`insight` table). The
  same card can be on several insights, at most once on each. The card
  catalog is the UI's; an ID it does not know is skipped.
- **INS-030** [1.0][S] The ☰ on the tab shown acts on it, in three
  groups: Customize <name> insight… and New spending card… (CARD-060);
  Move left and Move right; Delete <name> insight…. The + after the
  tabs is Create new insight (0.7.187). Move left and
  Move right are greyed out at the ends. Delete asks first and is
  greyed out while only one insight remains; any insight, the first
  included, can be deleted while another remains. Customize and Create
  open the same dialog, laid out as Edit > Navigation Bar: a Name
  field; Available cards on the left, the insight's cards on the
  right; Add › and ‹ Remove; ▲ Up and ▼ Down; Save and Cancel. Create
  shows a new tab while the dialog is open; Cancel removes it and
  makes nothing, Save makes the insight and shows its tab. A refused
  name keeps the dialog open with the reason.
- **INS-040** Withdrawn in 0.7.22. Was: each insight can go on the
  navigation bar as its own button. Only Insights itself can
  (INS-010).

#### 12.5 Budgets (BUD)

Build plan and Quicken 2013 screenshots: `devdocs/budget-plan.md`.
Built 0.7.97 (migration 0021): the budgets, their figures, and the
Annual View; the Graph View's figures are built, its screen is next.

- **BUD-010** [1.0][S] A budget has a name (unique, any case), a list
  of income and expense categories at any level, and whole years. Each
  of its years holds one amount per category and month (`Money`,
  signed: a refund category may have a negative budget; missing = 0).
  A book may hold several budgets. Kept in the book; every change is
  audited.
- **BUD-020** [1.0][S] Menu bar: a Budget menu after Reports, holding
  Create Budget… and then the budgets by name (opens one). Create
  Budget… asks the name, the year the budget is for (this one or either
  of the next two; #120, 0.7.168; a name holding one of them picks it,
  0.7.171), and (0.7.171) which 12 months its
  amounts come from: the 12 whole months before the current one
  (default), or a calendar year with income or spending and a finished
  month, this year included. It lists the income and expense categories
  used in those months (for the default, also those first used this
  month, at 0) in two lists:
  - Left, averaged, where a category starts: every month gets its
    average, its total (BUD-030) over the months ÷ their number, whole
    dollars, half-even, rounded once. A year that isn't over averages its finished
    months only.
  - Right, spikes: each month gets the category's actual for the same
    calendar month (whole dollars, half-even, each month on its own; 0
    with none; negative for a net refund). The dialog says that an
    unfinished year's coming months get only what is entered.

  A click moves a category to the other list; Move all moves every one.
  A category moves alone, without its subcategories. Each row shows the
  average and the largest month; both lists sort by name or largest
  month. The spikes are kept in the book (setting `budget_spikes`) and
  start on the right for the next budget; they follow a category merge
  or delete, and one not used in the chosen months stays remembered.

  Then it opens the budget view. Balance Adjustment (RCN-040) is never
  picked; it can be ticked by hand. A budget opens on this year, or on
  the nearest it holds.
- **BUD-030** [1.0][S] Actual: per split posting to a category, in all
  accounts (investment accounts included); transfers and Opening Balance
  left out, distributions counted (CAT-065). In a sheltered account,
  income categories and Investment Fees are left out; its other
  spending counts (0.7.120). A figure's transactions list what it
  counts. Expense actual is spending (a refund lowers it); income
  actual is money received; both shown positive. A budgeted category's
  actual takes in its subcategories that are not budgeted themselves.
  Spending in categories not in the budget goes to an Everything Else
  row at the end of its group (actual only; ▸ lists them), but for
  Balance Adjustment, which counts only when budgeted. Balance =
  Budget − Actual for both kinds. A month's actual counts every
  transaction dated in it, later-dated ones included.
- **BUD-040** [1.0][S] The budget view is one sheet. Its title band
  holds the budget's name, followed by "Budget" unless the name says it
  already ("2026 Budget"; so do the dock and Back; 0.7.166), and a
  ☰ menu: Select categories to budget…
  (taking off a category that holds amounts in any year asks first,
  naming each such category by path; Cancel changes nothing; one with
  no amounts asks nothing),
  Budget reports: Current budget and Historical budgets (BUD-090), Copy this budget… (new name; categories and every
  year's amounts), Edit budget name…, Delete this budget… (asks first;
  transactions untouched), Create new budget…. Under it, the controls:
  View (Graph View, Annual View), then per view as BUD-060, BUD-070. A
  summary band shows expenses only for the range shown: SPENDING total,
  a bar of spending against the budget, the budget total, and the amount
  LEFT (or OVER). Rows: Expenses group, then Income group, each with its
  totals on its collapsible heading row; the last row is Total (Income −
  Expenses). A row names the category's path, the last name bold. The
  view shows whole dollars, rounded half-even in Rust; entry accepts
  cents. Over budget is said in words ("OVER", with ⚠) and what went
  over is striped, never by color alone. An amount over that rounds to
  $0 (50 cents or less) is on budget, "0 left": no ⚠ and no stripes, in
  the band, the Graph View and the Budget card (0.7.171). There is no
  other cushion. The band's bar is drawn as BUD-060's, here and on the
  Insights card.
- **BUD-050** [1.0][S] Moving with ◀ ▶ to a year the budget does not hold
  goes to the only other budget that holds it, in the same view, when
  the two share no year (0.7.171). Otherwise it asks, offering to open
  each other budget that holds the year; then to create a separate
  budget for the year; or to add the year to this one, with the amounts
  of the held year or only the categories (amounts 0). The separate
  budget (0.7.198, #139) holds that year alone, with this one's
  categories and the held year's amounts; this one is unchanged. A
  dialog suggests its name, the old one with the year changed ("2026"
  gives "2027") or added ("Household 2027"). It then opens on that
  year, in the same view. Last 3 months and Last 6 months do not ask; months outside the budget count as 0. The copy
  comes from the held year nearest the one asked for. A year not held
  shows its budgets as 0 and says so.
- **BUD-060** [1.0][S] Graph View. Second control: Monthly, Quarterly,
  Yearly, Quarter to date, Year to date, Last 3 months, Last 6 months.
  Monthly, Quarterly, and Yearly add a third control: the period with ◀
  ▶, the current one first, or the nearest the budget holds (January of
  a coming year; 0.7.171). Quarter and Year to date run through today,
  or through January of a coming year and December of a past one when
  the budget holds only that. Last 3 and Last 6 months are full months
  before the current one (as RPT-040's "Last" presets). Each row:
  the Actual, one horizontal bar, the Balance in words, and the period's
  Budget. The bar (0.7.171): the budget ends at the same line on every
  row, two thirds across, whatever its amount. Up to the line, solid is
  the actual and pale with an outline is the budget left; past it,
  stripes are what went over, in the budget's own scale. More than half
  over goes off the edge, with an arrow; a small amount over still
  shows, unless it rounds to $0 (BUD-040). With no budget (Everything Else, or a negative one), what is
  over fills the part past the line; a row budgeted at 0 says "No
  budget" before it. The parts differ in lightness and
  pattern, 3:1 or better in every theme, so they read without color; a
  key above names them. In words: "N left", "⚠ N over", or "⚠ N under"
  (a negative budget). Income is "N to come" or "N more than budgeted",
  the Total "N less than budgeted" or "N more than budgeted"; more than
  budgeted is solid past the line, with no stripes or ⚠. A Total
  budgeted at zero or less has no bar. The row under the mouse is
  shaded across, as in BUD-070. Hovering a row makes its Budget an edit box for the period:
  the amount is spread over the period's months, the remainder to the
  last month. An amount in whole dollars spreads in whole dollars. The
  columns and ▶ stay put from period to period (0.7.171).
- **BUD-070** [1.0][S] Annual View. Second control: the year with ◀ ▶.
  Third control: Details, Budget, Balance, Actual. Details shows Budget,
  Actual, and Balance for past and current months and for a future month
  with any actual already (0.7.171), Budget only for other future
  months; the others one column per month. After the current
  month (shaded), a to-date column; last, the year's column: Balance for
  Details and Balance, Budget for Budget, Actual for Actual. Both
  headings name the figure ("Balance to date", "2027 Balance"). Rows
  keep one height in every Show choice, and the row under the mouse is
  shaded across (0.7.171). Budget
  cells are edited in place (Enter and Tab move as in a spreadsheet).
  Actual figures open their transactions. Balance is bold, negative in
  the negative color. A line runs before each month: between every
  column in Budget, Balance, and Actual; in Details only at month
  boundaries, so a month's Budget, Actual, and Balance sit together. A
  second header row names the figure under each month in every Show
  choice. In Details and Budget, each month's "Budget" heading has a ☰
  menu: Copy <Month> budgets to all future months in <year>, to all
  past months in <year>, to all months in <year> (every category). A
  row's copy icon copies a month across that row the same three ways,
  its items naming the category. Each Budget cell has a ▾, shown on
  hover or focus and opened by click or Alt+Down: Apply forward to the
  end of <year>, Apply to all <year> (that category only), and Set
  <Month> budget based on average monthly values in this category,
  which sets that cell to the category's monthly average over the 12
  whole months before <Month>, none after the last whole month before
  today (as BUD-020). The to-date column shows only in the current
  year. A row's copy icon copies the month last edited in the row (the
  current month at first). The ☰ and ▾ menus and the copy icon show only
  with Details and Budget (0.7.101). Category rows are indented under
  their group's toggle. A copy (any of the menus above) or a set from
  the average is one change for Undo (UI-060): Undo puts back every
  cell of that budget year as it was, zeros included. A typed cell is
  not undoable. A ◂ after each month's name collapses it to a narrow
  column with its name and ▸, its cells blank; ▸ opens it (0.7.187).
  Collapse months and Expand months, left of the ☰, do all twelve,
  greyed out when there is nothing to do. The same months stay
  collapsed in every Show choice and year while the window is open; it
  starts with all open. The category, to-date, and year columns always
  show, and their figures count collapsed months.
- **BUD-080** [1.0][S] Deleting a category removes its budget amounts;
  merging one adds them into the target's.
- **BUD-090** [1.0][S] Budget vs. Actual report (#59, 0.7.166;
  formerly RPT-300) and the Budget card (CARD-090). One report, in
  Reports ▸ Budget. The ☰ menu opens it on the budget shown as Current
  budget (this year, one total) or Historical budgets (every year the
  budget holds through this one, side by side). Rows are the Annual
  View's, and its figures equal that view's; Everything Else opens to
  its categories. Columns, by month, quarter, year, or total only:
  Budget, Actual, Difference (budget − actual), % of budget (blank
  with no budget above zero, and on the Total row). Ranges are whole
  months; the one with today reads "so far". A period in a year the
  budget does not hold has a blank budget, not 0. A range of all of
  this year adds Projected year end (the actual of finished months
  plus the budget for this month and later) and Projected difference.
  Only over budget lists expenses over budget and totals just those.
  Sort by difference puts the worst first, Everything Else last. A
  figure drills to its transactions (RPT-030). A note says which
  budget it is and that past years use the amounts as they are now.
  Reports ▸ Budget also lists Historical Budgets, that report on the
  first budget by name (0.7.198, #139). Its range is not kept as Budget
  vs. Actual's (RPT-040).
  Print, PDF, CSV, and Save as the other reports. The toolbar starts
  with the Budget list, shown when the book has more than one budget.
  With Yearly, a budget that holds one year shows that year and no
  year list (0.7.198). Not included: budgets by tag or account, and alerts. Withdrawn (0.7.121): a category's history chart (the
  Income/Expense report by month, the average choice in BUD-070, and
  CARD-070's 3 Yr Avg cover it) and rollover of unspent balance (Annual
  View's To Date column shows the year's running balance).

### 13. Data Integrity, Audit, Backup, and Security (INT, AUD, BAK, SECU)

#### 13.1 Integrity

- **INT-010** [1.0][S] The transaction ledger is the single source of
  truth; balances, positions, and gains are derived.
- **INT-020** [1.0][S] All changes that touch multiple records (e.g.,
  a transfer, a sale consuming several lots) are applied in a single
  database transaction: all or nothing.
- **INT-030** [1.0][S] **Integrity check** (on demand and on a
  schedule, e.g., at startup) verifies invariants:
  - every transaction's postings sum to zero
  - both sides of every transfer exist and match
  - share balances equal the sum of open lot quantities
  - lot basis totals equal acquisitions minus basis consumed by sales
    and adjustments
  - reconciled balances match reconciliation history
  - every account's amounts can be added up (0.7.210)
  - SQLite `PRAGMA integrity_check` passes
  - the tables, indexes, views, and triggers are the ones a new book of
    the same version has; each that is missing, changed, or not
    Kansha's is named. Comments, spacing, and quoted names do not
    count. The checks do not use the book's own views, and its schema
    is not trusted (`trusted_schema` off) (0.7.216)
  - each migration the book went through is the one in this Kansha: from
    migration 39 on, the book records a fingerprint (SHA-256 of the SQL)
    of each, and one that differs is named by its number, also after
    later upgrades. The book still opens (0.7.221)
    File > Integrity Check always shows its result in a window. A check
    run automatically shows a window only when it finds problems; a clean
    result appears as a note in the status bar (UI-045). The window
    also shows the size of the change history (AUD-010): its entries,
    its bytes, and its share of the book, so whether the history is
    worth trimming can be judged (0.7.135).
- **INT-040** [1.0][S] Integrity failures are reported with specific
  records identified; the app never auto-repairs silently.
- **INT-050** [1.0][S] Derived values may be cached for performance,
  but caches are always rebuildable from the ledger and never treated
  as authoritative.

#### 13.2 Audit trail

- **AUD-010** [1.0][S] Every create, edit, void, and delete of
  transactions, lots, accounts, categories, payees, and schedules is
  recorded in an append-only audit log: timestamp, action, entity ID,
  before and after values, and origin (UI, import batch, scheduler).
  A merge's entry also lists the IDs of the subcategories, payees,
  schedules, and loans it changed (0.7.209).
  Prices are not audited (0.7): they move no money and can be fetched
  again; migration 0008 deleted the old price entries.
- **AUD-020** [1.0][S] View audit history for any transaction or
  account from the UI: History… in a register's context menu or an
  investment transaction's dialog, and in the account dialog. Fields
  and records are named as the dialogs name them (Account: Checking →
  Visa); one deleted since shows its number and "(deleted)". The stored
  entry keeps the IDs (0.7.215).
- **AUD-030** [1.0][S] Corrections to historical data are explicit and
  visible, never silent.

#### 13.3 Backup and restore

Decided 2026-09-29 (0.3.30), modeled on LostSheep: the live database
and every backup are encrypted, and one passphrase, the backup
passphrase, unlocks both. No OS keyring is used, since not every
platform has one. A book can also be kept without a passphrase, by
explicit choice only (SECU-015, 0.7.224).

- **BAK-010** [1.0][S] Backups are a first-class feature.

- **BAK-020** [1.0][S] Automatic backup on application close and
  before any import, schema migration, or bulk operation (merge, batch
  rollback, Find/Replace); and a timed backup a few minutes after a
  change (BAK-045).

- **BAK-030** [1.0][S] Manual "Back up now". Every backup, manual or
  automatic, is written to the backup folder chosen in Settings
  (SET-050); with none chosen, to the system Downloads folder. No
  destination is asked for. Setup says that a backup folder on the
  same computer (Downloads included) does not survive the loss of the
  computer; a cloud-synced folder, network drive, or
  USB drive does. Before each backup the folder is checked to be an
  existing folder. If it is not (e.g. after a restore on another
  computer), the backup goes to Downloads and the Needs attention
  card warns until a folder is chosen; Kansha never creates a file or folder at
  the missing path. Settings still save while the stored folder is
  missing; only a newly chosen folder must exist (0.7.107). When an
  older book is opened, which is backed up first, and there is neither
  a backup folder nor a Downloads folder, the start screen asks for a
  folder; it becomes the book's backup folder (0.7.216).

- **BAK-035** [1.0][S] Each backup is one `.zip` file named with the
  version of Kansha, the book and the time; an existing file is never overwritten. It holds:
  
  - `manifest.json`: backup time (UTC), app version, schema version;
    before an upgrade, also the version upgraded from (below).
    and whether the backup is encrypted (one that does not say is).
    Nothing financial, since it is readable without the passphrase.
  - the database snapshot, compressed and then encrypted (BAK-060);
  - the private key, locked with the backup passphrase (BAK-060).

  For a book without a passphrase (SECU-015) the snapshot is only
  compressed and there is no private key; a manifest that contradicts
  the contents is refused.
  
  Built (0.3.32, name changed 0.3.37 and 0.7.223, book name 0.5): the
  file is `Kansha-<version>-<book>-<time>-<kind>.zip`, the time in Unix
  seconds (10 digits), e.g.
  `Kansha-0.118.0-barton2026-1790706612-close.zip`; a name already
  taken gets `-2`, `-3`, … The version is the one that wrote the
  backup or, before an upgrade, the one upgraded from when the book
  knows it; it is only for people, and Kansha goes by the manifest.
  Names from before 0.7.223 (`<book>-<YYYYMMDD>-<HHMMSS>Z-<kind>.zip`,
  UTC, e.g. `barton2026-20260929-183012Z-close.zip`) are still read
  and pruned, together with the new ones by their time; no file is
  renamed. The first book is `kansha`. Names from before 0.3.37
  (`kansha-backup-2026-09-29T18-30-12Z-close.zip`) are the `kansha`
  book's, still read and pruned by the same rules. The manifest also
  records the book's name (0.5; older backups have none) and its ID
  (0.7.199; older backups have none). A book's ID is random, kept in
  the book, and given at its first opening; a copy of a book opened
  while the original is still where it was gets its own. The book also
  keeps the version of Kansha that last opened it, stored once its
  backup and upgrade are done. A `migration` backup is written by the
  new version but holds the data as the old one left it, so its
  manifest names both (`upgraded_from`), and Verify backup and Restore
  show "0.118.0, before the upgrade from 0.117.0" (0.7.222; older
  backups, and a book with no version stored yet, name one). The kind
  is `manual`, `close`,
  `migration`, `bulk` (before a merge), `import`, `restore` (the
  current book, before a restore replaces it), or `timeout` (a timed
  backup, BAK-045). The entries are
  `manifest.json`, `database.gz.age` (gzip, then `age`), and
  `private-key.age`.

- **BAK-040** [1.0][S] Configurable retention (e.g., keep last 10
  automatic backups plus one per month for 12 months). Only the open
  book's automatic backups in the backup folder, named as in BAK-035,
  are ever deleted; manual backups, other books' backups (0.5), and
  other files never are. The book's backups are those with its name and
  its ID (BAK-035); one with no ID counts by its name, but only while
  no other book of that name has a backup in the folder (0.7.199). A `timeout`
  backup is temporary and outside the count: only the newest one is
  kept, and only while no backup of any other kind (a manual one
  included) is newer.

- **BAK-045** [1.0][S] **Timed backup:** a set number of minutes
  after the first change since the last backup (Settings, default 5;
  0 = off; SET-050), a backup of kind `timeout` is made. The clock runs
  from the first change, not the last, so steady editing still gets a
  backup; a backup of any kind resets it. The status bar says the
  backup is starting and, when it is done, that it finished; a
  failure, a missing folder, or integrity problems flash (UI-045).
  After a failure the next try waits about 5 minutes. Retention keeps
  only the newest timed backup (BAK-040).

- **BAK-050** [1.0][S] Backups are consistent snapshots (SQLite online
  backup API, `VACUUM INTO`, or serialization), never a raw file copy
  of an open database. No unencrypted copy of an encrypted database is
  written to disk: the snapshot is taken in memory, or, if that fails under
  SQLCipher, it stays under the database key and that key goes inside
  the encrypted part of the backup.

- **BAK-060** [1.0][S] Backups are encrypted with a public key (`age`,
  X25519). Setting the backup passphrase makes a key pair: the public
  key, which can encrypt but not decrypt and need not be secret, and
  the private key, stored only locked with the passphrase (`age`
  scrypt). Backups therefore need no passphrase, and the passphrase is
  stored nowhere. Every backup carries the locked private key, so a
  restore needs only the backup file and the passphrase.

- **BAK-070** [1.0][S] Restore, on this or any computer, including at
  first start with no database (SECU-080): pick a backup `.zip`, show
  its manifest, ask for the passphrase it was made with (none for a
  backup without one, SECU-015), decrypt, run the integrity check, and show the comparison window (BAK-075). A
  file that unpacks to more than a backup can hold is refused before
  it fills the memory (0.7.208).
  Restore backs up the current database first (when there is one),
  then gives the restored database a new database key (SECU-010) and
  opens it. The restored book is of the backup's kind, encrypted or
  not; the window says so when the book it replaces is of the other
  (0.7.224). A backup from a newer schema is refused (§21); one from an
  older schema is migrated on opening. A backup of another book (by
  its manifest) is shown as such before it replaces this book's data;
  the book keeps its name (0.5). The warning (0.7.77) is boxed and
  bold, pulses three times as it appears (not with reduced motion),
  says the book keeps its name, and says to open the other book first
  to get it back instead; the Restore button reads "Replace" and the
  book's name, and is enabled only once "Replace this book with the
  other book's data" is ticked. Restore and setup's conversion
  write the new database and key file beside the old ones, then rename
  them into place, database first; at startup a swap a crash
  interrupted is finished (only the key file left to rename) or undone
  (0.4.5). The open book is closed only once the restored one is
  written in full; when a restore fails, the book is open again where
  possible, else the start screen asks for its passphrase, and the
  restore can be tried again (0.7.199). A current book that is there
  but not open (a restore from the passphrase screen) cannot be backed
  up or compared: the window says so, and its files are kept beside it
  as a book of its own, `<name>-before-restore-<YYYYMMDD>-<HHMMSS>Z`,
  which opens with its old passphrase and is never deleted by Kansha
  (0.7.199).

- **BAK-075** [1.0][S] Restore comparison window, shown before
  anything is overwritten, so the user sees whether the restore would
  replace newer data:
  
  - backup date and time, and the time of the last change in each
    database (from the audit log);
  - one row per account: number of transactions, backup and current;
    final balance (all transactions, future-dated included), backup
    and current; for an investment account the market value (cash
    plus holdings at each database's latest prices) instead;
  - differences marked with a symbol and bold, not by color; accounts
    only in the backup or only in the current database listed
    separately; a filter to show only rows that differ;
  - Restore and Cancel.

- **BAK-080** [1.0][S] Each backup is checked: the snapshot passes the
  integrity check before it is encrypted; after writing, the zip is
  read back and its manifest, structure, and checksum checked. A full
  decrypt-and-check needs the passphrase: "Verify backup…", the
  restore drill (§20.3), and the check at startup: right after the
  passphrase unlocks the book (SECU-020), the book's last backup (the
  one recorded, else the newest of the book's backups in the backup
  folder) is fully checked in the background with that passphrase,
  which is then dropped; for a book without one, right after it opens
  (0.7.224). The result, passed or failed with the
  reason, is recorded in the book; a failure flashes in the status
  bar (UI-045). Not after setup or a restore (0.7.24). The Needs
  attention card warns when the check failed or did not run; only
  the check at startup counts there (CARD-030, 0.7.25). "Verify
  backup…" is recorded in the open book only for one of its own
  backups (0.7.199). A snapshot
  with integrity problems is still backed up (a backup of a damaged
  book beats none); the problems are counted and the Needs attention
  card warns (INT-040). A backup before a merge or import that fails
  stops the merge or import.

#### 13.4 Security

- **SECU-010** [1.0][S] The database is encrypted at rest with
  **SQLCipher** under a random 256-bit key made when the database is
  created. The key is kept in a key file next to the database,
  encrypted with the backup public key (BAK-060). No OS keyring (D-20).
  Built (0.3.32): `<name>.key` beside `<name>.db` (UI-080), JSON holding the
  public key, the locked private key, and the database key encrypted
  to the public key. The database opens with the key in SQLCipher's
  raw form (no key derivation). A book without a passphrase is the
  exception (SECU-015).
- **SECU-015** [1.0][S] A book without a passphrase (0.7.224, #167).
  - Only by explicit choice: "No passphrase", off by default, at setup
    (SECU-080) and in File > New…, with a plain warning that anyone who
    can read the files can read everything in the book and its backups,
    copies in a cloud folder included. Empty fields are never that
    choice.
  - The database is plain SQLite with no key file; the choice is
    recorded in the book. It opens at once, with no passphrase screen.
    An unencrypted database that does not record the choice is asked
    about once.
  - Its backups and archived import files (MIG-170) are not encrypted
    either; there is no unencrypted book with encrypted backups. All
    are readable by the user only (SECU-095).
  - Settings > "Remove passphrase…" (asks for the current one, warns,
    says older backups still need it) and "Set a passphrase…" (says
    older backups can still be read by anyone). Each backs the book up
    first, as it was, writes the new files beside the old, and renames
    them into place, database first; a stop at any step leaves a book
    that opens, as before or as changed. Every row of data stays the
    same. Archived imports stay as they are.
  - An encrypted database without its key file is still reported as
    such (SECU-090), never opened or replaced as one without a
    passphrase. A key file beside a book without one is not that book's:
    it is left alone, and must be moved before a passphrase is set.
- **SECU-020** [1.0][S] At startup the user types the backup
  passphrase; it unlocks the private key, which unlocks the database
  key. One passphrase for the database and all backups. A wrong
  passphrase is asked again. "Show database key" in Settings asks for
  the passphrase, then shows the key, which opens the database in DB
  Browser for SQLite (SQLCipher build). The passphrase screen opens
  in a small window with the 感謝 mark and what *kansha* means. Every
  start screen shows the app and schema versions, as About Kansha
  does (UI-047, 0.7.101). The window grows to its working size when
  the book opens, or at once for setup, restore, or a new book. Each size is the one last used
  on that screen (SET-070, 0.7.41), else 520×760 for the small window
  and 1280×800 for the working one.
- **SECU-030** [1.0][S] Clear warning at setup: a lost passphrase
  makes the database and all backups unrecoverable. The user is
  prompted to record it durably (e.g., password manager). Below 12
  characters a new passphrase, at setup, for a new book, or changed,
  shows that it is short and what is harder to guess; it is still
  taken (0.7.217).
- **SECU-040** [1.0][S] Change backup passphrase: asks for the old and
  new passphrase, makes a new key pair, and re-encrypts the key file
  with the new public key; the database key does not change. Old
  backups keep the passphrase they were made with.
- **SECU-050** [1.0][S] External browsing is supported
  read-only. Direct edits via external tools are unsupported; the
  integrity check (INT-030) will detect resulting inconsistencies.
- **SECU-060** [Withdrawn] Auto-lock after an idle period (withdrawn
  0.3.30; the desktop's screen lock serves). May return later.
- **SECU-070** [1.0][S] No network access except explicitly enabled
  features: price download (PRC-040), off until "Allow price download"
  is turned on in Settings, and currency rate lookup (REG-036), off
  until "Allow currency rate lookup" is. The one other request is Help >
  Check for a New Version… (UI-077), made only when that is chosen,
  never by itself. Requests go from Rust, never from the webview, and
  carry only the ticker (and, for a past As of date, the days around
  it), or the currency and date; the version check carries nothing
  about the user or the book. Each also carries Kansha's version. No
  telemetry. Some choices hand a fixed address to the web browser, and
  Kansha itself requests nothing: Help > User's Guide (PDF) and Open
  the PDF (astryx.tools, 0.7.191), Open downloads page (GitHub), and a
  web link in the guide (the IRS). The window can open no other
  address, and Kansha's own requests go over https alone, also after a
  redirect (0.7.217). The in-app guide is part of the
  app. The guide's "Your Data Stays With You" lists every use of the
  internet and what is sent, and About points to it; a test fails on a
  web address in the code that it doesn't name (0.7.197, #138).
- **SECU-080** [1.0][S] First-run setup, one screen in order: (1)
  create a new database (named, in a folder, UI-080) or restore from a
  backup (BAK-070); (2) choose
  the backup folder (default Downloads, with BAK-030's note); (3) set
  the backup passphrase, with SECU-030's warning, or choose none
  (SECU-015). An existing
  unencrypted database goes through the same screens once and is
  converted, or stays as it is with that choice; when converted, the
  unencrypted file is then deleted, not wiped, so its
  content can stay on the disk until it is written over (0.7.217).
- **SECU-090** [1.0][S] A missing or damaged key file cannot be
  repaired; the database is recovered by restoring a backup. Changes
  since the last backup are lost; the backup on close (BAK-020) keeps
  that window small.
- **SECU-095** [1.0][S] On Linux and macOS the key file, the names copy,
  and entry files are written so that only the user can read them (mode
  600), and the inbox folder is made for the user alone (700). So is
  the database of a book of either kind, also an existing one, when it
  is opened, and a backup without a passphrase (0.7.224). An
  existing file changes when it is next written. Windows leaves them to
  the folder's rules. Exports and saved PDFs, written to be used
  elsewhere, take the system's default (0.7.217).

### 14. User Interface and Settings (UI, SET)

#### 14.1 Navigation and layout

- **UI-010** [1.0][S] One "Accounts" panel beside the register,
  left or right (Settings), with the grouped account list and "Show
  closed accounts". It is headed by an "Accounts" bar as wide as the
  panel, shown open or closed: the triangle at its left opens the panel
  (kept open) or closes it; while the panel is closed, the rest of the
  bar drops the list down to pick an account; the gear at its right
  arranges the list (ACCT-240).
  Status messages show in the same row, on the other side. The panel
  and the drop-down slide open and shut (at once for reduced motion);
  the panel ends level with the view's sheet. Open or closed is
  remembered.

- **UI-015** [1.0][S] **Import and Export** (0.7.150): every import
  and export of the book is in two File submenus, as Quicken's File
  Import and File Export. File > Import ▸, most used first: Bank or
  Card (OFX/QFX)… (MIG-207), Vanguard or Fidelity…
  (MIG-205, MIG-206), Prices… (PRC-030; was Tools > Import Prices…),
  QIF… (MIG-040), then Entries… (CLI-030). File > Export ▸
  Holdings (INV-085), Investment Transactions
  (CSV)… (INV-080), then All Transactions (CSV)… (RPT-055). QIF export is not
  planned (0.7.181). Review Entries… (CLI-040)
  stays in File, below them. Navigation bar buttons already chosen keep
  working (UI-020). Their file pickers open on the Downloads folder
  (where downloads and saved attachments land), not the system's
  recent files; Import prices uses the system picker too. Each
  import window (Prices, QIF, Vanguard or Fidelity, Entries) shows
  one drop area: drop the file (several for Vanguard or Fidelity)
  on it, or click its button for the picker. Tauri catches a drop
  itself (`dragDropEnabled`) and hands over the paths and the pointer
  position. The area under the pointer takes them, the same as paths
  from the picker. On Linux the webview's own drop events bring no
  files. The area names what was dropped, or says that nothing
  readable came. A file dropped anywhere else in the window is
  ignored, never opened as a page.

- **UI-020** [1.0][S] Navigation bar under the menu bar with
  user-configurable buttons (Edit > Navigation Bar): the Investments
  screen, any menu item (Insights among them), or any account, in the
  user's order, each with an icon and a text label; Reminders shows
  the number due. The search box (UI-070) is at its right.

- **UI-025** [1.0][S] Back and Forward (0.7.34): two arrows at the left
  end of the navigation bar walk the screens visited this session:
  Insights tabs, accounts, Manage tabs, searches, reports, and the
  Calendar, Reminders, Accounts, Reconcile, and Investments windows. A
  step is a screen; register filters, sort, scrolling, report setting
  changes, and dialogs are not steps. Back to a window in the dock
  brings it to the top; back to a closed window reopens it, a report
  with the settings it had when closed, without asking to save. Accounts
  deleted since are skipped. Each arrow's tooltip names where it goes
  ("Back to Checking"); with nowhere to go it is dimmed. The history
  starts at the startup screen (SET-060), with nothing to go back to
  (0.7.35), and lasts while the book is open. No keyboard or
  mouse-button shortcuts.

- **UI-030** **[Withdrawn]** (0.7.57) Account view tabs (banking:
  Register | Scheduled | Reconcile history). The Calendar shows one
  account's scheduled items with its projected balance (CAL-040,
  CAL-050), and the Reconcile view has the account's history; tabs
  would repeat both. An account opens to its register.

- **UI-040** [1.0][S] Several reports can be open at once, each in a
  window that fills the view area. Windows not on top wait in a dock
  bar at the bottom of the main window, one text label each, on one
  row: as it fills, every label is cut with "…" in proportion to its
  length, its tooltip giving it whole (0.7.170). A detail report's
  label starts with what it lists ("Food: Itemized Categories", "Fuel
  (Auto): Itemized Categories"), its title unchanged; clicking
  a label brings that window to the top. Going to any other view
  leaves the open windows in the dock. The dock is generic. Closing a
  window shows the view under the windows; a report opened from another
  report's or a budget's window goes back to that window instead, or if
  that one is closed, to the one it came from. Minimize does so too when
  that window was the last thing shown (0.7.170). The
  Calendar, Reminders (Scheduled Transactions), Accounts, Reconcile,
  and Investments (0.5.2) screens are windows too, one each, as is the
  search (UI-070, 0.7.227). File > Exit and the
  window's close box ask to save each changed report first; Cancel
  keeps the app open.

- **UI-045** [1.0][S] A status bar shares the row of the Accounts
  button, on the side away from it (left-aligned against the window
  edge when the button is on the right, right-aligned with a margin
  when it is on the left). It stays when the book is empty, without the
  button. Any part of the app may post a note; it clears itself after
  30 seconds. An alert (a backup that failed, was made with a missing
  folder, or found problems; an integrity check that could not run)
  flashes once a second in bold and stays 60 seconds; with reduced
  motion asked for, it does not flash. A new message replaces the
  old one. Back Up Now, report exports (CSV, PDF), and the automatic
  integrity check report there rather than in windows. So does an error
  that no screen shows (0.7.220, #141): a command's own message as it
  is, anything else in plain words with its detail in the console.

- **UI-047** [1.0][S] Help > About Kansha shows the 感謝 mark and
  what *kansha* means ("Japanese for gratitude"), the app version, the
  schema version (the newest this build opens), a short description,
  a sentence on when Kansha uses the internet, with a link that closes
  About and opens the guide at "Your Data Stays With You" (0.7.197,
  #138), and three headed sections (0.7.176, #127): Feedback and suggestions,
  with the address feedback@astryx.tools as plain text; Disclaimer and
  warning (where the data is, the passphrase can't be recovered, no
  tax, investment, or legal advice, no warranty, back up); and License,
  "Kansha is released under the MIT License. © 2026 sparsile." with a
  License button that shows the bundled LICENSE text. Close stays in
  view while the text scrolls. The installers carry the license too
  (0.7.101).

- **UI-048** [1.0][S] The Kansha User's Guide (0.7.95). The Help
  menu has Help for this screen (F1), User's Guide, and User's
  Guide (PDF), then About Kansha (0.7.134, #86). The guide is written in Markdown chapters under
  `guide/chapters/` and built with `just guide` (pandoc and typst)
  into `src-tauri/help/kansha-guide.pdf` and, the same text,
  `src-tauri/help/kansha-guide.json` (0.7.133, #84). Only the JSON is a
  bundle resource (0.7.191, #133); the PDF is a file of its own on each
  release. Neither is committed (#83): `just build` and
  `just build-exe` build them first on Linux, and the release
  workflow builds them in its own job, with pinned and checked pandoc
  and typst, for every platform's build, which fails if the
  JSON is missing or empty. A build without it (CI, Windows without the
  tools) bundles an empty stand-in and says the guide "is not in this
  build".
  - User's Guide (PDF) opens
    `https://astryx.tools/kansha_assets/kansha-guide.pdf`, the guide of
    the latest published release, in the web browser (0.7.191, #133; was
    the bundled copy). If no browser opens, the status bar says so and
    gives the address (UI-045). The PDF ends
    with an index (0.7.122): the terms in `guide/index-terms.txt`,
    Quicken's words among them as "see" entries, each with the pages
    of its first mention in each section; page numbers link to their
    pages.
  - Help for this screen, and F1 (0.7.134, #86), shows the help
    popup: a dialog over whatever is open, the start screen and
    other dialogs too, with only the guide section for where the
    reader is, titled by it. Over a dialog, the dialog's own section
    (each dialog names one, the shared Modal's `help`, but About and
    Confirm); the dialog stays open with what was typed. Otherwise
    the section for the view or window, as below (Search has its
    own, "Search Every Account"); with no book open, "Opening Kansha
    Each Day". F1 again closes it. A link moves within the popup,
    Back returning;
    Escape or Close leaves the view and its history as they were and
    gives the focus back. Open in the User's Guide closes it and
    opens the Guide view at that section; not over a dialog or with
    no book open. Tests fail when a dialog or a view or window kind
    names no section, or one not in the guide. F1 in the Guide view
    itself does nothing.
  - User's Guide opens the Guide view (#84): the contents on
    the left (chapters; the open chapter's sections under it), the
    chapter on the right with its pictures, tips, and tables. A link
    to another section moves there. Each section opened is a history
    entry, so Back and Forward walk the guide. The menu and F1 open
    the section for where the reader is (#87): a register's chapter
    (investment and loan registers their own), Reconcile, Scheduled,
    Calendar, Accounts, Investments, a budget, a report window, each
    Tools tab, Insights, Settings, Search; elsewhere the section
    last shown. While a
    chapter scrolls by hand, the contents marks the section being
    read: the last heading scrolled past a reading line near the top,
    a line that in the last screenful slides down to the bottom with
    the page, so the short sections at the end are marked in turn; a
    click in the text marks its section; a section just opened stays
    marked until the reader scrolls; no history entry (#88). Each chapter ends with Previous chapter
    and Next chapter, named (#89). A screenshot clicked opens full
    size in a modal named by its caption (#91); built but off
    (`guideFlags.zoom`), since the column already shows most
    screenshots near their own size: until then a click does nothing.
  - The Guide view's search box (#85; Ctrl+F puts the cursor in it
    there) finds the sections holding every word typed, any case,
    each matched from the start of a word ("split" finds splits,
    "rth" not worth) (#92); a "quoted phrase" counts as one word,
    matched whole.
    The index's terms count as other ways to say a word: a Quicken
    word ("QuickFill") finds its term's sections. Results list
    "Chapter › Section" with the text where the words sit closest;
    sections whose heading matches come first, then those whose words
    sit close together (nothing extra once about 100 words apart),
    then by how often the words occur; at most 50. Opening a result
    shows its section with the words marked, scrolled to where they
    sit closest. ▲ ▼ beside the box, and Enter or Shift+Enter with
    the search unchanged, step through the matches one at a time,
    each centered and outlined, "Match 2 of 5 · Result 3 of 8"; past
    a section's last match, the next result's section opens at its
    first (#90). A word of 3 letters or more that starts no guide
    word is read as the nearest guide word, one edit away (two from 8
    letters), and the results say "Showing results for …" (#92);
    quoted phrases and index words stay as typed.

- **UI-050** [1.0][S] Keyboard shortcuts (0.7.58), and no others for
  now: Ctrl+N, a new transaction in the register; Ctrl+Z, Edit > Undo
  outside a text field (UI-060); Ctrl+F, Edit > Find, which puts the
  cursor in the navigation bar's Search box with its text selected,
  from any view and from inside a text field (nothing happens while a
  modal is open); in the Guide view, its own search box (UI-048).
  F1 shows the help popup for where you are or the dialog open
  (UI-048); in the guide's search box, Enter and Shift+Enter step
  through the matches. Cmd stands for Ctrl on macOS. Menus show the
  shortcut beside the item. Full keyboard operation of the register.

- **UI-060** [1.0][S] Undo for the most recent register change in the
  current session: creating, editing, voiding, or deleting a
  transaction, or changing its cleared status, in banking and
  investment registers. One level; Edit > Undo or Ctrl+Z (outside a
  text field, where Ctrl+Z undoes typing). The transaction comes back
  exactly as it was (same ID, postings, links, and lots; an imported
  one is its import's again, so rolling that back removes it, 0.7.203), as an
  explicit reversing change recorded in the audit log. Offered only
  while nothing else has changed since; lost when the book closes.
  Undoing a change to a reconciled transaction asks first. Deleting a
  transaction entered from a schedule cannot be undone (it gives the
  occurrence back, REC-160); the question before such a delete says so
  instead of naming Undo (0.7.215). A Find/Replace (REG-170) is one change:
  one Undo puts back every transaction it changed. Approving an entry
  from the review list (CLI-040) is a change too: Undo removes the
  transaction and puts the entry back as pending; rejecting one is
  too: Undo puts it back as pending. A budget copy or set from the
  average (BUD-070) is one too. An investment change
  that rewrites other transactions (editing or deleting one re-plans
  the holding's later sales, transfers, splits, and returns of
  capital) cannot be undone: undo would put back only part of it.

- **UI-070** [1.0][S] Search box in the navigation bar: finds
  transactions by payee, category, memo, note, check number, account
  name, or amount, across all accounts or (from a register) in that
  account only. Results are a list, newest first, one line per
  transaction and account (an investment transaction shows its cash
  posting, or its holding's when it has none); choosing one opens its
  account on that transaction. Under a split transaction, its split
  lines that match (line memo, category, or amount) are listed,
  indented: line number, category, memo, and amount as the split
  panel shows them. Choosing a line opens the transaction's edit with
  the split lines showing and that line ringed (0.7.133, #82).
  The results are a window (UI-040), named for the text searched, one
  at most: opening a result leaves it in the dock, and a new search
  replaces it (Back returns to earlier ones). It searches again each
  time it comes back to the top, and when a transaction changes while
  it shows, keeping its place in the list. Emptying the search box
  while it shows closes it and returns to where the search was made
  (0.7.227).

- **UI-075** [1.0][S] **Menu and gear icons** (0.7.187). A ☰ opens a
  menu of actions; a gear opens settings directly; a + makes a new one.
  Every account's gear opens Edit account; a loan's terms have their
  own Loan details… button (0.7.188).

- **UI-076** [1.0][S] **Tour** (0.7.187, #62). Help > Take a Tour shows
  ten steps, each a title, a sentence or two, and a link to its User's
  Guide section: Welcome, the account list, a register, entering a
  transaction, Investments, Insights, Budgets, Reports, Settings, and
  Backups and help. It is never offered by itself. A step frames what
  it is about (an outline, the rest dimmed) with the box beside it; the
  app behind cannot be used, and the tour changes no data. It goes to
  each screen itself; the register is the account list's first, ahead
  of investment accounts. The account list step frames the Accounts
  panel, or the Accounts bar while the panel is closed, and says how to
  open and close it (0.7.188). A step whose subject is not on the
  screen (an empty book) says what would be there, in a centered box.
  The box and the outline have colors of their own in each theme
  (0.7.188). Back, Next, Skip; Esc skips. However it ends, the
  screen, the history, and the open windows are as when it began; a
  guide link then opens the guide. Welcome lists which of these the
  book has no open account of, and offers to add them first, never
  requiring it: cash; checking; savings (or money market); credit card;
  investment (any type).

- **UI-077** [1.0][S] **Check for a new version** (0.7.189, #129).
  Help > Check for a New Version… asks GitHub for the project's latest
  published release (drafts and prereleases are not) and says either
  "You have the latest version" or "Version X is available", with a
  button that opens the downloads page in the browser. Versions compare
  by number (0.110 is newer than 0.95). No connection, no published
  release (0.7.235, #177), another error from GitHub, or an answer that
  cannot be read, each gives its own plain message. It downloads and
  installs nothing, and never runs by itself.

- **UI-080** [1.0][S] **Books** (0.5). A book is a database file and
  its key file side by side, `<name>.db` and `<name>.key` (none for a
  book without a passphrase, SECU-015), in any folder; its name is the database's file name without `.db`, and it
  names the book's backups (BAK-035). A new or renamed book's name is
  1 to 40 letters, digits, `-`, or `_`, starting with a letter or
  digit. One book is open at a time. File > New… asks for the name,
  the folder, the backup folder, and the passphrase (SECU-030); the
  open book is closed (backed up) once the new one exists. File >
  Open… picks a book's `.db` file; File > Recent lists the books
  opened on this computer (SET-070); either closes the open book
  (backed up) and asks for the other one's passphrase, if it has one. File > Rename
  Book… renames both files after the passphrase, if any, and moves the book's
  inbox (CLI-030) and names copy (CLI-080) with them; a file whose
  name is taken under the new name stays, never overwritten, and a
  move that fails does not fail the rename (0.7.111). Earlier backups
  and archived imports keep the old name; backups are no longer
  pruned. Kansha starts in the most
  recent book still on disk (`KANSHA_DB` overrides; on a new computer
  setup names the first book, `kansha` by default, or opens an
  existing one). The passphrase and missing-key screens offer
  "Create a new book…", the first-run form for a book beside the one
  that is there (an existing book is never replaced). The app identifier is `tools.astryx.kansha`; the
  default book folder and the per-computer config file (SET-070) are
  under it. A rename a crash
  interrupted is finished at the next start. The window title shows
  the book's name.
  - *One window per book* (0.7.199). While a book is open Kansha holds
    an operating-system lock on `<name>.lock`, an empty file beside it,
    through rename, restore, and passphrase change. A second copy of
    Kansha says "this book is already open in another Kansha window"
    and does not open, rename, or replace it. The system lets go of the
    lock when Kansha ends in any way. In a folder that cannot lock
    files the book opens without.
  - Before a book's files are renamed or replaced, its `-wal` file is
    written back; changes still in it are moved along or the step is
    refused, never dropped (0.7.199).

- **UI-085** [1.0][S] **New book contents** (0.7.46). File > New…
  asks how the new book starts:
  
  - **Empty**: the built-in categories only (CAT-060, RCN-040), for
    a book that will be filled by import (MIG-020).
  - **Standard categories**: the built-in categories plus a
    predefined household category list, with tax-related flags and
    tax lines set (P-06). The list is the data file
    `crates/kansha-core/data/standard-categories.toml` (0.7.52): one
    line per category with its path, kind, tax-related flag, and tax
    line by form and line; built-in categories are not repeated.
  - **Copy of this book** (only when a book is open): a refresh of
    the open book. Everything is copied except transactions:
    accounts, categories with their tax lines and flags, payees and
    memorized payees, tags, securities and prices, schedules and
    reminders, budgets, saved reports, insights and cards, the
    navigation bar, and the book's settings. The user picks
    **Balances**: *Zero* (every account opens at 0), *Carry each
    balance* (each account's balance on the carry date, by default the
    last day of the previous year (0.7.75), becomes its opening
    balance on that date, reconciled), or
    *Carry, and keep transactions after the carry date* (0.7.63, a
    year-end copy: as Carry, and every transaction dated after the
    carry date is copied too). The carry date is on its own line under
    the Carry choice made; with Zero there is none (0.7.74). The
    user picks whether closed accounts are copied or dropped;
    schedules and reminders that use a dropped account are dropped
    with it. With Zero, investment accounts are copied without
    holdings or lots. With either Carry (0.7.63), an investment
    account carries its cash and each lot open on the carry date:
    its open shares and basis (after earlier sales, splits, returns
    of capital, and transfers) as Shares added dated the carry date,
    keeping the lot's acquired date, so short and long term stay
    right; its memo is "Opening Balance, acquired" and that date
    (0.7.64). Lots in tax-deferred and tax-exempt accounts carry as lots
    too (no collapse to totals, MIG-130). A lot sold whole before the
    date does not carry; nor do realized gains before it. Each choice
    in Start with and Balances has a tooltip saying what it copies
    and, last, when to choose it (0.7.75); the Carry tooltips say to
    enter the last day of the year being closed.
  
  Built-in categories are in every new book. Per-computer settings
  (SET-070) are not in a book and are not copied. The passphrase and
  backup folder are asked for as for any new book (UI-080), and the
  new book's audit log starts empty. The first-run form and "Create
  a new book…" on the passphrase and missing-key screens offer Empty
  and Standard categories only (no book is open to copy).
  
  Built (0.7.53). Empty is chosen unless another start is picked;
  closed accounts are copied unless unticked. A copy also leaves out
  reconciliations, imports, schedule occurrences (each schedule keeps
  its next due date), and the old book's backup records. A closed
  account an open account links to (an investment account's cash, an
  asset's loan) is kept. With either Carry, so is a closed account
  with money or shares on the carry date: it stays closed, and its
  balance and lots carry (0.7.76). A carried balance is one Opening
  Balance entry per account with money, dated the carry date, in a
  closed account too; an investment account's carried cash is a Cash
  in or Cash out, not reconciled.
  
  Year-end copy (0.7.63). Transactions dated on or before the carry
  date go, with their lot records and tags; later ones are kept with
  their IDs, tags, splits, cleared status, and import batches. A
  later sale, transfer, split, return of capital, or average-cost
  change of a carried lot points at the lot carried in its place, so
  every account's balance and every holding (shares, basis) match the
  old book on every date from the carry date on, and realized gains
  after it are the same. Lots bought or transferred in after the date
  are kept as they are. Reconciliations with a statement date after
  the carry date are kept; a later entry in an earlier statement stays
  reconciled without it. Schedule occurrences due after the date are
  kept (each schedule keeps its next due date). A closed account a
  kept transaction is in is copied even when closed accounts are
  dropped. The audit log starts with the opening entries. On the last
  day with transactions it is the same as Carry.

#### 14.2 Settings

- **SET-010** [1.0][S] Themes: Light, Dark, Classic (the Quicken
  2013 look), Matrix (green on black; OK is cyan and a problem amber,
  since text is green), and Nordic. Nordic is the theme when none is
  stored, whatever the OS prefers. Each theme is a readable CSS file of
  variables (colors only); switching is instant. Picked at the right
  end of the menu bar. Stored per computer, not in the book (SET-070).
- **SET-020** [1.0][S] One base font size, 10–24 px in 1 px steps
  (default 13). All text, spacing, and column widths scale with it;
  themes do not set sizes. Picked at the right end of the menu bar,
  after the font. Stored per computer, not in the book (SET-070).
- **SET-025** [1.0][S] Font: System (default), Arial, Verdana, or
  Courier New, whatever the theme. Each is a font stack that falls back
  to the nearest analogue where the named font is missing (System is
  the OS's own UI font); themes do not set fonts. Picked at the right
  end of the menu bar, between the theme and the size. Stored per
  computer, not in the book (SET-070).
- **SET-030** [1.0][S] Date display format: MM/DD/YYYY (default),
  DD/MM/YYYY, or YYYY-MM-DD. Every user-facing date, shown or typed,
  follows it, dates in error messages included; a four-digit year
  typed first is always accepted. When the format changes, a date
  already typed in an open field is rewritten and stays the same day
  (0.7.199). Logs and histories show timestamps
  as `YYYY-MM-DDTHH:MM:SSZ` (UTC). First day of week.
- **SET-040** [1.0][S] Default lot selection method, which a new
  investment account starts with (each account and security then
  keeps its own, LOT-100); stale-price threshold in days (default 7; a
  security's own value wins). Holdings file (INV-085): its folder
  (default Downloads) and Write the holdings file after each change
  (default off). (Tithing percentage withdrawn, 0.3.22.)
- **SET-050** [1.0][S] Backup folder (default: the system Downloads
  folder; BAK-030), retention (BAK-040), and the timed backup's delay
  in minutes (BAK-045; default 5, 0 = off). Change backup passphrase
  (SECU-040); Show database key (SECU-020); Verify backup… (BAK-080):
  Settings offers these in one "Backup tools" list with an Apply
  button, with Remove passphrase…; a book without a passphrase has only
  Verify backup… and Set a passphrase… (SECU-015). Allow price download (PRC-040, SECU-070; default off).
- **SET-060** [1.0][S] Startup behavior: "On startup open to:"
  Insights, Investments, Reminders, Calendar, Accounts, or any account
  (every new view or account joins the list); run integrity check at
  startup. The Insights button always opens Insights at its first tab
  (INS-010).
- **SET-080** [1.0][S] The Settings dialog is a category list (Interface,
  Data, Investments, Register, Notifications, Backups) over one card
  showing that category's settings, with OK and Cancel below on the
  right. Edits are kept until OK. Interface: date format, first day of
  week, startup view, account list side, show cents in account bar
  balances (ACCT-240). Data: integrity check at
  startup, Due soon look-ahead days. Investments: stale price days,
  lot method, price download. Register: REG-036, REG-070, REG-110,
  REG-120, REG-050 (first split line category), SET-090.
  Notifications: REG-130 … REG-160. Backups: SET-050.
- **SET-070** [1.0][S] Settings are stored in the book's database
  (`setting` table; portable with the data and restored with it),
  except per-computer ones: theme, font, font size (the passphrase
  screen needs them before a book is open), window sizes, and the
  recent books list with their paths (UI-080). Those are kept in a config file
  in the OS configuration folder, written by Rust. Browser storage
  (localStorage) is not used for settings. The window keeps two sizes
  for each screen resolution (logical pixels): the start page's and
  the working window's, maximized or not. A size is saved half a
  second after the user stops resizing, and on close; it is cut to
  fit a smaller screen. The window's place is not kept (Wayland does
  not let an app set it); it opens centred where the system allows
  (0.7.41). The size saved is measured the way it is set (on Linux,
  GTK's window size without the decoration shadow), so a window
  opened and closed keeps its size, and it is cut to the screen's
  free area before it is saved (0.7.56).
- **SET-090** [1.0][S] "Play a sound when a transaction is entered"
  (Register; default off, stored in the book). On, a short ding plays
  when a transaction is saved in a register (bank or investment, new
  or edited) or entered from a reminder. Deleting, voiding, marking
  cleared, and reminders entered at startup are silent. The sound is
  made by the app (no sound file); with no sound device nothing plays
  and the save is not affected. With the setting on, the sound output
  is started when the book opens and when the setting is saved, so the
  first ding is not late (0.7.130).

#### 14.3 Command line and file entry (CLI)

Spending transactions can be entered without opening the window: from
a command line or from a file of entries (a phone app is [Later],
CLI-090).
None of these needs the book's key or reaches the ledger directly:
every entry waits in a review list until approved in the app.
Decided 2026-10-12 (D-150 … D-180, Part V).

- **CLI-010** [1.0][S] Kansha accepts spending transactions entered
  outside the register: one entry from a command line, or a file of
  entries. Splits are
  allowed; a refund is a negative amount. Transfers and investment
  transactions are not: those stay in the app. The register stays the
  main way to enter transactions.

- **CLI-020** [1.0][S] Entries use a defined format, not free English
  (D-170). A file starts with `kansha-entries 1` (format and version),
  then an optional `from "<sender>"` line naming who sent it. Each entry is one line:
  
  ```
  <date> <payee> <amount> <category | split> acct <account>
      [memo "<text>"] [id <uuid>]
  ```
  
  For example:
  
  ```
  kansha-entries 1
  from "My laptop"
  # Ohio trip
  2026-10-12 Shell 45.20 Auto:Fuel acct "Double Cash" memo "Ohio trip"
  2026-10-12 Costco 182.40 split acct Checking
    120.00 Food:Groceries
    62.40 Household memo "paper goods"
  2026-10-14 Costco -24.99 Household acct Checking memo "return"
  ```
  
  - Split lines are indented under their entry, each an amount, a
    category, and an optional memo; they must add up to the entry's
    amount. Every split line has its amount.
  - Dates are written out (`2026-10-12`). `kansha add` and `kansha
    run` also take `today`, `yesterday`, and the book's date format;
    they write dates out before the inbox, so the app sees only `2026-10-12`.
  - Amounts are read as text straight into cents, never through a
    float. A negative amount is a refund.
  - A name with spaces is quoted. `#` starts a comment; blank lines
    are skipped.
  - Payees are free text; a new payee is created when its entry is
    approved.
  - Categories and accounts must already exist: expense categories
    and the open spending accounts (Checking, Savings, Cash, Credit
    Card, as CAL-040). An unknown or ambiguous name is an error
    listing the close matches; nothing is guessed, and no category is
    created.
  - `id` is a unique ID (UUID) made when the entry is made. An entry
    without one gets one from Kansha, made from the file's entries
    (dates written out, sender left out) and the entry's place in it,
    so the same file sent again gets the same IDs and adds nothing.
    Two equal entries in one file stay two; a file using `today` run
    on another day is new entries; an edited file is a new file, all
    of it shown again for review. `kansha add` makes a random ID: the
    same entry typed twice is two purchases (0.7.108).

- **CLI-030** [1.0][S] Ways in (D-160):
  
  - `kansha add` with no entry asks for one field by field: date
    (Enter for today), payee, amount, account, category or `split`,
    then split lines until nothing is left, then memo. Each answer is
    checked as it is given (names against the names copy, below); a
    wrong one is asked again with the close matches. A split line is
    its amount and category at once, or the amount alone, after which
    its category is asked; after each line the amount left is shown.
    Tab completes account and category names from the names copy.
    Nothing is kept in a history file. The amount and each split
    line's amount take a sum as the register does (REG-035): `+ - *
    /`, `*` and `/` first, rounded half-even once (0.7.91). `=` works
    the sum before the cursor out at once; Enter on a sum does too,
    and shows the total (`= 23.43`). On a split line with its
    category, the sum has no spaces (`3.99*2 Groceries`), or is
    worked out with `=` first. A sum that is malformed, divides by
    zero, or comes to zero is asked again. Files and `kansha add
    <entry>` keep plain amounts.
  - `kansha add <entry>` and `kansha run <file>`, started from a
    command line, check the format, write the entries to the book's
    inbox folder (`<book>-inbox/`, beside the book), and exit. They
    open neither the book nor a window, and need no passphrase or
    key. The book is the one named with `--book <path>`, else the
    last one opened.
  - They check category and account names against the names copy
    beside the book (`<book>-names.txt`, CLI-080) when it is there:
    case is ignored; a unique last part resolves (`Groceries` is
    `Food:Groceries` when no other category ends in `Groceries`);
    the entry is saved with the names as spelled in the book. A name
    that matches nothing, or more than one, is an error listing the
    close matches, and nothing from the command or file is saved.
    With no copy, names are not checked and the answer says so.
    Review checks every name against the book either way (CLI-040).
  - File > Import > Entries… in the app does the same for a file
    chosen there (a file saved from email, Signal, or a chat app),
    checking names against the book itself.
  - The window and its sign-in are unchanged. No background (tray)
    mode.
  - `kansha --version` prints the version number alone to standard
    output and exits, with no window, book or passphrase (0.7.190).

- **CLI-040** [1.0][S] Everything entered this way is **unverified**
  and lives in a pending table outside the ledger (D-180): it changes
  no balance, register, report, reconciliation, or lot. When the book
  is opened, when files arrive in the inbox (Kansha watches it while
  the book is open), and when its window gets focus, Kansha reads the
  inbox and lists the entries for review, with their sender. Each is
  approved (it becomes an ordinary transaction), edited and approved,
  or rejected; name errors are fixed there. A file that cannot be read,
  kept, or removed is reported like one with bad content, and the files
  after it still come in (0.7.216). Every field is edited in
  the review row, split lines included. A split can also be edited
  after approval: Approve and open approves it and opens it in the
  register for editing with its split lines showing. When that edit ends (saved or not), the review list
  opens again if entries are still pending; leaving the register or
  Undo first cancels this. Review can be put off; the list stays until
  it is empty.
  
  - The list is a window (a panel, UI-040), not a dialog: it waits in
    the dock while a register or any other view is used, and its dock
    label or File > Review Entries… brings it back, read again so
    names made meanwhile resolve. An edit not saved is dropped when it
    goes to the dock. Approve and open leaves it in the dock.
  - Split, beside the category box of the entry being edited, gives it
    split lines under its row: category or `[Account]`, amount, and
    memo each, as the register's split panel (TXN-020). The category
    typed so far goes into the split, after the first split line
    category when one is set (REG-050). An empty amount is offered
    what is left and then follows the other lines and the total until
    it is typed over; sums are worked out (REG-035); Tab out of the
    last line opens another while some is left. Line amounts are
    signed as the entry's (a refund's are negative). Saving needs
    every line to have an amount and a category and the lines to add
    up to the total; blank lines are dropped, and one line alone
    becomes a plain category. Removing every line gives the category
    box back.
  - The list puts the focus on the first ready entry's Approve, and
    moves it on after each approval or rejection; with none ready, on
    the first entry's Edit. Account and
    category boxes in the review row complete names as the register's
    Category box does (REG-030), and payee boxes as its Payee box does
    (PAY-020); a new payee name stays as typed. With no entries left, Later becomes
    Close and takes the focus.
  - Undo (UI-060) undoes an approval: the transaction is removed and
    the entry is back in the list as pending.
  - The review list opens by itself when the book opens with entries
    pending. Entries that arrive while the window is open do not open
    it; the count in File > Review entries… (n) and a status bar note
    change instead.
  - A file is accepted whole or not at all; every bad line is
    reported by its line number.
  - An entry whose `id` was seen before is skipped, so sending a file
    twice adds nothing.
  - A file read from the inbox is kept in the import archive
    (as MIG-170) and removed from the inbox.
  - The list is grouped by account, each group under its account's
    name. A bank or card download's entries (MIG-207) arrive with no
    category: marked ⚠ No category yet, not approved until one is
    chosen. The category box also takes a transfer as `[Account]`
    (a spending account, not the entry's own).

- **CLI-050** [1.0][S] Entry only writes. Nothing returns balances or
  other book data; the command line answers only "accepted
  (unverified)" or the errors.

- **CLI-060** [1.0][S] On by default: no key is stored and nothing
  reaches the ledger without approval. Known exposure: entry files are
  plain text until read, in the inbox and in whatever app carried
  them (email is not end-to-end encrypted); the names copy beside the
  book (CLI-080) is plain text too, holding category and account
  names only. Encrypted entry files are [Later].

- **CLI-070** [1.0][S] Each accepted file or command is audited with
  its source (`cli`, `file`), sender, and time received; approval and
  rejection are audited too.

- **CLI-080** [1.0][S] Kansha keeps a `kansha-names 1` file beside the
  book, `<book>-names.txt`: the expense categories (with
  subcategories) and the open spending accounts. No payees. It is
  written each time the book closes, for the command line's name check
  (CLI-030). Exporting it for a phone is part of CLI-090 (File >
  Export > Names for Phones… was removed in 0.7.192).

- **CLI-090** [Later][S] Phone app: a separate project, not specified
  here. It reads `kansha-names 1`, records entries (memo and splits
  included), and shares `kansha-entries 1` files through the phone's
  share menu (email, Signal, chat apps). Not in 1.0.0 (#60). To cut
  the friction (0.7.121): a names export (File > Export > Names for
  Phones…, built and then removed until the app exists, 0.7.192), with
  the names as a QR code too; an inbox location setting, so the inbox
  and the names copy can sit in a synced folder the phone also reads
  and writes; and encrypted entry files (CLI-060) using a public key
  given to the phone at pairing. Pairing over the network and polling a
  mailbox are not planned.

---

## Part III — Non-Functional Requirements (NFR)

- **NFR-010** [1.0][S] Platforms: Kubuntu 26.04 LTS and Windows
  10/11. macOS must not be precluded (no platform-specific code
  outside the native layer).
- **NFR-020** [1.0][S] Single-user, local-only; data in a single
  SQLite database file.
- **NFR-030** [1.0][S] Monetary values are exact: no binary
  floating-point arithmetic anywhere in financial calculations (see
  Section 19).
- **NFR-040** [1.0][S] Performance: register with 10,000 transactions
  opens in under 1 second; typical reports render in under 2 seconds
  on Stan's hardware. A book keeps up to 50 MiB of database pages in
  memory, so it is read and decrypted once (0.7.1). Balances on many
  dates (Net Worth, the Net worth over time card, and, since 0.7.214,
  Investment Performance) are read in one pass per account (0.7.23).
- **NFR-050** [1.0][S] Data volume: comfortably supports 20+ years of
  data (hundreds of thousands of transactions). A command that makes a
  backup first, or reads much of the book, does not run on the window's
  own thread, and its dialog takes no second click meanwhile (0.7.213).
- **NFR-060** [1.0][S] Durability: SQLite WAL mode with
  `synchronous=FULL`; no data loss on application crash. A fault
  inside a command is answered with an error, its write rolled back;
  closing still backs up the book (0.7.216). On Linux the app starts
  with WebKitGTK's DMA-BUF drawing off, unless the user set
  `WEBKIT_DISABLE_DMABUF_RENDERER` themselves: with the NVIDIA driver it
  crashed WebKit's own process as the app closed (0.7.230).
- **NFR-070** [1.0][S] Schema is documented and stable enough for
  external read-only inspection.
- **NFR-080** [1.0][S] Accessibility: keyboard navigation throughout;
  respects font-size setting; adequate contrast in all themes. The
  focused field or button takes the theme's focus background and text
  colors, not only an outline; a text field selects its contents on
  focus so typing replaces them. Applies app-wide. An open dropdown
  list takes the theme's option colors, its selected row the theme's
  selection colors, and the app's font size (#18, 0.7.128). Text keeps
  4.5:1 on striped, future, and current-month backgrounds and as a hint
  in an empty field; in the Calendar only the number of another month's
  day is dimmed, not what is due (0.7.215). The selected row of a
  register differs from the other rows and the header in lightness, not
  only in hue: Matrix and Nordic reverse it, dark text on a bright band
  (0.7.229). On Linux
  WebKitGTK draws it as a GTK popup that ignores the page's CSS, so
  the app styles that popup through GTK whenever the theme, font, or
  size changes. A dialog opens with the focus on its first field, or its
  first button when it has none; Tab and Shift+Tab stay inside it; when
  it or a context menu closes, the focus goes back to where it was, or
  to the dialog beneath. A question opens on OK, but on Cancel when it
  deletes, voids, or merges something away, or drops typing not saved,
  so that Enter does not do that (0.7.211, #154). The register's Payee,
  Category and Memo columns keep a readable width at every font size;
  when the columns do not fit, the headings, rows and entry row scroll
  sideways together (0.7.212, #155).
- **NFR-090** [1.0][S] Dates are calendar dates without time zones
  (financial dates never shift due to time zone conversion).

---

## Part IV — Design

### 15. Design Principles and Rationale

These principles are drawn from the original notes and
discussion. They guide design decisions and resolve conflicts between
requirements.

#### 15.1 The ledger is the source of truth

Balances are never stored as authoritative facts. The chain is:

```
Account → Transactions (postings) → Calculated balance
Investment Account → Security transactions → Lots → Positions → Market value / gain
```

**Rationale:** this makes it possible to reconstruct the state of any
account at any historical date, and to answer "why does this account
say $842,173.19?" by drilling down to the exact transactions. A stored
balance can drift; a derived one cannot.

#### 15.2 Double-entry internally, simple on the surface

Every transaction is stored as postings that sum to zero. Categories
are modeled internally as income/expense ledger accounts, so a grocery
purchase is a posting of −$184.32 to Checking and +$184.32 to the
Groceries category.

**Rationale:** double-entry guarantees money cannot be created or lost
by a bug or a half-finished edit, and makes transfers and splits
natural. The user sees a Quicken-style register, not debits and
credits. Note that this is more rigorous than Quicken itself, which is
essentially single-entry with linked transfers.

#### 15.3 Explicit corrections, never silent changes

Edits are logged with before/after values; destructive actions prefer
void/close over delete; reconciliation adjustments require
confirmation.

**Rationale:** trustworthiness depends on being able to see what
changed and when.

#### 15.4 Start with the essential accounting engine

Tax lots with FIFO and specific identification come first; wash sales,
inherited shares, and complex corporate actions are deferred.

**Rationale:** cost basis is the most complex part of the
model. Getting the core right and tested before adding edge cases
reduces risk.

#### 15.5 Account-centric, not screen-centric

Users navigate to an account and see everything about it (register,
holdings, lots, income, performance) rather than switching between
global screens.

#### 15.6 Modular with defined interfaces

Each module exposes a defined API and does not reach into other
modules' storage directly. This allows later modules (budgets, OFX
import, tax planning) without restructuring.

#### 15.7 Verify against authoritative sources

Seed investment lots from brokerage cost-basis reports rather than
from Quicken; verify imported history against Quicken's own reports;
run Kansha in parallel with Quicken until results agree.

### 16. Technology Stack

#### 16.1 Decided stack [S]

| Layer                                  | Technology                                                                                                                                                   |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| UI                                     | Svelte 5 components (HTML, CSS, TypeScript)                                                                                                                  |
| Frontend build                         | Vite (plain Svelte; SvelteKit not used)                                                                                                                      |
| Desktop framework                      | Tauri v2                                                                                                                                                     |
| Application services and domain engine | Rust (`kansha-core` crate)                                                                                                                                   |
| Numeric                                | Integer minor units; `rust_decimal` for intermediate math                                                                                                    |
| Database                               | SQLite via `rusqlite` with `bundled-sqlcipher-vendored-openssl` (SQLCipher with its own OpenSSL; no system crypto library needed; encryption per D-20/D-110) |
| Testing                                | `cargo test`, `proptest`, `insta`, Vitest, Svelte Testing Library                                                                                            |
| Source control / CI                    | Git + GitHub; GitHub Actions (`.github/workflows/ci.yml`, Ubuntu and Windows, every push; back on since 2026-11-02)                                          |

#### 16.2 Decision record

**DR-01 — Accounting engine in Rust (D-30, decided 2026-09-23).**  All
financial logic (ledger, postings, lots, cost basis, recurrence,
reconciliation, reports, integrity checks) lives in Rust. TypeScript
owns presentation only: UI state, forms, display formatting, and
charts.  Rationale:

- Exact arithmetic is enforced by types (integer cents, scaled
  quantities) rather than by discipline in a language whose default
  number type is binary floating point.
- Validation and persistence share one transactional boundary; a
  multi-record change is validated and committed atomically in one
  place, so a UI bug cannot write inconsistent data.
- The engine is testable with `cargo test` independent of the UI.
- Cost accepted: a larger IPC command surface, mitigated by generated
  TypeScript types (D-120).

**DR-02 — Svelte 5 + Vite for the UI (D-35, decided 2026-09-23).**
Rationale:

- The UI is form- and grid-heavy (register, split editor, calendar,
  tabbed account views, modals, reports); a framework avoids large
  amounts of hand-written DOM update code.
- Svelte compiles to small, fast output with minimal boilerplate, and
  Stan already uses it (Photyx), so there is no learning cost.
- Plain Svelte + Vite rather than SvelteKit: SvelteKit's routing and
  server features target web apps and add configuration without
  benefit in a desktop app. Navigation is handled by a simple view
  store.
- The register grid is custom-built; off-the-shelf grids don't fit
  Quicken-style keyboard entry and split expansion.
- Alternatives considered: React (largest ecosystem; more verbose,
  more re-render tuning needed), Vue (reasonable middle ground), Solid
  (small ecosystem), plain TypeScript (most code to maintain).
- Frontend state uses Svelte 5 runes in `.svelte.ts` modules; no
  external state-management library.

**DR-03 — Rust→TypeScript type generation: `tauri-specta` (D-120,
decided 2026-09-24).**  `tauri-specta` + `specta` +
`specta-typescript`, pinned to exact versions that belong together:
`2.0.0`, `2.0.0` and `0.1.0`, the first stable ones (0.7.234; before
that release candidates, from `rc.25`).
`tauri-specta`'s last version compatible with Tauri v1 pulls in a
conflicting `gtk-sys`, so it cannot be used with Tauri v2 at all.
Verified in Phase 0: a command registered through
`tauri_specta::Builder` compiles against Tauri v2 and generates a
matching `commands.appVersion()` wrapper in `src/lib/types/bindings.ts`
(including its doc comment) on every debug build.  Rationale:

- Generates exactly the shape §17.3 calls for: a typed `commands`
  object, so a mistyped command name or a mismatched argument type is
  a compile error in the frontend, not a runtime IPC failure.
- One source of truth: the command list passed to
  `tauri_specta::Builder` is also what Tauri registers as its invoke
  handler, so the two can't drift apart.
- `ts-rs` (the alternative) only derives per-struct TypeScript types;
  it does not generate command wrappers, so `src/lib/api/` would still
  be hand-written and could still drift from the Rust signatures.
- The versions are pinned exactly rather than with a caret range: they
  must belong together, and a new one can change the generated types, as
  release candidates did. Bumping them is a deliberate, tested change,
  not an automatic `cargo update`.
- Set in `specta_builder()`, because the defaults differ: commands
  return their error as a value (`ErrorHandlingMode::Result`), and one
  TypeScript type stands for each Rust type in both directions
  (`disable_serde_phases`).
- An `Option` field is required in TypeScript (`x: T | null`), though
  `specta` 2.0 makes it optional by default: Kansha always sends the
  key, and one the frontend forgets must be a type error, not a silent
  `None`. Only `serde(default)` or `skip_serializing_if` makes a field
  optional. `src-tauri/src/bindings.rs` sees to it (0.7.196).
- `bindings.ts` is generated but checked into the repository (§17.3,
  CONVENTIONS.md) so frontend-only tooling (`svelte-check`, `vite
  build`, CI's frontend job) doesn't need the Rust toolchain. It's
  regenerated with `just bindings` whenever a command signature
  changes.

#### 16.3 Remaining recommendations [R]

**R3 — Database access and encryption.**

- `rusqlite` with `bundled-sqlcipher` for one consistent
  SQLite/SQLCipher version on all platforms. An unkeyed database under
  this build behaves as plain SQLite, so encryption can be turned on
  later without changing libraries (see D-110).
- Numbered, forward-only SQL migrations with a `schema_version` table,
  run by the core crate.
- External browsing via DB Browser for SQLite (SQLCipher-enabled
  build), read-only.

**R4 — Supporting libraries (candidates).**

- Decimal math: `rust_decimal`. Errors: `thiserror`. Serialization:
  `serde`.
- Dates: `jiff` date-only types in Rust, used only in `date.rs`; ISO
  `YYYY-MM-DD` strings in TypeScript. The JavaScript `Date` object is not
  used for financial dates.
- Charts: hand-drawn SVG, no library (D-140, decided Phase 7).
- PDF export: the webview prints the page; no PDF crate. On Linux,
  WebKitGTK's print operation with the page setup set in code
  (`webkit2gtk` and `gtk` crates, the versions Tauri already uses),
  RPT-050. On Windows, WebView2's PrintToPdf (`webview2-com =0.39.1`,
  `windows-core =0.62.2`, the versions wry already uses); its COM
  calls are the one allowed `unsafe` (CONVENTIONS §3).
- Encryption of backups and the key file: `age` crate (X25519
  recipients, scrypt-locked private key). Backup files: `zip` crate.
  No OS keyring (SECU-010). The database key comes from `getrandom`;
  the snapshot is gzipped with `flate2`. Import files are hashed with
  `sha2` (MIG-170). All pinned exactly: `age =0.13.0`, `zip =9.10.1`,
  `getrandom =0.4.4`, `flate2 =1.2.0`, `sha2 =0.11.3`.
- Folder and file pickers (backup folder, restore, import):
  `tauri-plugin-dialog`, called from Rust only, so the webview gets
  no dialog permission.
- Price download (PRC-040): `ureq` (blocking HTTPS with `rustls`),
  pinned `=3.6.1`, in `src-tauri` only. The reply is
  read in `kansha-core` with `serde_json`'s `raw_value` feature, so
  numbers keep their written text and never pass through a float.
- Testing: see Section 20.

**R5 — Tauri security configuration.**  Tauri v2 capabilities expose
only Kansha's own commands to the frontend; no remote content. The
webview has no network permission: price download (PRC-040) runs in
Rust, and only when enabled (SECU-070). The window's own file
drag-and-drop is off (`dragDropEnabled: false`) so a dropped file
reaches the page (PRC-030).

#### 16.4 Software held below its newest version

Everything else is at its latest stable release (0.7.237). `just
outdated` lists what has a newer one. The minimum Rust version is
1.100, which the `specta` set needs. Node is 26, the newest long-term
version (0.7.237); only building and testing use it.

| Held | Newest | Reason |
|---|---|---|
| `windows-core` 0.62.2 | 0.101.0 | Must be the version `webview2-com` 0.39.1 and `wry` use |
| X25519 keys in `age` 0.13 | | Kept, though `age` marks them deprecated: the key file and every backup made so far use them |

`cargo audit` finds no vulnerability. It reports four crates as no
longer maintained, with no fixed version, all used by other crates:
`basic-toml`, `zbus_names`, `zvariant` and `zvariant_derive`.

### 17. Architecture

#### 17.1 Layers

```
┌───────────────────────────────────────────────┐
│ UI (Svelte 5 + TypeScript)                    │
│  Views, forms, register grid, calendar,       │
│  charts, formatting, UI state                 │
└───────────────────────┬───────────────────────┘
                        │ Typed Tauri commands (IPC)
┌───────────────────────▼───────────────────────┐
│ Application services (Rust)                   │
│  Command handlers, validation, orchestration  │
├───────────────────────────────────────────────┤
│ Domain engine (Rust)                          │
│  Ledger · Lots/cost basis · Scheduler ·       │
│  Reconciliation · Reports · Import            │
├───────────────────────────────────────────────┤
│ Persistence (Rust)                            │
│  Repositories, migrations, backup, audit log  │
└───────────────────────┬───────────────────────┘
                        │
                 ┌──────▼──────┐
                 │ SQLCipher DB │
                 └─────────────┘
```

#### 17.2 Modules [R]

| Module                     | Responsibilities                                                                           | Depends on                             |
| -------------------------- | ------------------------------------------------------------------------------------------ | -------------------------------------- |
| `accounts`                 | Account CRUD, types, attributes, lifecycle                                                 | persistence                            |
| `ledger`                   | Transactions, postings, splits, transfers, voids, balances, search                         | accounts, categories                   |
| `categories`               | Categories, payees, tags, memorized payees, tax lines                                      | persistence                            |
| `schedule`                 | Scheduled transactions, recurrence rules, occurrence generation                            | ledger                                 |
| `reconcile`                | Reconciliation sessions and history                                                        | ledger                                 |
| `securities`               | Security master, prices, price list import, price download                                 | persistence                            |
| `invest`                   | Investment transactions, lots, cost basis, positions, returns, lot seeding                 | ledger, securities                     |
| `reports`                  | Report definitions, queries, saved reports, Insights card figures                          | ledger, invest                         |
| `import`                   | Staging, QIF parser, mapping, commit, rollback, archive (Phase 9); later OFX/CSV (MIG-200) | ledger, invest, categories, securities |
| `integrity`                | Invariant checks                                                                           | all read-only                          |
| `audit`                    | Append-only change log, per-field history                                                  | persistence                            |
| `undo`                     | Undo of the last register change (UI-060)                                                  | ledger, invest                         |
| `backup`                   | Snapshot, retention, verify, restore, timed backup                                         | persistence                            |
| `book`, `security`         | Book files, setup, unlock; key file, passphrase, database key                              | persistence, backup                    |
| `settings`, `local_config` | Book settings; per-computer settings                                                       | persistence                            |

Rule: modules interact only through their public APIs; only
`persistence` issues SQL against another module's tables.

#### 17.3 Frontend structure [R]

- `src/lib/api/` — typed wrappers around Tauri commands; the only
  place `invoke` is called. Makes IPC mockable in tests.
- `src/lib/types/` — types generated from Rust (D-120: `tauri-specta`,
  DR-03); not hand-edited. `bindings.ts` is committed and regenerated
  with `just bindings`.
- `src/lib/format/` — the only place money, quantities, and dates are
  formatted or parsed for display. Amounts arrive from Rust as
  integers or decimal strings and are never converted through floating
  point.
- `src/lib/state/` — Svelte 5 rune-based state modules (current view,
  open windows, settings).
- `src/lib/components/` — reusable components (register grid, split
  editor, money input, date input, modal, account picker).
- `src/views/` — top-level views (Insights, Account, Accounts,
  Investments, Scheduled, Calendar, Reconcile, Manage, Search, the
  start screen). Reports open in windows
  (`src/lib/components/reports/`); Settings is a dialog.

#### 17.4 Repository layout [R]

```
kansha/
├── devdocs/
│   ├── kansha-spec.md
│   ├── CONVENTIONS.md
│   └── phase-notes/
├── Cargo.toml                 # workspace (kansha-core, src-tauri)
├── crates/
│   └── kansha-core/           # no Tauri dependency
│       ├── src/
│       │   ├── lib.rs
│       │   ├── money.rs       # Money, Quantity, Price newtypes
│       │   ├── date.rs        # date type, Clock trait
│       │   ├── error.rs
│       │   ├── persistence/   # Db, migrate, audit, repositories, migrations/*.sql
│       │   ├── accounts/  ledger/  categories/  schedule/
│       │   ├── reconcile/  securities/  invest/
│       │   ├── reports/  integrity/  audit/  backup/  settings/  import/
│       │   ├── undo.rs        # undo of the last register change (UI-060)
│       │   ├── book.rs        # book files: setup, unlock, restore install
│       │   ├── security.rs    # key file, passphrase, database key
│       │   └── local_config.rs # per-computer config file (SET-070)
│       └── tests/
│           ├── scenarios.rs   # scenario runner
│           ├── properties.rs  # proptest invariants
│           └── integration/   # main.rs + fixture, migrations, schema, repositories
├── tests/
│   └── scenarios/             # TOML scenario files by area
│       └── harness/  ledger/  schedule/  reconcile/  invest/
├── src-tauri/                 # Tauri shell: command handlers + specta builder only
│   ├── src/lib.rs             # run(), specta_builder()
│   ├── src/commands/          # #[tauri::command] handlers, one file per area
│   ├── capabilities/
│   └── icons/
├── src/                       # Svelte frontend (see 17.3)
├── package.json
├── vite.config.ts
├── justfile                   # `just test`, `just dev`, `just check`, `just bindings`
└── .github/workflows/ci.yml   # Ubuntu and Windows, every push (TEST-140)
```

### 18. Data Model

The schema is defined in SQL, not in this document:
`crates/kansha-core/src/persistence/migrations/0001_init.sql` (plus
any later migrations). Comments in that file explain every table,
column, and constraint. Migrations are forward-only and never edited
once released.

Modeling choices that affect other sections:

- **`txn`**, not `transaction` (SQL keyword).
- **Every table is STRICT.** Money is INTEGER cents; quantity, price,
  and interest rate are INTEGER × 10^6. Dates are TEXT checked with `x
  IS date(x)`. Timestamps are UTC TEXT from the injected `Clock`.
- **Posting sign:** + increases an asset or records an expense; −
  increases a liability or records income. Postings of a transaction
  sum to zero (view `unbalanced_txn`).
- **Register entry view (Phase 2):** the engine stores postings; the
  register reads and writes a transaction as an *entry* seen from one
  account: that account's posting (`amount`) plus lines for the other
  side (categories and transfer accounts). Lines usually carry the
  same sign as `amount`; a line may carry the opposite sign (a
  paycheck deduction), typed in the split panel with a leading `-`.
  Lines must add up to `amount` (TXN-020); the engine computes the
  unassigned remainder. A split may total zero (no Payment or
  Deposit typed; its plain lines are then deposits). A non-zero
  entry needs at least one line (no uncategorized postings).
  Transaction-level tags (TAG-010) are stored on the viewing
  account's posting.
- **Void (TXN-040):** the transaction and its postings stay; every
  amount becomes zero and status is `void`. Original amounts live in
  the audit entry. A void can be deleted but not edited. Un-void is
  not offered and will not be (Stan, 2026-09-29): re-enter the
  transaction instead. Undo (UI-060) right after voiding puts it back,
  as it does any last register change.
- **Reconciled edits (TXN-050):** edit, void, delete, or un-reconcile
  of a transaction with a reconciled posting requires explicit
  confirmation. Only reconciliation (or an import, MIG-090) sets
  `reconciled`; an edit keeps an existing reconciled posting's
  reconciliation link.
- **Closed accounts (ACCT-210):** closing requires no transactions
  after the closing date and a zero balance or confirmation. The
  linked cash account of an open investment account cannot be closed,
  confirmed or not (0.4.1), nor can an account with a reconciliation
  in progress (0.5.1). A closed account takes no new, edited,
  voided, deleted, or re-cleared transactions until reopened.
- **IPC conventions (Phase 3a):** types that cross IPC derive
  `specta::Type` behind kansha-core's `specta` feature (enabled only
  by src-tauri). Money, quantities, prices, rates, dates, and
  timestamps are canonical strings; enums are snake_case strings;
  tagged unions carry `kind` (`{kind:"category", id}`). IDs and
  counters are i64 in Rust and `number` in TypeScript
  (`dangerously_cast_bigints_to_number`; safe because nothing near
  2^53 is an i64 on the wire and money is never an integer on the
  wire). Commands return `Result<T, IpcError>`; `IpcError.kind` is
  `confirmation_required` when the UI must ask the user and repeat
  with `confirmed = true`. `bindings.ts` is checked by a test
  (`bindings_are_up_to_date`) and regenerated with `just bindings`.
- **Register query (REG-040):** one SQL query numbers every posting of
  the account with a running balance in date order, then filters,
  sorts, and pages, so the balance never depends on filters or
  sort. Category filter includes subcategories and any split line.
- **Payee completion (PAY-020, REG-120):** `payee_search` matches the
  prefix ignoring case, skips payees no transaction, schedule, or loan
  uses, and, with the setting, keeps payees used or added since the
  cutoff or with a schedule or loan (0.7.133). Nothing is memorized
  (0.7.131). New payee names are created in the same transaction as
  the entry.
- **Audit view (AUD-020):** the `audit` module turns before/after JSON
  into per-field changes for display.
- **Merges in transaction history (AUD-020, AUD-030):** merging a
  category, payee, or tag also records a `merge` entry on every
  transaction it changed, with that transaction's before and after, in
  the same database transaction. The merged record keeps its own
  `merge` entry.
- **Investment accounts** take no postings through the general ledger
  API; their transactions come from the investments engine (Phase 6).
- **Investment holdings in the ledger:** a posting to an investment
  account with `security_id` carries that holding's cost basis; one
  without is the account's cash. So a buy, sell, or reinvestment
  balances like any other transaction.
- **Equity** category kind, system-only, for opening
  balances. Built-in categories (CAT-060, RCN-040) are seeded by
  migration 0001 and identified by `system_key`.
- **Lots** store immutable acquisition facts. Open quantity and basis
  are derived from `lot_disposal` (sales, transfers out, removals) and
  `lot_adjustment` (splits, return of capital). A partial sale is a
  disposal, not a physical lot split.
- **Schedules** store a template (`schedule` + `schedule_line`) and a
  recurrence rule. Occurrences are stored only once acted on (entered,
  skipped, or edited individually).
- **Schedule rules (Phase 4a):** the recurrence engine generates
  *nominal* dates from the rule alone; the weekend rule (REC-050)
  shifts the due date but the nominal date identifies the
  occurrence. `schedule.next_due` holds the next nominal
  date. Occurrences are handled in order: only `next_due` can be
  entered or skipped. Entering and skipping both use up one of "#
  left" (REC-030). Editing a schedule is "this and all future"
  (REC-120): entered and skipped history stays, the series continues
  after the last occurrence acted on, and pending one-time overrides
  are dropped. "This occurrence only" is a pending
  `schedule_occurrence` row with `override_date` and/or
  `override_amount` (amount on single-line schedules only). Estimated
  amounts need confirmation on entry and are never auto-entered
  (REC-060). `schedule.average_of` (migration 0017) is the number of
  payments an estimated amount averages (REC-065); NULL keeps the
  amount as typed. Migration 0018 made each estimated, one-line,
  Remind schedule average its last 3 payments, its amount set to that
  average. Auto-enter (REC-070) enters every due occurrence, missed
  ones included, with origin `scheduler`, and flags each for review
  (`needs_review`, migration 0002) until dismissed. A schedule with
  entered or skipped occurrences is soft-deleted (`status = deleted`)
  so REC-160 links survive; an unused one is removed. The projected
  balance (CAL-050) counts pending occurrences on their due dates,
  overdue ones on today.
- **Reconciliation rules (Phase 5):** a session's check marks are the
  postings' own `cleared` status, so save and resume (RCN-050) need
  nothing beyond the `reconciliation` row. Checking an item marks its
  posting `cleared`; Finish turns every cleared posting dated on or
  before the statement into `reconciled`, linked to the session, and
  needs a zero difference: `statement balance − (Σ reconciled
  postings + Σ checked postings ≤ statement date)`. Reconciliation
  takes and shows every amount in statement sign, as the statement
  prints it: for a credit card (any liability) the balance owed is
  positive, a charge positive, a payment negative. The engine converts
  at its boundary; storage and the register stay in ledger sign. Items
  dated after the statement are never listed or reconciled, even if
  marked cleared in the register. One session in progress per account;
  a new statement date may not precede the last finished
  one. Checking, savings, cash, money market, and credit card accounts
  reconcile (RCN-010), and (Phase 6) investment accounts that keep
  their own cash. The opening balance is the last finished statement's
  ending balance (Σ reconciled postings if none). If reconciled
  postings no longer add up to it, the session still runs and the
  change list (RCN-030) comes from the audit log: transactions whose
  reconciled amount on the account differs from what it was when the
  last statement finished (an edit that leaves the amount alone is not
  listed). Interest earned and a service charge (RCN-020) are created
  with the session as cleared transactions with source `reconcile`; on
  a liability, interest is a charge. A Balance Adjustment (RCN-040) is
  one cleared transaction for the current difference, dated the
  statement date, in the built-in Balance Adjustment category, created
  only with confirmation. Abandoning keeps the session as history and
  leaves check marks as `cleared`. Finish writes one audit entry on
  the reconciliation, not one per transaction. Integrity check
  `reconciled_balance_mismatch` (INT-030) flags an account whose
  reconciled postings differ from its latest finished statement. No
  schema change.
- **Investment rules (Phase 6):** postings per action: buy (cash
  −cost, holding +cost), sell (cash +net proceeds, holding −basis of
  the lots taken, Realized Gain/Loss −gain), income (cash +, built-in
  income category −), reinvest (holding +, income category −), return
  of capital (cash +, holding −basis reduced, Realized Gain/Loss
  −excess), split (one zero holding posting), share transfer (holding
  − here, + there), shares added or removed (holding ± basis against
  Opening Balance; shares given away, INV-060: holding −basis,
  recipient +shares × price, Opening Balance the difference, kept
  even at zero), Roth conversion (INV-070; in cash: IRA cash −(value
  + tax withheld), Roth IRA cash +value; in kind: IRA holding −basis,
    Roth IRA holding +value, Opening Balance the difference when not
    zero, IRA cash −tax withheld; Tax Withheld +federal, +state), cash
    in or out (cash ± against an account or
    category), fee, withholding, and misc (cash ± against the built-in
    or a chosen category). With linked cash (INV-300) every cash posting
    goes to the linked account; cash in and out are refused; cash
    handling cannot change once the account has investment
    transactions. Amounts are entered positive and the action gives the
    sign. Buy amount = shares × price + commission (in the basis); sell
    = shares × price − commission; half-even to cents. Lot selection:
    the sale's own method, else the security's default, else the
    account's. FIFO orders by acquisition date, then entry order (that
    of the transaction which made the lot, kept when it is changed);
    transferred lots keep their original date. Specific identification
    names lots and shares. Average cost, HIFO, and minimum tax follow
    LOT-110 and LOT-115. Part of a lot takes basis in proportion,
    rounded half-even; a lot's last shares take the rest. Sale proceeds
    divide among lots by shares, remainder cents to the largest
    fractions (ties to the earlier lot). Long-term once the sale is
    after the acquisition's anniversary (29 Feb: after 28 Feb; bought
    on a month's last day, that month's last day a year later, so
    28 Feb 2023 is long-term from 1 Mar 2024, 0.7.202). A split
    rounds the position's new share count once, then divides it among
    the lots by shares; a split that would leave a lot with no shares is
    refused. Return of capital divides by shares; a lot's basis stops at
    zero and the excess is a realized gain with no lot record and no
    holding period. Only lots created by a transaction dated on or
    before the event count; when an event is edited, a lot created later
    the same day (by entry order) does not (0.4.2). **Date order:** a holding's disposals and
    adjustments form a history in (date, entry) order. A return of
    capital wholly above basis and a true-up that only opens lots are
    part of it, though they change no lot (0.7.200). A new
    transaction that affects a holding's lots must come after every such
    event already recorded for it. Changing or deleting one takes out
    its holdings' later events, makes the change, and puts them back in
    (date, entry) order, each choosing its lots again by its own method,
    as a true-up does (0.7.6; before, only while nothing followed it).
    A later share transfer, true-up, or Roth conversion in kind (lots
    made in another holding) is refused, and so is a change after which
    a later event cannot be put back (its chosen lot gone, too few
    shares); nothing changes then. Memo and settlement date can always
    change. Investment transactions are deleted, never voided. A
    reconciled cash posting keeps its status through an edit that leaves
    it in the same account (with confirmation). In an account that holds
    money market funds as cash, they cannot be bought, sold, or moved as
    securities; one with no price is worth $1.00. Market value uses the
    latest price on or before the date; a price older than the
    stale-price setting (SET-040, default 7 days) is stale. The account
    list shows an investment account's cash plus market value, a holding
    with no price at cost. Closing an investment account with cash or
    open positions needs confirmation. An investment account that keeps its own cash
    reconciles that cash (RCN-010); holdings are never listed; statement
    interest and fees become investment transactions (Interest, Fee, or
    misc income or expense for other categories). Lot seeding (MIG-120)
    is one import batch: each CSV row becomes a Shares added transaction
    on the seeding date whose lot keeps its original acquisition
    date. A lot true-up (MIG-115, 0.7) is an exception to date order:
    it may come before later disposals of its holding, which are taken
    out and planned again after it. Integrity checks (INT-030): `lot_overdrawn`,
    `share_balance_mismatch`, `lot_basis_mismatch`,
    `lot_quantity_mismatch`, `return_of_capital_gain` (a return of
    capital that is all gain though its shares had basis then,
    0.7.200). The audit entry of an investment
    transaction holds the whole transaction with its lot records. No
    schema change.
- **Report rules (Phase 7):** every report is built in Rust as one
  shape: columns and a tree of rows whose groups carry their totals;
  the table, CSV, and printing read it. Report sign: income and money
  coming in positive, spending negative (a category or transfer amount
  is minus its posting). Void transactions and equity (opening
  balance) postings are left out. A category line belongs to the
  account a banking entry was written in, and is left out when the
  account filter excludes it (0.4.4). For an investment transaction it
  belongs to the investment account, else (linked-cash income and
  fees) the account its cash went to, whichever the filter includes;
  a linked-cash trade's lines stay with the investment account. A
  linked-cash buy, sale, or return of capital is a transfer between
  the cash account and the investment account (0.4.4). Transfers are
  listed once from each included side. Tax Schedule and Tax Summary take only
  transactions of taxable accounts; a transfer counts when the account
  it moves money out of (or into) has a tax line for that
  direction. Capital Gains with no account filter shows taxable
  accounts. Net worth values investment accounts at market value
  (latest price on or before each date, cost when none); its columns
  are the day before the range, each period end, and the last
  date. Without cents, amounts round half-even to dollars after
  totaling. Saved reports store their settings as JSON; settings added
  later default when an older one loads. Migration 0003 adds
  `tax_line`, `category.tax_line_id`, `account.tax_line_out_id` and
  `tax_line_in_id`, and maps the built-in interest, dividend, and
  capital gain distribution categories.
- **Undo (UI-060, 0.4):** around each register change the engine
  takes every row the transaction owns (header, postings and their
  tags, and for an investment transaction its detail row and the lots,
  disposals, and adjustments it made) before and after. Undo writes
  the "before" rows back with their IDs (the header is updated in
  place, so a schedule occurrence's link holds) and records a `create`,
  `update`, or `delete` audit entry with origin `ui`. It runs only
  while the newest audit entry is still the change's own and the rows
  are still as the change left them; otherwise it is refused. No undo
  is offered when the change wrote `txn` audit entries for any
  transaction other than its own (0.7.103). The undo lives in the
  running app, not the book. No schema change.
- **Prices (0.4):** the price list import (PRC-030) and price
  download (PRC-040) store prices with source `csv` and `download`. A
  download's date is the provider's market time in the exchange's time
  zone; its price is rounded half-even to 6 decimals from the reply's
  text.
- **Import rules (Phase 9, MIG):** an import stages its batch and
  writes everything in one transaction with origin `import`, each
  record in its own savepoint, all through the engine (so imported data
  obeys the rules typed data does); a failure leaves nothing, not even
  the batch. Transactions are written in date order, file order within
  a day. Transfers: a transfer to the account itself (Quicken's opening
  balance) or to an account left out posts to Opening Balance. A
  transfer seen from both sides (same date, opposite amounts, each
  naming the other; or several split lines to one account against one
  entry for their sum) is imported once: the side with more lines keeps
  it, else the first in the file; an investment record always keeps it
  (only the investments engine posts to an investment account). The
  dropped side's cleared status goes onto the kept transaction's
  posting. A banking transfer into an investment account with no
  record on that side becomes a Cash in or Cash out there. Cash moved
  between two investment accounts has no one-transaction form: each
  side posts against Opening Balance, with a note. Two lines of one
  entry to the same account merge. Investment actions: `Buy`, `Sell`,
  `Div`, `IntInc`, `CGLong`/`CGMid` (long), `CGShort`, `ReinvDiv`,
  `ReinvLg`/`ReinvMd`, `ReinvSh`, `ShrsIn` (Shares added, basis `T` or
  shares × price, dated the trade date), `ShrsOut`, `StkSplit` (`Q` new
  shares per 10 old), `RtrnCap`, `MiscInc`/`MiscExp` (their `L`
  category, else the built-in one), `MargInt` (misc expense), `XIn`,
  `XOut`, `ContribX`, `WithdrwX`, `Cash` (Cash in/out against its `L`,
  else misc income/expense); an `X` action adds its transfer as a Cash
  in before it (buys, expenses) or a Cash out after it (sales, income),
  for `$` (else `T`); `ReinvInt` is Interest then Buy; income with no
  security is misc income in the action's built-in category, except
  `Div`, which stays a dividend paid by the cash (0.7.8);
  `Reminder` is skipped with a note; anything else cannot be imported.
  The payee of an investment record goes into its memo. New
  investment accounts hold cash themselves and treat money market funds
  as securities. Rollback deletes the batch's transactions newest first
  (refused while any of its postings was reconciled in Kansha, or when
  later entries stand in the way), then each account, category, payee,
  tag, and security it created that nothing uses now, and marks the
  batch `rolled_back`. No schema change.
- **Audit log** is append-only, enforced by triggers.
- **Account type** is fixed at creation, except between Checking and
  Savings (ACCT-010).

### 19. Numeric Precision and Rounding [R]

- **Money:** stored as 64-bit integers in cents.
- **Quantities (shares):** stored as scaled integers with 6 decimal
  places (covers mutual fund fractional shares; to be confirmed
  against brokerage precision, D-70).
- **Prices:** scaled integers with 6 decimal places.
- **Computation:** `rust_decimal` for intermediate calculations;
  rounding to cents only at defined points (posting creation, basis
  allocation), using round-half-even unless a specific rule requires
  otherwise.
- **Allocation:** when dividing an amount (basis across lots, return
  of capital), allocate remainders deterministically so parts sum
  exactly to the whole.
- **IPC:** amounts cross to TypeScript as integers or strings, never
  as floating-point numbers.

### 20. Testing Framework and Verification (TEST)

A repeatable, automated test framework is a built-in part of Kansha,
not an add-on. The engine's tests define what "correct" means.

#### 20.1 Requirements

- **TEST-010** [1.0][S] The full automated test suite runs with a
  single command (`just test`), is deterministic, requires no network,
  and does not depend on the current date.
- **TEST-020** [1.0][S] **Clock injection:** the engine never reads
  system time directly; "today" (a date) and "now" (a UTC timestamp,
  for `created_at` and audit entries only) are supplied through a
  `Clock` interface. Tests use a fixed clock.
- **TEST-030** [1.0][S] **Unit tests** for pure logic (recurrence date
  generation, lot allocation, rounding, money arithmetic) live
  alongside the code in each Rust module.
- **TEST-040** [1.0][S] **Integration tests** run against a fresh
  in-memory database with all migrations applied, created by a shared
  fixture helper, so every test starts from a known state.
- **TEST-050** [1.0][S] **Scenario tests:** engine behavior is
  specified in human-readable TOML scenario files under
  `tests/scenarios/<area>/`. A single runner discovers and executes
  every file. Each scenario declares an ID, description, the
  requirement IDs it covers, an as-of date, setup (accounts,
  categories, securities, schedules), a sequence of actions, and
  expected results (balances, lots, realized gains, occurrences,
  report totals). Failures report the scenario file, the step, and the
  mismatched field with expected vs. actual values.
- **TEST-060** [1.0][S] Stan can add or modify scenarios without
  writing Rust.
- **TEST-070** [1.0][S] **Traceability:** every engine requirement in
  the TXN, INT, REC, RCN, INV, LOT, POS, and RPT areas is covered by
  at least one scenario or test that claims its ID: in the scenario's
  `requirements`, or in a comment line `covers: ID, ID` above the test.
  A mention elsewhere does not count (0.7.218). `just trace` lists
  requirement IDs with no covering test, refuses IDs this spec does not
  define, and lists the areas it does not check.
- **TEST-080** [1.0][S] **Property-based tests** (`proptest`) generate
  random transaction sequences and verify the invariants of INT-030
  (postings sum to zero; shares equal open lots; basis conserved
  through splits, transfers, and return of capital; recurrence never
  skips or duplicates occurrences). Older entries are also changed,
  deleted, and put in between: each change keeps the invariants or is
  refused with nothing changed (0.7.218). Failing seeds are committed as
  regression cases.
- **TEST-090** [1.0][S] **Snapshot tests** (`insta`) record report
  output for fixed datasets; any change fails until explicitly
  reviewed and accepted.
- **TEST-100** [1.0][S] **Migration tests:** each schema migration is
  tested by applying it to a database at the previous version
  containing sample data and verifying data integrity afterward. A
  test fails when a migration has none (0.7.218). A migration is frozen
  once it is committed, or once a build with it was handed over to try;
  a test holds the fingerprint of each and fails when one was edited or
  removed, or is not listed (0.7.221).
- **TEST-105** [1.0][S] **Import tests** use sample QIF files
  (synthetic plus sanitized excerpts of Stan's exports) covering the
  pitfalls in MIG-160.
- **TEST-110** [1.0][S] **Test data builders** (a fluent Rust API for
  creating accounts, transactions, lots; `kansha_core::testkit::Book`,
  Phase 2) and a **synthetic dataset generator** producing a
  realistic, multi-year household dataset from a fixed seed, used for
  prototype use, report snapshots, and performance checks (NFR-040).
- **TEST-120** [1.0][S] **Frontend tests** (Vitest + Svelte Testing
  Library, with Tauri IPC mocked) cover money/date input parsing and
  formatting, register keyboard behavior, and split-remainder
  validation. UI tests are deliberately lighter than engine tests.
- **TEST-130** [1.0][S] **Regression rule:** every engine bug fix
  includes a test or scenario that fails before the fix and passes
  after.
- **TEST-140** [1.0][S] **CI:** GitHub Actions runs `cargo fmt
  --check`, `cargo clippy -D warnings`, the Rust suite,
  `svelte-check`, and the frontend suite on Ubuntu and Windows for
  every push.
- **TEST-150** [1.0][S] Coverage is measured (`cargo-llvm-cov`) and
  reported; no hard threshold during the prototype.
- **TEST-160** [Later][R] End-to-end automation of the real
  application window (e.g., WebdriverIO with `tauri-driver`; note
  `tauri-driver` does not support macOS). Narrowed to smoke runs on
  the packaged build, Linux and Windows, before each release: open a
  book, enter a transaction, run a report, back up (0.7.121). Not in
  1.0.0 (#61).

#### 20.2 Scenario file format

All amounts, quantities, and prices are written as strings to avoid
TOML floating-point parsing. The format — setup, actions, and
expectations per area — is defined in `tests/scenarios/README.md`.
The examples below show its shape only; they predate it, and some
field names differ (`tests/scenarios/*/` has working files).

```toml
id = "LOT-FIFO-001"
description = "FIFO sale spanning two lots; long-term gain"
requirements = ["LOT-020", "LOT-040", "LOT-100"]
as_of = "2026-06-30"

[[accounts]]
name = "Brokerage"
type = "brokerage"

[[securities]]
ticker = "VTI"
type = "etf"

[[actions]]
date = "2024-01-02"
type = "transfer_cash_in"
account = "Brokerage"
amount = "50000.00"

[[actions]]
date = "2024-01-10"
type = "buy"
account = "Brokerage"
security = "VTI"
quantity = "100"
price = "200.00"
commission = "0.00"

[[actions]]
date = "2024-06-10"
type = "buy"
account = "Brokerage"
security = "VTI"
quantity = "50"
price = "220.00"
commission = "0.00"

[[actions]]
date = "2026-03-15"
type = "sell"
account = "Brokerage"
security = "VTI"
quantity = "75"
price = "250.00"
commission = "0.00"
method = "fifo"

[[expect.lots]]
account = "Brokerage"
security = "VTI"
acquired = "2024-01-10"
quantity = "25"
basis = "5000.00"

[[expect.lots]]
account = "Brokerage"
security = "VTI"
acquired = "2024-06-10"
quantity = "50"
basis = "11000.00"

[[expect.realized]]
sale_date = "2026-03-15"
acquired = "2024-01-10"
quantity = "75"
proceeds = "18750.00"
basis = "15000.00"
gain = "3750.00"
term = "long"

[expect.cash]
"Brokerage" = "37750.00"
```

A recurrence scenario follows the same pattern:

```toml
id = "REC-MONTHEND-001"
description = "Monthly on the 31st clamps to month end"
requirements = ["REC-020", "REC-040"]
as_of = "2026-01-01"

[[schedules]]
name = "Rent"
start = "2026-01-31"
frequency = { kind = "monthly", day = 31 }
end = { kind = "never" }

[[expect.occurrences]]
schedule = "Rent"
through = "2026-04-30"
dates = ["2026-01-31", "2026-02-28", "2026-03-31", "2026-04-30"]
```

#### 20.3 Verification beyond automated tests

1. **Migration verification** (MIG-100): Kansha balances and category
   totals match Quicken reports exactly.
2. **Parallel run** (D-80): none. Since 2026-10-01 data is entered in
   Kansha only; Quicken is kept as a read-only reference.
3. **Backup/restore drills:** restore a backup to a scratch location
   and run the integrity check.
4. **Stan reviews** the lot, recurrence, and reconciliation scenario
   suites before each phase is closed.

### 21. Versioning, Schema Migration, and Release [R]

- Application follows semantic versioning. Stan's book has been real
  data since 2026-10-01; every release is installed over it.
- 0.90.0 is the release preview. From it to 1.0.0 only fixes and
  documents go in: no new feature, and a schema change only to fix a
  bug. Exception: Move (REG-085), a 1.0.0 need found after 0.90.0,
  goes in as 0.91.0 (Stan, 2026-11-04). Exception: Export CSV…
  on the investment register (INV-080, #65) and Price worked out
  again in the investment entry form (INV-030, #66), oversights found
  checking an IRA against the broker, go in as 0.92.0 (Stan,
  2026-11-06). Exception: spending card rows by tag (CARD-080, #68)
  and adding and fixing from Reconcile (RCN-080, #69) go in with the
  fixes #67 and #70 as 0.93.0 (Stan, 2026-11-14). Exception: no
  label on the register's today line (REG-070), overdue Calendar
  items on a red band (CAL-010), and Reconcile checks without the
  lag (RCN-080) go in as 0.94.0 (Stan, 2026-11-15). Exception: the
  entry sound setting (SET-090) goes in as 0.95.0 (Stan,
  2026-11-16). Exception: issues #71–#77 (Reconcile dates and
  buttons, the Calendar day dialog closing, the split line that
  follows, the first split line category, payee completion replacing
  QuickFill) go in as 0.96.0 (Stan, 2026-12-10). Exception: the
  Vanguard transaction import (MIG-205, #97) goes in before 1.0.0
  (Stan, 2026-12-19). Exception: the File > Import and Export
  submenus (UI-015) go in before 1.0.0 (Stan, 2026-12-21).
  Exception: card downloads into review (MIG-207, #108) go in before
  1.0.0 (Stan, 2026-12-21). Exception: checking and savings downloads
  (MIG-207, #131), the full export (RPT-055), the version check
  (UI-077) and completion in Find/Replace (REG-170) go in before 1.0.0
  (Stan, 2026-12-24). Fixes to how
  releases are built and downloaded also go in at once (Stan,
  2026-11-04).
- Database schema has its own version number; migrations run
  automatically at startup after an automatic backup (BAK-020), and
  are forward-only.
- The app refuses to open a database with a newer schema version than
  it supports.
- This document is versioned in Git alongside the code; significant
  changes are logged in Appendix A.
- Every release follows `devdocs/release-checklist.md`: the checks,
  tests, and steps before a build is installed over the book.
- Release installers are built on GitHub: a commit on `main` marked
  `[release]` (which the workflow tags once everything is built,
  0.7.193), or a pushed `vX.Y.Z` tag, runs
  `.github/workflows/release.yml`, which checks the version files, then builds the `.deb` (Ubuntu 22.04) and the NSIS
  installer (Windows) into a draft release `vX.Y.Z` that Stan
  publishes. AppImage is not built. Installers are not signed.
- Installer names carry no version (`Kansha_amd64.deb`,
  `Kansha_x64-setup.exe`), so the downloads page at astryx.tools
  links to `releases/latest/download/<name>` and always gets the
  newest release. The page shows the latest version, asked of
  GitHub. Releases before 0.91.0 have versioned names only; 0.91.0
  has both.
- The release workflow builds the User's Guide (UI-048), PDF and
  JSON, so its cover shows the release's version; neither is
  committed (#83). It attaches the PDF to the release as
  `kansha-guide.pdf` (0.7.188); astryx.tools serves its guide from the
  latest published release.

---

## Part V — Open Decisions and Placeholders

### Decisions needed

| ID    | Decision                                                                             | Status                     | Recommendation / Outcome                                                                                                                                                                  |
| ----- | ------------------------------------------------------------------------------------ | -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| D-10  | Register: combined signed amount column or separate Payment/Deposit columns          | **Decided** (2026-09-24)   | Separate Payment and Deposit columns (REG-010). No schema impact; postings stay signed.                                                                                                   |
| D-20  | Encryption: SQLCipher vs. disk-level only                                            | **Decided** (2026-09-29)   | SQLCipher with a random key in a key file encrypted to the backup public key; one backup passphrase at startup; public-key encrypted backups; no OS keyring (SECU-010, SECU-020, BAK-060) |
| D-30  | Accounting engine in Rust vs. TypeScript                                             | **Decided**                | Rust (DR-01)                                                                                                                                                                              |
| D-35  | UI framework                                                                         | **Decided**                | Svelte 5 + Vite, no SvelteKit (DR-02)                                                                                                                                                     |
| D-40  | Price download in 1.0, and which provider                                            | **Decided** (2026-09-29)   | In 1.0 behind a provider interface; Yahoo Finance's chart service first (no key), a keyed provider later; latest price only, on demand, off until enabled (PRC-040, SECU-070)             |
| D-50  | Money market funds: security or cash                                                 | **Decided**                | Per-account option (`account.mmf_mode`)                                                                                                                                                   |
| D-60  | Lot selection methods                                                                | **Decided**                | `fifo`, `specific`, `average` (LOT-110, migration 0004), `hifo`, and `min_tax` (LOT-115), all built                                                                                       |
| D-70  | Share/price decimal precision                                                        | **Decided** (2026-10-05)   | 6 decimal places, confirmed by the real import: holdings trued up to the Fidelity and Vanguard cost-basis files match                                                                     |
| D-80  | Parallel-run duration before retiring Quicken                                        | **Decided** (2026-10-05)   | No parallel run: since 2026-10-01 data is entered in Kansha only; Quicken is kept as a read-only reference for a while                                                                    |
| D-90  | Confirm 1.0 report list (Section 12.2)                                               | **Decided** (2026-10-07)   | As listed, except RPT-120 and RPT-200 moved to [Later] (0.7.48); RPT-190 is an Income/Expense option (0.7.49)                                                                             |
| D-100 | Confirm account type list, including 401(k) and Loan/Mortgage                        | **Decided**                | As listed in ACCT-010/020                                                                                                                                                                 |
| D-110 | Encryption during the prototype                                                      | **Decided**                | Unencrypted prototype database (synthetic data only) using the same SQLCipher build; encryption enabled in Phase 8 (decided 2026-09-29)                                                   |
| D-120 | Rust→TypeScript type generation for IPC                                              | **Decided**                | `tauri-specta` + `specta` + `specta-typescript`, pinned to exact versions (DR-03)                                                                                                         |
| D-130 | Prototype data                                                                       | **Decided** (2026-10-05)   | Synthetic data only through the prototype; ended 2026-10-01, when Stan's imported book became his production book                                                                         |
| D-140 | Chart library                                                                        | **Decided** (2026-09-27)   | None: hand-drawn SVG. Rust places values on the axis; the frontend only scales. Series differ by pattern and shape as well as color (red-green colorblind).                               |
| D-150 | CLI one-shot secret file (CLI-030): the backup passphrase, or the database key alone | **Withdrawn** (2026-10-12) | No secret file and no stored key: entry writes to an inbox and needs no key (CLI-030)                                                                                                     |
| D-160 | CLI modes: one-shot, background (tray), or both                                      | **Decided** (2026-10-12)   | One-shot only, writing to the inbox; File > Import > Entries…; no tray mode (CLI-030)                                                                                                       |
| D-170 | CLI grammar: words, order, date forms, defaults, splits                              | **Decided** (2026-10-12)   | `kansha-entries 1`: spending entries with splits and refunds; no transfers or investments (CLI-020)                                                                                       |
| D-180 | Where unverified CLI entries live (CLI-040)                                          | **Decided** (2026-10-12)   | A pending table outside the ledger, not `txn` rows with a flag, so no report or balance can miss a filter                                                                                 |
| D-190 | Fractional powers for loan rates (LOAN-020)                                          | **Decided** (2026-10-13)   | Turn on `rust_decimal`'s `maths` feature (no version change); results tested to the cent against published tables (LOAN-080)                                                              |

### Placeholders

| ID   | Placeholder                                                                                                                                                                                                                                                                          | Needed to resolve                                       |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------- |
| P-01 | ~~Source format for income/expense history (QIF vs. QXF)~~ Settled 0.6: one whole-file QIF (§11.1)                                                                                                                                                                                   | —                                                       |
| P-02 | ~~Quicken reports used as reference for import verification~~ Closed 0.7.29: not needed; the import result and the existing reports were enough (MIG-100)                                                                                                                            | —                                                       |
| P-03 | ~~Source for seeding investment lots~~ Settled 0.6: full QIF history, trued up to the broker's cost-basis CSV (MIG-110, MIG-115)                                                                                                                                                     | Check each brokerage's CSV layout when MIG-115 is built |
| P-04 | ~~Whether Quicken scheduled transactions can be exported~~ Settled 0.7.2: re-entered by hand (MIG-150 closed)                                                                                                                                                                        | —                                                       |
| P-05 | ~~Whether QIF exports from Quicken 2013 include categories, tags, securities, and prices in usable form~~ Settled 0.6: the whole-file export does; per-account ones do not (§11.1)                                                                                                   | —                                                       |
| P-06 | ~~The Standard categories list for a new book (UI-085): names, hierarchy, tax-related flags, tax lines~~ Settled 0.7.52: `crates/kansha-core/data/standard-categories.toml`, 87 categories drafted from Stan's book without personal names, with Quicken's default US list merged in | —                                                       |

---

## Part VI — Prototype Plan

### 22. Purpose and Approach

The prototype validates the requirements and design before 1.0
development, using synthetic data. It implements as many 1.0
requirements as practical, excluding Quicken import (pending
placeholders P-01 to P-05).

**Evolutionary (kept for 1.0):**

- `kansha-core`: schema, migrations, engine, services
- All tests, scenario files, builders, and the dataset generator
- The IPC command API and generated types

**Throwaway-permitted (may be rewritten after review):**

- Svelte views, layouts, and styling

Throwaway code still follows CONVENTIONS.md: it uses `src/lib/api` for
all IPC and never performs money arithmetic.

### 23. Prototype Scope

**Built:** ACCT, CAT, PAY, TAG, TXN, REG, REC, CAL, RCN, SEC, PRC,
INV, LOT, POS, MIG, RPT, CARD, INS, INT, AUD, BAK, SECU, UI, SET,
LOAN, BUD, CLI, NFR, and TEST, as audited on 2026-11-01 (#51).

**Proven on 2026-11-02:** NFR-010 and TEST-140: CI is back on and
the suite passes on Ubuntu and Windows (#52).

[Later] items are out of scope; RPT-120 is withdrawn (0.7.121), and
RPT-200 is built as additions to RPT-205 (0.7.122). The prototype's own record is
`devdocs/phase-notes/prototype-review.md`.

### 24. Phases

Each phase ends with its exit criteria met, `just test` passing on
Kubuntu and Windows, and Stan's review. The schema (spec 0.3) is
delivered as migration 0001 in Phase 1.

| Phase                                        | Content                                                                                                                                                                                                                                                                   | Exit criteria                                                                                                                                   |
| -------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| **0 — Skeleton and test harness**            | Cargo workspace; `kansha-core` crate; Tauri shell; Svelte app shell with view navigation and theme/font-size plumbing; `Money`/`Quantity`/`Price` newtypes; date type and `Clock`; error types; scenario runner with one trivial scenario; `justfile`; CI; decide D-120   | App launches on both platforms; `just test` and CI green; scenario runner reports a deliberately failing scenario clearly                       |
| **1 — Schema and persistence**               | Migrations from spec 0.3 schema; repositories; audit log writer; in-memory test fixture; migration test pattern                                                                                                                                                           | Migration and repository tests pass; schema matches spec                                                                                        |
| **2 — Ledger engine**                        | Accounts, categories, payees, tags, transactions, postings, splits, transfers, voids, derived balances; integrity check v1; test data builders                                                                                                                            | Ledger scenarios and posting/transfer property tests pass                                                                                       |
| **3 — Register UI**                          | Account list/sidebar, account modal, register with keyboard entry, splits, transfers, filters, memorized payees, category, tag, and payee management screens, audit view; synthetic dataset generator                                                                     | Stan enters a month of transactions by keyboard; generator loads a multi-year dataset; register meets NFR-040                                   |
| **4 — Scheduling and calendar**              | Recurrence engine; occurrences; enter/skip/edit-one; due and overdue list; scheduled list; calendar                                                                                                                                                                       | Recurrence suite passes (month-end, leap years, Nth weekday, twice-monthly, weekend shifting, # left, end dates)                                |
| **5 — Reconciliation**                       | Reconcile workflow, save/resume, history, change detection, explicit adjustments                                                                                                                                                                                          | Reconciliation scenarios pass; Stan completes a reconciliation on synthetic data                                                                |
| **6 — Investments**                          | Securities; manual/CSV prices; investment transactions; lots (FIFO, specific ID; later average, HIFO, minimum tax); splits; return of capital; share transfers; positions; the Investments screen (POS-040); lot seeding via CSV (MIG-120 mechanics only, synthetic data) | Lot scenario suite and basis-conservation properties pass; Stan reviews lot scenarios                                                           |
| **7 — Reports and dashboard**                | 1.0 report list; saved reports; drill-down; CSV export; charts; dashboard                                                                                                                                                                                                 | Report snapshot tests pass; drill-down reaches transactions for every figure                                                                    |
| **8 — Encryption, backup, settings, review** | Database encryption and first-run setup (SECU); encrypted backups, manual and on close; restore with comparison window; verification; settings; performance check; prototype review                                                                                       | Restore drill passes; review findings recorded for spec 0.4                                                                                     |
| **9 — Quicken import**                       | QIF parser; staging, preview, mapping, test import, commit, rollback, archive (MIG-010 … MIG-110, MIG-140, MIG-160, MIG-170); later in the phase: lot true-up (MIG-115), verification reports (MIG-100, P-02)                                                             | Synthetic QIF tests pass (TEST-105); Stan's trial imports into a throwaway book match Quicken's balances, category totals by year, and holdings |

### 25. Workflow

Kansha is built with Claude Code in the repository. `CLAUDE.md` holds
the working rules (it replaces the chat workflow of spec 0.2–0.3,
with its zip and patch delivery); `devdocs/CONVENTIONS.md` §3–§8 are
binding. Each phase ends with `devdocs/phase-notes/phase-N.md`: files
created, decisions made, known gaps.

---

## Appendix A — Change Log

| Version | Date       | Changes                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------- | ---------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0.7.237 | 2027-01-01 | §16.4: Node 26, here and on GitHub, in place of 22; `jsdom` 31, no longer held. No schema or API change. |
| 0.7.236 | 2027-01-01 | PAY-020, REG-030, REG-170, REC-010, LOAN-015, INV-300 (#178): one rule for Tab in every field that completes names: it fills in the only name left. New in a schedule's Payee, a loan's Lender, an investment transaction's Payee, and Find/Replace (Replace With, and a Find row compared Exactly); after Backspace or Delete, Tab keeps the text. REG-170 (#179): a Date row compared by Contains, Starts with, or Ends with ignores leading zeros and compares whole numbers. No schema or API change. |
| 0.7.235 | 2027-01-01 | UI-077 (#177): when GitHub has no published release, Help > Check for a New Version… says so, not that GitHub could not answer. No schema or API change. |
| 0.7.234 | 2027-01-01 | DR-03, §16.4: the first stable `specta` set: `specta` 2.0.0, `specta-typescript` 0.1.0 and `tauri-specta` 2.0.0, pinned exactly; the minimum Rust version is 1.100. The generated types are the same as before. No behavior, schema or API change. |
| 0.7.233 | 2027-01-01 | Wording only: another example for shares and price at full precision (INV-080). No schema change. No API change. |
| 0.7.232 | 2027-01-01 | Wording only, outside this file: CONVENTIONS (colors), tax-module-spec 0.6, phase notes. No schema change. No API change. |
| 0.7.231 | 2027-01-01 | Wording only: invented names in the category examples (TXN, CARD sections). CONVENTIONS: commit blocks are for SourceGit, not GitKraken. No schema change. No API change. |
| 0.7.230 | 2026-12-31 | NFR-060: on Linux the app starts again once with `WEBKIT_DISABLE_DMABUF_RENDERER=1`, so WebKit's process does not crash in the NVIDIA driver on close. Guide: Troubleshooting. No schema change. No API change. |
| 0.7.229 | 2026-12-31 | NFR-080: the selected register row in the Matrix and Nordic themes is dark text on a bright band. No schema change. No API change. |
| 0.7.228 | 2026-12-31 | §16.3, §16.4: `flate2` 1.2.0; the stable `specta` set is held for the next release. No behavior, schema or API change. |
| 0.7.227 | 2026-12-31 | UI-070, UI-040: a search is a window. It waits in the dock while its results are opened and changed, and searches again when it comes back. No schema change. No API change. |
| 0.7.226 | 2026-12-31 | PRC-070 (new): a buy, sell, or reinvestment of a security with no ticker adds its price per share to the price history when its date has none. Guide: Prices; new recipe Set Up a 529 or Donor Advised Fund. No schema change. No API change. |
| 0.7.225 | 2026-12-29 | INV-300, INV-075 (#175): Cash in and Cash out with a checking or savings account may name a payee; a new one, typed or imported (MIG-205), offers the investment account's institution. MIG-205 (#172): a row's money source shows the account's choice by name. MIG-205, MIG-208 (#173): an account's holdings in several files are checked against one of them, the newest, never added together. MIG-208 (#174): Vanguard's cash deposit is cash whatever `AVAILCASH` says, and is never listed as a security. **API change:** `VgResult.notes`. No schema change. |
| 0.7.224 | 2026-12-29 | SECU-015 (new, #167): a book can be kept without a passphrase, by explicit choice: at setup, in File > New, or with Settings > Remove passphrase; Set a passphrase encrypts it again. Its database, backups (BAK-035), and archived imports (MIG-170) are not encrypted, and it opens at once. Restore keeps the backup's kind (BAK-070). The database file is readable by the user only (SECU-095) |
| 0.7.223 | 2026-12-29 | Backup file names start with `Kansha-` and the version, and have the time in Unix seconds in place of the date and time: `Kansha-0.118.0-barton2026-1790706612-close.zip`; the two older styles are still read and pruned (BAK-035, BAK-040). |
| 0.7.222 | 2026-12-29 | A backup made before an upgrade names the version upgraded from: the book keeps the version of Kansha that last opened it, the manifest has the optional field `upgraded_from`, and Verify backup and Restore show both (BAK-035). |
| 0.7.221 | 2026-12-29 | INT-030, TEST-100 (#169): a book records the fingerprint of each migration it goes through, from 39 on, and the integrity check names one that was changed after it was applied. A test holds the fingerprint of every migration; a migration is frozen once committed or once a build with it was handed over. **Schema change:** migration 0039 (`schema_version.fingerprint`). No API change. |
| 0.7.220 | 2026-12-29 | UI-045 (#141): an error that no screen shows appears in the status bar as an alert, once; before, it was lost and a window could stay empty with no word. No schema or API change. |
| 0.7.219 | 2026-12-29 | SEC-010, SEC-050, INT-030 (#168): migration 0038 builds `security` and `security_class_mix` again with every asset class. A book opened with a development build before 0.90.0 lacked US small/mid cap, Emerging markets, TIPS, and Municipal bonds in both, and the integrity check named the two tables. Every row is kept; other books are unchanged. **Schema change:** migration 0038. No API change. |
| 0.7.218 | 2026-12-29 | Tests and build (#166). TEST-070: a requirement counts as covered only when a scenario lists it or a test claims it with a covers: line; an ID this spec does not define fails the check, and the unchecked areas are listed. TEST-080: random recurrences, and random changes to older investment entries. TEST-100: tests of migrations 0028 to 0033, and a check that each migration has one. CI uses actions by exact commit and may only read; in the release build only the jobs that write to the release may write. The QFX and CSV comparison script prints only known types. No schema, API, or visible change. |
| 0.7.217 | 2026-12-29 | Hardening (#163). New SECU-095: on Linux and macOS the key file, names copy and entry files can be read by the user alone, and so can a new inbox folder. SECU-030: a new passphrase under 12 characters shows that it is short; it is still taken. SECU-070: the requests Kansha makes go over https alone, and the window can open only the downloads page and the IRS. SECU-080: the unencrypted file of a converted book is deleted, not wiped. No schema or API change. Guide: Getting Started, Command line. |
| 0.7.216 | 2026-12-29 | Recovery and the schema (#162). INT-030: the integrity check, a backup check and a restore compare the tables, indexes, views and triggers with those of a new book of the same version and name each difference; the balance check no longer uses the view in the book. BAK-030: with no backup folder and no Downloads folder, the start screen asks for a folder before an older book is upgraded. CLI-040: an inbox file that cannot be read is reported and the others come in. NFR-060: a fault inside a command is an error, and closing still backs up. SET-070: no setting is stored until the settings of the book have been read. NFR-090: the date is asked for again when the window gets the focus and every 30 seconds. No schema change. API change: check `schema`, error kind `no_backup_folder`, `book_unlock` takes an optional backup folder. Guide: Backups, Troubleshooting. |
| 0.7.215 | 2026-12-29 | Wording and small screen faults (#165). TXN-050: questions and messages name a record by date, payee and amount or by name, not by a number. AUD-020: history names fields and records. UI-060: the question before deleting a scheduled transaction no longer promises Undo. RPT-020: Select all and Clear all act on the rows Contains leaves. SET-030: the schedule dialog shows its dates in the chosen format; an existing schedule's start is labelled Started, with the next due date beside it. NFR-080: more contrast on tinted rows, hints and the Calendar. No schema change. API change: RegisterRow gains scheduled. Guide: Scheduled transactions, Reports, Backups. |
| 0.7.214 | 2026-12-29 | NFR-040 (#164): Investment Performance reads the lots, cash and prices of an account once instead of once for each day money moved; its figures are the same. Itemized Categories over all dates, a security's transactions, the income reads and the time of the last change are faster. Schema change: migration 0037, an index of the change history's times. No API change. |
| 0.7.213 | 2026-12-29 | NFR-050 (#156): the payee list, read again after each save, works out each payee's last use once: about a tenth of the time in a large book. Merges, Data Cleanup, price and lot imports and the true-up, which back up first, no longer hold the window; nor does writing the holdings file hold the book. No schema or API change. |
| 0.7.212 | 2026-12-29 | NFR-040, NFR-080 (#155): a long register draws its rows as soon as they arrive. Its columns keep a readable width at large fonts and scroll sideways when they do not fit. No schema or API change. Guide: The register. |
| 0.7.211 | 2026-12-29 | NFR-080 (#154): dialogs open with the focus on their first field or button, keep Tab inside, and give the focus back when they close; a context menu gives it back too. A question that deletes something opens on Cancel, so Enter does not delete. No schema or API change. Guide: Introduction. |
| 0.7.210 | 2026-12-29 | TXN-010 (#160): no single amount above 10,000,000,000.00, typed or imported; one already in a book is still read. INT-030: the integrity check names an account whose amounts cannot be added up. ACCT-210: closing an account names the active schedules that use it and ends them once confirmed; a schedule refuses a closed account; other changes made in the account dialog are saved first. No schema change. API change: the integrity check gains total_overflow. Guide: Accounts. |
| 0.7.209 | 2026-12-29 | AUD-010, REG-110, REG-050 (#159): the audit entry of a merge lists the IDs of the subcategories, payees, schedules and loans it changed. "Capitalize payees and categories" applies to a payee typed in a schedule, as a loan's lender, or made by approving an entry. The first split line category follows a merge and is cleared by a delete. No schema or API change. |
| 0.7.208 | 2026-12-29 | MIG-207, MIG-208 (#153): a statement in a currency other than US dollars, or without an account number, is refused by name; a row in another currency, one with a value that cannot be read, or one whose end is missing, and a ledger balance that cannot be read, are listed and left out. A tag with no value is an empty field, not a group. MIG-050: prices and credit limits of a QIF file that cannot be read are noted. MIG-040, BAK-070, CLI-030: limits on the size of the files read. No schema or API change. Guide: The register. |
| 0.7.207 | 2026-12-29 | PRC-040 (#152): a price download stores its prices only in the book it was started from. After an import, a rollback, an undo, an approval, or a deleted, voided or edited transaction, every list, register and reminder is read again at once (UI only). Each import file starts with fresh answers (MIG-060). No schema or API change. |
| 0.7.206 | 2026-12-29 | RPT-020/030/145/170/180, CARD-030, BUD-020 (#157): a report figure opens a list that adds up to it: the report's category filter is kept, "(No payee)" (new on Customize's Payees tab) lists only transactions without one, and a transfer row gives both dates. Schedule D follows the category and payee filters. Holdings limited to some securities leaves the cash out unless Cash (new on its Securities tab) is ticked. A transaction in Uncategorized counts once; uncleared is old from 61 days; a budget average is rounded once. API change: ID 0 in a report's payees is no payee, in its securities cash. No schema change. Guide: Reports, Report list. |
| 0.7.205 | 2026-12-29 | PRC-050, LOT-120: a price from before a stock split is divided by the split's ratio when it values a day after it, in every figure. PRC-040: a downloaded close from before a split is multiplied back. POS-040: the day gain allows for a split, and shares acquired that day count from their cost (#151). No API change. No schema change. Guide: investments. |
| 0.7.204 | 2026-12-29 | Audit fixes (#150). CAT-065, CAT-050: a distribution is what left the sheltered account plus the tax withheld from it, one for each account it left; the other lines of a split deposit are kept as they are. The tax reports list the same distributions: tax withheld counts in them and on 1099-R's withheld lines, and a rollover between sheltered accounts is on no tax line. RPT-140, RPT-145: income of a sheltered account is never listed, whichever accounts are chosen. Tax withheld takes an optional category, for state tax. No API change. No schema change. Guide: Recipes, Investments, Accounts, Reports. |
| 0.7.203 | 2026-12-29 | Audit fixes (#161). INV-075: editing a QCD's charity is saved, and changing the entry to another action clears it. INV-070: a cash Roth conversion between accounts that share one cash account opens for editing with its amount, and the integrity check no longer reports it. UI-060, MIG-080: undoing the deletion of an imported transaction links it to its import again. No API change. No schema change. Guide: no change. |
| 0.7.202 | 2026-12-29 | Audit fixes (#158). LOT-040, §18: shares bought on 28 February and sold on 29 February a year later are short-term; migration 0036 corrects such sales already entered. POS-030: the time-weighted return is measured from what the first purchase cost, so a commission or a different closing price no longer leaves it blank, and a dividend paid after the holding was sold counts on the day of the sale. No API change. **Schema change:** migration 0036 (data only). Guide: Investments, Reports. |
| 0.7.201 | 2026-12-29 | Audit fixes, loans (#149). LOAN-025: a rate that took effect before the register had a balance works its payment out from the first payment the register has a balance for, not from zero. LOAN-030: a loan due on the 29th to 31st keeps its due day after a short month, in the day count and when saved again; interest is rounded from the exact amount; a payoff never has negative principal. LOAN-040: the loan screen fills in what is owed before the next payment, so an extra payment made on or after its due date is not counted twice. **API change:** `LoanDetails.owed_before_next`; `LoanSave.current_balance` may be null (leave the register's). No schema change. Guide: Loans. |
| 0.7.200 | 2026-12-29 | Audit fixes. LOT-130 (#148): a return of capital wholly above basis, and a true-up that only opens lots, count as events of their holding: an earlier change plans them again, or is refused after a true-up. FIFO's entry order is the transaction's, kept when it is changed. INT-030: new check `return_of_capital_gain`. **API change:** `Check::ReturnOfCapitalGain`. No schema change. Guide: Backups (Integrity Check). |
| 0.7.199 | 2026-12-28 | Audit fixes. UI-080 (#143): a book is locked while open; a second Kansha window cannot open, rename or replace it. BAK-070 (#144): a restore closes the book only once the restored one is written, can be tried again, and keeps the files of a book that is not open. BAK-035, BAK-040, BAK-080 (#145): each book has an ID, in its backups too; only its own are pruned or count as verified. MIG-205, MIG-206, MIG-208 (#146): rows that take back another are listed, not entered; a row before the start date keeps its register entry; every money market fund held as cash counts as cash in the holdings check. REG-030, REG-035, SET-030 (#147): an emptied Category stays empty, the whole list shows, amounts are kept as typed, hidden tags and memos are kept, unsaved typing is kept and asked about, typed dates follow a change of format. Release checks run `cargo audit` and `npm audit` (#142). API: `Manifest.book_id`. No schema change. Guide: Getting Started, The Register, Investments, Backups and Restore. |
| 0.7.198 | 2026-12-27 | BUD-050 (#139): a year no budget holds can start a separate budget, from this one's categories and amounts, with a suggested name. BUD-090 (#139): Reports ▸ Budget ▸ Historical Budgets. The Budget vs. Actual toolbar shows the Budget list first, and only with more than one budget; Yearly shows no year list for a budget that holds one year. API: new `budget_copy_to_year`. No schema change. Guide: Budgets, Reports, Reports appendix, Investments (a ticker with no price is named in the status bar). |
| 0.7.197 | 2026-12-26 | PRC-040 (#137): a money market fund the provider has no price for is no longer named as a failed download. SECU-070, UI-047 (#138): the guide's "Your Data Stays With You" lists every use of the internet and what is sent; About points to it; a test keeps the list complete. No schema or API change. Guide: Introduction, Investments. |
| 0.7.196 | 2026-12-26 | DR-03, §16.4 (#135): `specta` rc.29, `specta-typescript` 0.0.16 and `tauri-specta` rc.30; the minimum Rust version is 1.95. `Option` fields stay required in the generated types. `ureq` 3.6.1. No behavior, schema or API change. |
| 0.7.195 | 2026-12-26 | New RCN-090: with a bank or card download for the account, Reconcile shows its rows beside the register's, one line per transaction; what agrees is checked, what is only in one is flagged. MIG-207: importing a file again clears again the entries it matched before that lost the mark. API: `Session.download`, `BankResult.restored`. No schema change. Guide: Reconciling, The Register. |
| 0.7.194 | 2026-12-25 | §16 R4, §16.4 (#134): dates use `jiff`; `chrono`, no longer maintained, is gone. All date math is in `date.rs`. The calendar now ends on 9999-12-31, the last date the text form can write. No schema or API change. |
| 0.7.193 | 2026-12-25 | §21: a release can run in a Claude cloud session (`/release`, `scripts/cloud-setup.sh`), which cannot push tags: a commit on `main` marked `[release]` starts `release.yml`, and GitHub makes the tag last. The complete suite still passes first, and `just perf` runs again on Stan's computer before publishing. |
| 0.7.192 | 2026-12-25 | RPT-055: in the full export, shares leaving an account are negative, All dates has transactions dated ahead, and a conversion in kind entered by its value shows its price. INV-080: shares leaving the account are negative there too. UI-015, CLI-010, CLI-080, CLI-090: File > Export > Names for Phones… and its command removed until there is a phone app (#60 holds the details); the names copy beside the book stays. Guide: Backups, Investments, Command Line, Entry File Format. |
| 0.7.191 | 2026-12-25 | UI-048, SECU-070 (#133): Help > User's Guide (PDF) opens the guide at astryx.tools in the web browser, so a correction needs no new install; the PDF is no longer in the installers. The in-app guide stays bundled and works offline. Guide: Introduction. |
| 0.7.190 | 2026-12-25 | CLI-030: `kansha --version` prints the version number and exits. Guide: Command Line. |
| 0.7.189 | 2026-12-24 | MIG-207, MIG-200 (#131): checking, savings, and money market OFX/QFX files import as card ones do: money in and out, income categories, check numbers matched and filled in, a transfer in two downloads entered once. MIG-207 (#107): Reconcile after a download starts with an empty date and balance, the download's shown below with Use this balance. New RPT-055 (#130): export all transactions to CSV. New UI-077 (#129): Help > Check for a New Version…; SECU-070 names it. REG-170 (#132): Payee and Category complete in Find/Replace. Migration 0035: `pending_entry.check_num`, `bank_account_id`. API: `check_new_version`, `transactions_export_csv` new; bank preview's `cards` is now `accounts`; `PendingList.income`, `Approved.joined`, `check_num` new. |
| 0.7.188 | 2026-12-24 | ACCT-010: an existing account can be switched between Checking and Savings; other types stay fixed. UI-076: the tour points at the Accounts bar while the panel is closed, has colors of its own in each theme, and is reworded. UI-075: an account's ☰ menu is a gear that opens Edit account at once. INV-080: its Export CSV… moves to File > Export > Investment Transactions (CSV)…, with a choice of account. §21: the release carries the User's Guide PDF, which the website serves. No schema or API change. |
| 0.7.187 | 2026-12-24 | New UI-075: ☰ opens a menu, a gear opens settings, + makes a new one. The budget window, account and Investments gears become ☰ (BUD-040, INV-080, POS-040), as does the ▾ on a month's Budget heading (BUD-070). BUD-070: Annual View months collapse with ◂ and open with ▸, or all with Collapse months and Expand months. INS-010, INS-030: ☰ on the insight tab shown, its items naming the insight; + makes a new insight. CARD-060, CARD-090: a card's gear opens its Customize; Delete card… moves into a spending card's. RPT-140, RPT-145, RPT-150: Tax Summary, Tax Schedule and Capital Gains start at Year to date, not Last year. SET-050, INV-085: Settings shows the backup and holdings file folders beside their labels. RPT-040: a report from the menu starts at the period last chosen for it. New UI-076 (#62): Help > Take a Tour, ten steps through the main areas. API: new `report_start`, `report_remember_period`. No schema change. |
| 0.7.186 | 2026-12-24 | MIG-208: the Vanguard or Fidelity import window says which Vanguard download to use: QFX, or CSV when the dates include a Roth conversion. No schema or API change. |
| 0.7.185 | 2026-12-24 | RPT-010: a graph axis that reaches a million is labeled in millions whatever its step; a fitted one (CARD-050) read $9500K. No schema or API change. |
| 0.7.184 | 2026-12-24 | MIG-208: a QFX that takes more shares from a Roth IRA than it holds is warned of a missing Roth conversion, which Vanguard's QFX can leave out, with the CSV as the way out. No schema or API change. |
| 0.7.183 | 2026-12-24 | MIG-205: a money market fund's conversion follows how each IRA holds it: shares sold and converted in cash when the Roth holds it as cash (the import was refused), in cash when the traditional IRA does. Cash converted into a Roth counts in its cash-below-zero warning. No schema or API change. |
| 0.7.182 | 2026-12-24 | MIG-208: buys and sells of Vanguard's cash deposit (its bank sweep, listed with its id for a ticker) are sweeps of cash, left out, and its interest is cash; they were offered as trades of a new security. No schema or API change. |
| 0.7.181 | 2026-12-24 | UI-015: the greyed QIF… item is gone from File > Export, and from what the navigation bar offers: QIF export is not planned. A bar that held it leaves it out. No schema or API change. |
| 0.7.180 | 2026-12-24 | §16 (#128): the held software is updated: `rusqlite` 0.44 (SQLite 3.54.1 in its SQLCipher), `age` 0.13, `zip` 9.10, `ureq` 3.6, Tauri 2.13, the specta set, Rust 1.100.1, TypeScript 7 and others. New §16.4 lists what stays held and why. Minimum Rust version raised from 1.93 to 1.94. No schema change. No command signature changed; `bindings.ts` is regenerated in the new generator's form. |
| 0.7.179 | 2026-12-23 | CLI-040, MIG-207: entries are split in Review entries: Split in the row being edited gives an entry split lines, and a split's lines and total change there too. Approve is offered for a split, beside Approve and open. Guide: Command Line (Review Entries), Registers (Rows for Review). No schema change. **API change**: `EntryEdit.splits` (`SplitEdit`: amount, category, memo) replaces `split_categories` |
| 0.7.178 | 2026-12-23 | CARD-090 (#123): in a budget that lacks this year, the Budget card shows the nearest year it holds, not this year's dates and spending; "Starts <date>" or the percent alone in place of the day count. No schema change. **API change:** `BudgetCard` has `pace` (`CardPace`) in place of `day` and `days`; `year` is the year shown, and `held` is false only with no years. |
| 0.7.177 | 2026-12-23 | §16.3 R4, PDF export on Windows (RPT-050): `webview2-com` 0.39.1 and `windows-core` 0.62.2, the versions wry 0.57 uses. No behavior, schema or API change. |
| 0.7.176 | 2026-12-23 | UI-047 (#127): About Kansha has three headed sections, Feedback and suggestions, Disclaimer and warning, and License, in place of the license and address lines. No schema or API change. |
| 0.7.175 | 2026-12-23 | MIG-208 (#126): an `INCOME` and a later `REINVEST` of the same fund and amount are one Reinvest dividend (they counted the dividend twice); a run of settlement fund sweeps is also matched to a run of transactions of the same total within the window (each sweep left over made a false Withdrawal or Funds received). No schema or API change. |
| 0.7.174 | 2026-12-23 | MIG-205, MIG-208 (#125): rows before the start date that are not in the register, and rows left out by `FITID` whose register entry has other figures, are counted, listed, and named in the notes; both stay left out. The default start date ignores transactions dated after today. Guide: Investments. No schema change. **API change:** `VgPreview` gains `late` and `changed`; `VgRow` gains `check`. |
| 0.7.173 | 2026-12-23 | MIG-208 (#124): a security listed more than once in `SECLIST` takes a real ticker over its id given as ticker, or none, in any order; the settlement fund's sweeps were offered as buys and sells of a new security. No schema or API change. |
| 0.7.172 | 2026-12-23 | MIG-205: *Adjust*: a gap made up by the file's newest transactions (one, or all from some day on, within 5 days of today) is named as probably not in the file's balance yet, and never ticked. The gap ticked after a test import is now under 0.01 share (was one share). Guide: Investments. No schema change. **API change:** `VgHoldingCheck` gains `unposted` (new type `VgUnposted`); `small` is under 0.01 share and not `unposted`. |
| 0.7.171 | 2026-12-22 | BUD-020 (#120): Create Budget… lists every category as averaged and lets the user move those with spikes to a second list, budgeted month by month, in place of the three ways to start and the steady-category test. Amounts come from the last 12 whole months or a chosen year. The spikes are remembered in the book. A name holding an offered year picks that year. BUD-050: ◀ ▶ go on to another budget that holds the year. BUD-070: in Details, a future month with an actual shows all three columns; the to-date and year headings name their figure; the row under the mouse is shaded. BUD-060: the Graph View starts on the nearest period the budget holds, to-date periods included; its bars end every budget at the same line, with stripes only past it, and read without color; extra income is no longer shown as over; the actual has its own column; the row under the mouse is shaded. BUD-040: the same bar in the summary band; an amount over that rounds to $0 is on budget, also in BUD-060 and CARD-090. CAT-010: a category name already in use says where, its kind, and whether it is hidden. **API change:** `Bar` is now `end`, `budgeted`, `used`, `past`, `beyond`; `Standing` gains `to_come`, `more`, `less`; `Summary.bar` is always set; `MonthColumn` gains `detailed`; `budget_create` takes `source` (`BudgetSource`) and `spikes` in place of `start`; `budget_choices` replaces `budget_blend`; `budget_source_years` replaces `budget_actual_years`. No schema change. |
| 0.7.170 | 2026-12-22 | RPT-020: Totals on group heading is on by default for every report, not only the tax, itemized, and budget ones: a group's totals sit on its own line, in the window, Save PDF, and CSV, and no closing "Total …" line follows. The overall total stays. A group's line is bold, open or closed, and its name is the toggle, with a faint arrow after it (in a PDF, only on closed groups). Opening or closing a group no longer moves the columns. The row under the mouse is shaded across. UI-040: closing a report opened from another report's or a budget's window goes back to that window; dock labels shorten to stay on one row, a detail report's subject first. No API or schema change. |
| 0.7.169 | 2026-12-22 | BUD-020 (#120): Create Budget… can also copy a year's actuals with the steady categories averaged; those with spikes or gaps keep their months. **API change:** `budget_create` takes `start` (`BudgetStart`) in place of `actuals_of`; new `budget_blend`. No schema change. |
| 0.7.168 | 2026-12-22 | BUD-020 (#120): Create Budget… makes a budget for this year or either of the next two, from the 12-month average as before or from a chosen year's actuals month by month. A budget opens on the nearest year it holds. **API change:** `budget_create` takes `year` and `actuals_of`; new `budget_actual_years`. No schema change. |
| 0.7.167 | 2026-12-22 | CARD-090 (#119): the Budget card's gear has Customize…: this month or the year to date; the categories most over budget, closest to the limit, or chosen ones; and 3, 5 or 10 of them. Chosen categories follow a merge and a delete. **API change:** `budget_card` takes `CardOptions`; `BudgetCard.over` is `rows` (`CardRow`); `Settings.card_budget` is `budget_card`. No schema change. |
| 0.7.166 | 2026-12-22 | BUD-090 ([Later] → [1.0], built; #59): the Budget vs. Actual report (Reports ▸ Budget, and the budget gear's Current budget and Historical budgets), with Projected year end, Only over budget, and a sort by difference. New CARD-090: the Budget card on Insights. CARD-040 names it; RPT-040: this report offers whole months only. By tag or account, and alerts, are left out. BUD-040: a budget window's title adds "Budget" to a name without it. **API change:** `budget_card`; report kind `budget_actual`; `ReportSettings` gains `budget`, `only_over`, `by_difference`; `Drill` gains `budget`; `Settings` gains `card_budget`. No schema change. |
| 0.7.165 | 2026-12-22 | REG-030: a short date is written out in full on leaving every typed date field; added the account's opening date, Review entries, Find/Replace (a date compared as a date, and Replace with), a security's price date, lot seeding and true-up dates, and the calendar date field when the typed date is the one already set. No schema or API change |
| 0.7.164 | 2026-12-22 | CLI-040: the payee boxes in Review entries (the row being edited and the offered payee rule) complete names as the register's Payee box does (PAY-020). Guide: Command Line (Review Entries). No schema or API change |
| 0.7.163 | 2026-12-22 | MIG-207 (#118): a card download's row is recognized by account id, bank date, amount and name, counted, not by `FITID`, which one bank numbers anew in each file; the bank's id is not compared, as one card's OFX and QFX may differ in it; entries in review that repeat a row received before are listed and removed. MIG-080: downloads of one card depend on each other with or without the bank named. MIG-208 unchanged. Guide: Register (Card downloads). **Schema change:** migration 0034 (`pending_entry.bank_date`, `bank_amount`; unique index on `ofx_key`, `fitid` dropped). **API change:** new type `RepeatEntry`; `BankStatementPreview.repeats`, `BankPreview.repeats`, `BankResult.removed`. |
| 0.7.162 | 2026-12-22 | BUD-040, BUD-070, UI-060 (#115): taking categories off a budget names those losing amounts (any year) and asks first; a copy month or set from average is undoable, giving back every cell of the year, zeros included. CLI-040/MIG-207, UI-060 (#116): Reject is undoable (entry pending again, so the next download leaves the row waiting); a row whose approved transaction was deleted is "Imported before, since deleted", skipped by default, with "Add to Review entries again". MIG-060 (#117): a QIF account mapped to an existing account counts transactions with the same date and amount as ones already there, warns on the row, and asks once at Import; nothing skipped. Guide: Budgets, Command Line (Review entries), Register, Coming from Quicken. No schema change. **API change:** new command `budget_categories_check`; `AccountPreview.overlap`; `BankRowPreview.deleted`, `RowFate` gains `deleted`; `budget_copy_month`, `budget_set_average` and `entries_reject` now leave an Undo. |
| 0.7.161 | 2026-12-22 | MIG-080 (#114): rollback order is per account; an import can be rolled back unless a newer one still in place touches the same accounts (imported into, created, changed an entry in) or download account id; one that wrote nothing traceable holds back every older one. The list and the refusal name the newer import, its date, and a shared account. MIG-080 (#113): the rollback question counts transactions changed by hand since the import (not by an import, a rollback, a cleared mark alone, or a change undone again), approved card entries included, lists up to five, and its button reads Roll back and lose the changes. MIG-207: rollback is per account; categories and splits chosen in Review entries go with the approved transactions. Guide: Coming from Quicken, Investments, Register. No schema change. **API change:** new command `import_rollback_check` and types `RollbackCheck`, `EditedTxn`; `ImportBatch` gains `blocked_by` (`RollbackBlocker`). |
| 0.7.160 | 2026-12-22 | INV-085 (new, #56): a holdings CSV file for a linked spreadsheet (account, account number, ticker, security, asset class, shares, price, price date; cash as shares at 1); File > Export > Holdings writes it; with Write the holdings file after each change on (SET-040, default off), saved changes and opening the book rewrite it when shares or a price changed, in the background, atomically; failures on the status line; the file is not encrypted. UI-015: the Export submenu lists it. No schema change (settings). **API change:** new command `holdings_export`; Settings gains `holdings_export_folder`, `holdings_export_auto`. |
| 0.7.159 | 2026-12-22 | TXN-060 withdrawn: attachments are not planned; scanned receipts kept in a folder serve, the memo naming the file (#53). No schema change. No API change. |
| 0.7.158 | 2026-12-22 | INV-010: a dividend is reinvested in the cash (no security) only where the account holds money market funds as cash; an account holding them as securities refuses a new one, naming the fund to choose; one already entered so may still be edited (#112). Guide: Investments (entering a reinvestment). No schema change. No API change. |
| 0.7.157 | 2026-12-21 | MIG-208 (new, #109): investment OFX/QFX through File > Import > Vanguard or Fidelity…; each transaction mapped to a MIG-205 row (types, settlement-fund sweeps, exchanges, holdings from `INVPOSLIST`/`AVAILCASH`); accounts by `ACCTID`, funds by `SECLIST` ticker; unknown types are error rows; rows taken kept by statement account and `FITID`, so a later download leaves them out even when re-dated; rollback and clearing history drop them. MIG-200: #109 in. A card download dropped on the Vanguard window, or an investment download on the card window, is refused naming the other window. Rollback asks the card question (Review entries) only for a card download, not by format. MIG-208: several sweeps may pay one transaction; the settlement fund's cash dividend pairs with its sweep in. A row whose transaction was deleted since is noted "imported before, since deleted". The holdings check counts the settlement fund or sweep once (it is also `AVAILCASH`). MIG-205: the preview lists rows by account (as listed), then date, file order within a day (was file order); shares and prices grouped by thousands. Guide: Investments (Import from Vanguard or Fidelity). **Schema change:** migration 0033 (`import_fitid`). **API change:** `ImportBatch.card`. |
| 0.7.156 | 2026-12-21 | REG-145 (new, #111): `n` or `N` in a checking account's Num becomes the next check number (highest all-digit number in the account plus one, leading zeros kept) as soon as typed; none yet empties it with a note. MIG-207 (#110): payee renaming rules for card download rows going to review (contains or starts with, case ignored, oldest first wins); the bank's name kept and shown; category stays blank; rows in review, matched rows and command-line entries untouched; a rule offered after a payee edit in Review entries, saved only when accepted; Tools > Payees lists rules; a rule keeps its payee in use, merge moves it. MIG-200: renaming rules move to MIG-207. Guide: The register (Num, Card downloads), Lists (Payee rules). **Schema change:** migration 0032 (`payee_rule`; `pending_entry.bank_name`; `audit_log` entity `payee_rule`). **API change:** new commands `next_check_number`, `payee_rules`, `payee_rule_save`, `payee_rule_delete`, `payee_rule_offer`; new types `PayeeRule`, `PayeeRuleFields`, `RuleMatch`, `RuleOffer`; `PendingView.bank_name`; `AuditEntity` `payee_rule`. |
| 0.7.155 | 2026-12-21 | MIG-200: bank downloads (checking, savings; OFX, QFX or CSV) are not currently planned (were [Later]); #57 closed, its rest split into #109 (investment OFX/QFX, Vanguard first) and #110 (payee renaming rules, category suggestions). MIG-207: a bank statement in a download is left out, with no promise of later. MIG-207 (#108): the Reconcile offer and its filled form say how many of the statement's rows wait in Review entries. Guide: The register (Card downloads). No schema change. **API change:** `ReconcileOffer.in_review`. |
| 0.7.154 | 2026-12-21 | MIG-207 (#107): a near match may be matched with the bank's amount (card posting becomes `TRNAMT`, the other line follows), refused for split or reconciled entries; rollback puts the amount back unless changed or reconciled since. The preview lists entries in the card account within the rows' dates, unmarked, that no row matches (not posted yet, or mistyped). The result offers Reconcile for each statement with a balance: statement date `DTASOF`, ending balance `LEDGERBAL` as printed; offered when nothing was new too, so Import is no longer disabled then. Guide: The register (Card downloads). **Schema change:** migration 0031 (`pending_entry.match_amount_was`). **API change:** `RowChoice::Update`; `MatchEntry.split`, `reconciled`; `BankRowPreview.update`; `BankStatementPreview.unmatched`; `BankResult.updated`, `reconcile`; new type `ReconcileOffer`. |
| 0.7.153 | 2026-12-21 | MIG-207: a row still waiting in review from an earlier download is not treated as received. It is not added again, but it is matched anew, and a match takes its entry out of review. Only rows approved, rejected or matched are skipped. The preview and the result count rows already in review. UI-015: a drop area names the file dropped, or says that nothing readable came. Drops are caught by Tauri (`dragDropEnabled` true) and reach the area under the pointer as paths, because WebKitGTK's own drop events brought no files. A drop outside a drop area is ignored, so the window no longer navigates to the file. Guide: The register (Card downloads). **API change:** `RowFate` `in_review`; `BankRowPreview.in_review_before`; `BankStatementPreview.in_review`, `BankPreview.in_review`, `BankResult.in_review`; new command `read_price_file`; `BankOptions.days`, `BankPreview.days`. MIG-207: the match window is 10 days by default (was 5), settable 0–30 in the preview, which updates at once; the window an import used is kept for the book; a chosen match outside the window is dropped (was refused). CLI-040: Review entries is a window (panel) instead of a dialog, so it waits in the dock while a register is used. MIG-207: reconciled transactions are match candidates too (a download reaching back past what was entered and reconciled matches instead of going to review); a reconciled one stays reconciled, through rollback too; rollback is not refused for a matched transaction reconciled. |
| 0.7.152 | 2026-12-21 | MIG-207 (#107): rows are matched first against transactions typed in the card account: same amount as the card posting (a split by its total), within 5 days, not void, not reconciled, not tied to a row already; closest date wins, each transaction once; a same-day transaction with a payee sharing a word and another amount is a near match, taken only when chosen; any row may be matched to a candidate or near match or sent to review. A match clears the card posting and is kept as an approved entry with the prior cleared status, so the row is received once; rollback restores that status. The preview lists rows and counts matched, near, to review. MIG-200: register matching for card downloads out of [Later]. Guide: The register (Card downloads). **Schema change:** migration 0030 (`pending_entry.match_account_id`, `match_cleared`). **API change:** `BankOptions.rows`; new types `RowChoice`, `RowFate`, `MatchEntry`, `BankRowPreview`; `BankStatementPreview.matched`, `near`, `several`, `lines`; `BankPreview.matched`, `near`; `BankResult.matched`; `ImportBatch.matched`; `RollbackResult.matched`. |
| 0.7.151 | 2026-12-21 | MIG-207 (new, #108): File > Import > Bank or Card (OFX/QFX)… adds a card download's rows to the review list (CLI-040), no category yet. Card statements only (`CCSTMTRS`, or `STMTRS` with `ACCTTYPE` CREDITLINE); the card account by a choice remembered per statement account, else the only open card account whose number ends in the same four digits, else chosen. Amount is −`TRNAMT`; rows deduped by statement account and `FITID`, whatever became of them; one batch, archived; approval cleared; rollback deletes the entries and the transactions approved from them, refused once one is reconciled. CLI-040: grouped by account; blank category blocks approval; the category box takes `[Account]` transfers. MIG-200: card downloads out of [Later]; register matching (#107) and bank statements stay. UI-015: the menu item enabled. §21: the freeze lifted for MIG-207. Guide: The register (Card downloads), Command line. **Schema change:** migration 0029 (`entry_file.source` `ofx` with `import_batch_id`; `pending_entry.ofx_key`, `fitid`, unique together). **API change:** new commands `pick_bank_file`, `bank_open`, `bank_open_dropped`, `bank_preview`, `bank_run`, `bank_cancel`; new types `BankOptions`, `BankPreview`, `BankStatementPreview`, `BankMatch`, `CardAccount`, `BankResult`; `ImportBatch.in_review`, `RollbackResult.entries`, `PendingView.fitid`; `EntrySource` `ofx`. |
| 0.7.150 | 2026-12-21 | UI-015 (new): File > Import ▸, most used first (Bank or Card (OFX/QFX)… greyed until #107, Vanguard or Fidelity…, Prices…, QIF…, Entries…) and File > Export ▸ (Names for Phones…, QIF… greyed); Import Prices… moves from Tools. The import and export pickers open on Downloads; Import prices uses the system picker. Every import window gets the price window's drop area (drop, or Choose file…); File > Import > Entries… opens a window of its own. Past imports… becomes All imports… (window title too), as it lists QIF and Vanguard or Fidelity imports alike (MIG-080, MIG-206); it shows the ten newest until Show all. MIG-080: only the newest import still in place can be rolled back. Menu item ids unchanged, so navigation bar buttons keep working; their labels name the import or export. PRC-030, MIG-080, MIG-206, CLI-030, CLI-080, CLI-090, D-160: menu paths. §21: the freeze lifted for UI-015. Guide: Coming from Quicken, Investments, Command line, The entry file format. No schema change. **API change:** new commands `pick_price_file`, `import_open_dropped`, `vanguard_open_dropped`, `entries_import_dropped`; new types `PickedText`, `DroppedFile`; `ImportBatch` gains `can_roll_back`. |
| 0.7.149 | 2026-12-20 | MIG-206, from four more Fidelity downloads: REDEMPTION FROM CORE ACCOUNT is a sweep out; NORMAL DISTR and RETURN EXCESS CONTR are withdrawals; FED/STATE TAX W/H is Tax withheld to the Tax Withheld category, no money source; TRANSFER OF ASSETS is funds received, or shares received with a fund and shares; ROLLOVER SHARES is shares received: Shares added at the row's value, dated its "as of" day. Register matching for both. MIG-205: a row repeating a row of another file of the same import is entered once (as many copies as the file with the most), the rest left out "also in" that file. Guide: Investments. No schema change, no API change. |
| 0.7.148 | 2026-12-20 | MIG-206 (new, #103, from four Fidelity downloads): Fidelity's account history CSV through the Vanguard import (MIG-205). Rows end at the first blank line; Action's leading words give the type (DIVIDEND RECEIVED, REINVESTMENT, YOU SOLD, YOU BOUGHT, EXCHANGE among them an exchange); the fund from Symbol; PURCHASE INTO CORE ACCOUNT of an unreinvested dividend's day, fund and amount is its reinvestment, any other a sweep; other Actions listed as not understood. SPAXX, FDRXX, FZFXX, SPRXX are money market funds. File > Import Vanguard… renamed Import Vanguard or Fidelity…; the window's account column "Account number", its rows' type column "File says". MIG-200: Fidelity's CSV out of [Later]. §21: the freeze lifted for MIG-206. Guide: Investments, UI conventions. No schema change, no API change. |
| 0.7.147 | 2026-12-20 | MIG-205: a Vanguard Transfer (Outgoing) of cash (no fund, no shares) is a Cash out to the money source, like Withdrawal, and matches Cash out entries in the register (was: refused as a transfer with no fund or shares). Guide: Investments. No schema change, no API change. |
| 0.7.146 | 2026-12-20 | MIG-205 (#101): a Vanguard near match may update the register entry to Vanguard's figures (shares, price, commission, amount; the date stays), refused for that row when reconciled or lots chosen by hand with other shares; rollback restores the old figures from the audit log, refused when changed or reconciled since. Guide: Investments. No schema change. **API change:** `VanguardOptions.update_near`, `VgRow.update`, `VgResult.updated`, `RollbackResult.restored`. |
| 0.7.145 | 2026-12-20 | INV-300: Cash in and Cash out may name another investment account with internal cash; both registers show the move; sheltered to sheltered is not a distribution; traditional IRA or 401(k) to Roth IRA refused (Roth conversion) (#100). Guide: Investments. No schema change, no API change. |
| 0.7.144 | 2026-12-20 | MIG-205: *Adjust*: a fund whose shares differ from the holdings part can be brought to them on import (Shares added at Vanguard's price, or Shares removed, dated today, in the batch); only when ticked; a gap under one share is ticked after a test import (#97). MIG-040: Import is offered only after a test import of the current answers, in the QIF and Vanguard windows; the window opens with Test import, which becomes Import. Guide: Investments, Coming from Quicken. No schema change. **API change:** `VanguardOptions.adjust` (`VgAdjust`); `VgHoldingCheck` gains `price`, `small`, `adjust_action`, `adjust_quantity`, `adjusted`; `VgResult.adjustments`. |
| 0.7.143 | 2026-12-20 | INV-030: Buy and Sell keep Amount = Shares × Price ± Commission; of Price and Amount the one typed last stays and the other follows a change to Shares or Commission; Price stays until either is typed, so a commission added to a saved sale changes its net proceeds (#97). The worked-out field is shown in italics. Reinvestments unchanged (#66). Guide: Investments. No schema change. No API change. |
| 0.7.142 | 2026-12-20 | MIG-205 (#97): the Vanguard import's start date defaults to 5 days before the newest transaction in the account (was: its date), so rows from those days are checked for duplicates and near matches. No schema change. No API change. |
| 0.7.141 | 2026-12-20 | CAT-065: a distribution in category reports is money now the owner's to spend, not taxable income; a qualified Roth or 529 withdrawal is tax-free and still listed (#96). Guide: Reports. No schema change. No API change. |
| 0.7.140 | 2026-12-20 | INV-075 QCD (#98): action `qcd`, traditional IRA only, to a category; 1099-R Qualified charitable distrib. on the Tax Schedule, not Schedule A; Charity spending in reports. INV-076 (#99): money from a retirement account to a DAF asks first and counts as a distribution (CAT-065 rule 2). CAT-050, CAT-065, action table updated. **Schema change:** migration 0028 (`investment_txn` action `qcd`; tax line). **API change:** `InvAction::Qcd`, `EntryWarning::RetirementToDaf`, command `inv_warnings`; `InvInput.payee` and `InvRegisterRow.payee`; `inv_create` and `inv_update` take `payee_name`. |
| 0.7.139 | 2026-12-19 | MIG-205 built (#97): an unpaired Conversion (incoming) is left out with a warning, not an error; shares equal within one unit of the fewer places, each side counted as at least two; lots first in, first out where the method is specific identification, listed to choose; start date none for an empty account. Money source and conversion target kept as settings (`import.vanguard.source.<id>`, `import.vanguard.roth.<id>`): no schema change. **API change:** `pick_vanguard_files`, `vanguard_open`, `vanguard_preview`, `vanguard_run`, `vanguard_cancel`. Guide: Investments > Import from Vanguard. |
| 0.7.138 | 2026-12-19 | MIG-205 (new, #97, from five Vanguard downloads): Vanguard transaction CSV import into investment accounts of any book, by account number, one or more files as one import. Dividend + Reinvestment as one Reinvest dividend on the Reinvestment's date (it may follow the Dividend's trade date); Buy and Sell, exchanges included; Contribution, Funds Received, Withdrawal as transfers with a money source remembered per account (an account in the book or a category); Transfer (Outgoing) of shares as a gift (INV-060, Given to Charity:Noncash, price typed or from the price list) or a share transfer chosen per row; lots by the account's method, Sells and gifts listed to choose lots where it is specific identification; Conversion (outgoing/incoming) as one Roth conversion in kind (INV-070) into a conversion target; the money market as cash or a fund by INV-050, sweeps left out. Shares and Net Amount taken as given, price worked out, commission already in Principal; Vanguard's trade dates kept, cash below zero named; a start date per account (default: the newest transaction already there), rows before it left out; duplicates against the register from any origin, counted: dates within 5 days, same-day rows matching one entry of their total, shares equal when rounded to the fewer places, kinds matched loosely (a money market dividend matches a Reinvest dividend with no security); near matches listed; imported cleared; holdings prices not imported; holdings compared after the test import; batch rollback across all accounts. File > Import… renamed Import QIF… (MIG-010, MIG-080, guide, UI conventions); the new import is File > Import Vanguard…. MIG-200: Vanguard CSV comes out of [Later]. §21: the freeze lifted for MIG-205. Not built yet. **Schema change (when built):** money source and conversion target per account. **API change (when built):** import commands for the new file kind. |
| 0.7.137 | 2026-12-19 | ACCT-020 (#96): account type 529 education savings (`education_529`), an investment account in the Investments group; ACCT-030: defaults to Tax-Exempt; ACCT-130 lists DAF and 529. CAT-060: Education Distributions built in; CAT-065: a distribution from a 529, or a cash account linked only to 529s, is listed under it in place of Retirement Distributions. Guide: Accounts, Investments, Reports, Budgets. **Schema change:** migration 0027 (account type `education_529`; the account table rebuilt with foreign keys off; category Education Distributions, or a book's top-level income category of that name taken up). **API change:** `AccountType` gains `education_529`; `SystemCategory` gains `education_distributions`. |
| 0.7.136 | 2026-12-11 | CONVENTIONS §3 amended for the tax planner (`devdocs/tax-module-spec.md` 0.2, post-1.0.0): financial logic may live in `kansha-tax` as well as `kansha-core`, neither with a Tauri dependency; tax law lives in tax packs (TOML plus sandboxed Rhai scripts); pack signatures checked with `ed25519-dalek`. Workspace dependencies `rhai` 1.27.0 and `ed25519-dalek` 3.0.0 added, unused until the tax crate exists. No schema change. No API change. |
| 0.7.135 | 2026-12-10 | INT-030: the Integrity check window shows the change history's size (entries, bytes, share of the book), measured with SQLite's `dbstat`. No schema change. **API change:** `IntegrityReport` gains `size` (new type `HistorySize`). |
| 0.7.134 | 2026-12-10 | UI-048, UI-050 (#86): F1 and the new Help > Help for this screen show a help popup with the guide section for where you are, over whatever is open; under a dialog, the dialog's section (Modal `help`), the dialog staying open. Links move within it; Escape or F1 again leaves all as it was; Open in the User's Guide goes to the Guide view. Help > User's Guide loses F1. Guide: new section "Search Every Account" for the Search screen. The #93 guide window was built and withdrawn (NVIDIA + Wayland rendering; deferred). No schema change. No API change. |
| 0.7.133 | 2026-12-10 | PAY-020 (#77): the payee question covers each schedule's next occurrence on the account however far ahead, not only those in the due list's reminder window. PAY-020: completion skips a payee no transaction, schedule, or loan uses (a misspelling Find/Replace moved every transaction off); the payee stays in Tools > Payees. No schema change. **API change:** new command `schedule_next_for_payee`; `payee_search` returns fewer payees. PAY-035 (#78): Edit > Data Cleanup… deletes the payees nothing uses. TXN-020 (#79): the split panel's Add line becomes Enter (Save) while the remainder is zero and every line with an amount has a category. **API change:** new commands `payee_unused_list`, `payees_delete_unused`. PAY-025, CAT-030 (#80): a Used column in Tools > Payees, Categories, and Tags, unused deletable rows inverted with "0 unused". REG-170 (#81): Find/Replace's Replace field starts as Payee and follows the last Find field changed. No API change for #81. UI-070 (#82): search lists a split's matching lines under its row; choosing one opens the edit with the line ringed. ⚠ API change: `SearchHit.lines`, new type `SearchLine`. **API change:** new commands `payee_usage`, `category_usage`, `tag_usage`; new type `Usage`. UI-048 (#83): the guide PDF is no longer committed; `just build` builds it, the release workflow builds it in its own job; a build without it bundles an empty stand-in. UI-048 (#84, #85): Help > User's Guide (F1) opens the guide inside the app (Guide view, from `kansha-guide.json` built beside the PDF), searchable (all words, "quoted phrases", close words first), index terms as alternatives; the PDF moves to Help > User's Guide (PDF). UI-050: F1. UI-048 (#87–#92): F1 and the menu open the section for where you are; the contents follows the section scrolled to; Previous/Next chapter; step through matches one by one; screenshots full size (built, off by flag); typo tolerance in search, words matched from their start. UI-070 (#94): the navigation bar's Search box looks like the guide's (rounded edge, magnifying glass), one shared component. ⚠ API change: new command `help_guide`; new types `Guide`, `GuideChapter`, `GuideSection`, `GuideTerm`, `GuideSee`. No schema change. |
| 0.7.132 | 2026-12-10 | CAL-030 (#73): the day dialog closes only when no occurrence on the day is pending; one that can't be entered yet (an earlier one of its schedule still due) keeps it open. No schema or API change. |
| 0.7.131 | 2026-12-10 | #71–#77, released as 0.96.0 (§21 exception). RCN-020: Reconcile dates complete on leaving the field (#71); actions mirrored to Abandon, Balance Adjustment…, New, Finish (#72). CAL-030: entering or skipping the last open occurrence closes the day dialog (#73). TXN-020: the filled-in split line follows the other lines and the total (#74). REG-050: setting "First split line category" (#75). PAY-020: payee completion replaces QuickFill: any case, type-ahead, exact match wins, the payee fills only its name, and a payee with a due schedule asks whether this is it (#76, #77). PAY-025: Tools > Payees lists every payee. REG-100 withdrawn. REG-120: "Suggest payees used in last N months" filters completion instead of removing defaults. No schema change. **API change:** `Settings` loses `recall_payees`, `auto_memorize_payees`, `purge_payees_months` and gains `suggest_payees_months`, `first_split_category`; command `payees_forget_stale` removed; `payee_search` applies REG-120. |
| 0.7.130 | 2026-11-16 | SET-090: setting "Play a sound when a transaction is entered" (Register, default off): a short ding when a transaction is saved in a register, new or edited, or entered from a reminder; the sound output starts when the book opens, so the first ding is not late. SET-080 Register list gains it. §21: the freeze lifted for it, released as 0.95.0. No schema change. **API change:** `Settings.entry_sound`. |
| 0.7.129 | 2026-11-15 | REG-070: the today line has no "Today" label (it covered the last amount). CAL-010: an overdue item is white on a solid dark red band, OVERDUE kept; new theme colors `--alert-bg`, `--alert-fg`, 4.5:1 or better in every theme. RCN-080: a click on a row shows its check at once and saves after the double-click wait; checks save in order and none is dropped while one saves; a check no longer reads the account bar or the register again (the register reads its marks when next shown). §21: the freeze lifted for these, released as 0.94.0. No schema change. No API change. |
| 0.7.128 | 2026-11-14 | NFR-080 (#18): open dropdown lists follow the theme on Linux. Checked in WebKitGTK 2.52: the open list is a GTK popup (a window holding a tree view) in the system's GTK colors and font size; the page's CSS and GTK's dark preference do not reach it. The app now loads a GTK style sheet with the theme's option colors, selection colors, and font size whenever the theme, font, or size changes (the font size applies to every GTK list so the popup is sized for it). §23: the known gap removed. No schema change. **API change:** new command `popup_colors`, new type `PopupColors`. |
| 0.7.127 | 2026-11-14 | TAG-010 (#67): New tag… in a tag dropdown makes the tag on Enter, Tab, or leaving the box with a name typed (clicking Save no longer drops it and saves the old tag); a name in use, any case, picks that tag; Esc or an empty box goes back; Save waits for the tag. TAG-010 (#70): a one-line entry's tag held on its category line shows in the Tag box; saving keeps the tag on the transaction only, so "—" clears it and the register agrees. CARD-080 (new, #68): Rows by Category or Tag on a spending card; by Tag one row per tag group (TAG-030), "(No tag)" last when no tag is checked, rows adding up to Total. RCN-080 (new, #69): Reconcile's New opens the register's entry row, Date empty, saved cleared so it comes back checked; double click or Enter opens a listed transaction in its edit, single click still checks; the register's Back to Reconcile and Back resume the session with fresh lists. §21: the freeze lifted for #68 and #69, released as 0.93.0. **Schema change:** 0026 (`spending_card.rows_by`). **API change:** `spending_card_create` and `spending_card_update` take `rows_by`; `SpendingCard.rows_by`, `ExpenseCard.rows_by`, new type `SpendingRowsBy`. |
| 0.7.126 | 2026-11-06 | INV-080 (new, #65): Export CSV… on an investment account's gear menu writes its transactions in a date range (the reports' choices, Year to date first) to the Downloads folder: the register's columns, shares and prices as stored, Cash the running balance. INV-030 (#66): in the entry form, changing Shares or the Amount of a Buy, Sell, or reinvestment works Price per share out again from them (less or plus the commission), six decimals, half-even. RPT-050: CSV text fields are quoted (numbers, percents, dates not), so Calc set to split on spaces keeps "Vanguard Short Term Bond" in one cell; reports and the register export alike. §21: the freeze lifted for both, released as 0.92.0. No schema change. **API change:** new commands `inv_export_csv`, `inv_trade_price`. |
| 0.7.125 | 2026-11-04 | §21: installer names carry no version, so the astryx.tools downloads page links to the latest release and shows its version (it was fixed at 0.90.0); fixes to building and downloading releases are exempt from the freeze. v0.91.0 also given the fixed-name copies. Guide: install by the fixed names. No schema change. No API change. |
| 0.7.124 | 2026-11-04 | REG-085 (new, #64): Move… on the register's context menu moves a transaction to another open checking, savings, cash, or credit card account, unmarked; reconciled, void, and moves to a transfer's other side are refused; undoable. REG-080 lists Move…. §21: the freeze lifted for REG-085, released as 0.91.0. No schema change. **API change:** new command `txn_move`. |
| 0.7.123 | 2026-11-02 | TEST-140 and NFR-010 proven (#52): CI is back on and green on Ubuntu and Windows, first on commit 699a3c5. §16.1 and §17.4 no longer say the workflow is disabled; §23 says it is proven. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.122 | 2026-11-02 | Built for 0.90.0 at Stan's request (before the §21 freeze starts): the Bonds asset class splits into Short-term, Intermediate, Long-term, and International bonds, and four classes are new: US small/mid cap, Emerging markets, TIPS, Municipal bonds (SEC-010, #55; CD defaults to Short-term, bond to Intermediate; existing Bonds become Intermediate). SEC-050 built: a security's class mix (#54), one current mix totalling 100% with two-decimal percents; Asset Allocation splits its value to the cent (POS-020, RPT-180). RPT-200 built as additions to Itemized Categories and Payees (#58): Subtotal by None (one list) and Transactions filters for cleared status and amount range. Class names short (Intl equity, Intermed bonds, Intl bonds) and Asset Allocation's bar names at 45°. RPT-010: money axis labels with "$"; no legend for a graph of one series; date labels without the year, which shows on a second line where it changes, spaced so they never overlap. UI-048: the User's Guide has an index. **Schema change:** 0024 (security rebuilt for the new classes), 0025 (`security_class_mix`). **API change:** `AssetClass` values; `SecurityFields.class_mix`, new type `ClassShare`; `ReportSettings` gains `flat`, `cleared`, `amount_min`, `amount_max`. |
| 0.7.121 | 2026-11-02 | PAY-040 withdrawn: Find/Replace (REG-170) and merge (PAY-030) cover payee cleanup; renaming rules move into MIG-200 [Later]. NFR-080 and §23: open dropdown lists ignoring the theme on Linux (#18) is deferred past 1.0.0, a known gap in 1.0.0, no longer a [1.0] item to prove. TXN-060 stays [Later], not in 1.0.0; issue #53. CAL-060 withdrawn: the month view, day dialog, Due and overdue dialog, and Scheduled Transactions cover week and agenda views. RCN-070 withdrawn: shares as of a date on the Investments screen (POS-040) and lot true-up (MIG-115) cover it. SEC-050 stays [Later], not in 1.0.0; issue #54. PRC-060 withdrawn: a price takes about 31 bytes and is read by security and date; daily prices serve the price graph and performance. LOT-200 withdrawn: the broker reports wash sales and adjusts basis; lot true-up (MIG-115) brings it in. LOT-210 withdrawn: Shares added with the date-of-death basis; a lot sold within a year is dated more than a year back. LOT-220 withdrawn: lot true-up (MIG-115) from the broker's file after the event. LOT-230 withdrawn: the register keeps contributions and conversions; tax software keeps Form 8606 basis. MIG-200 stays [Later], not in 1.0.0; issue #57. RPT-120 withdrawn: Net Worth with Interval None, the Needs attention card, and the reconcile history cover it. RPT-200 stays [Later] as a flat layout and cleared-status and amount-range filters for Itemized Categories and Payees, not a new report (#58). RPT-300 withdrawn: absorbed into BUD-090. BUD-090 stays [Later] with budget reports and a Budget card (#59); its history chart and rollover withdrawn. CLI-090 stays [Later] (#60) with a synced-folder inbox, names by QR code, and encrypted entry files. TEST-160 stays [Later] (#61), narrowed to smoke runs on the packaged build. No schema change. No API change. |
| 0.7.120 | 2026-11-01 | CAT-065 (new): sheltered accounts. Realized Gain/Loss in a tax-deferred or tax-exempt account is left out of category reports, cards, and budgets; money leaving one for your own accounts is income under Retirement Distributions, in place of the transfer lines, with tax withheld added. CAT-060: Retirement Distributions built in. BUD-030: a sheltered account's income and Investment Fees are not in budgets. Tax reports unchanged. **Schema change:** migration 0023 adds the category. **API change:** `SystemCategory` gains `retirement_distributions`; `ReportSettings` gains `budget_lines`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.119 | 2026-11-01 | BUD-060 Graph View screen built (#24): period control, ◀ ▶, a bar per row, left/over/under, period budget edit. Over budget is also said in words and striped. REG-010 (closes #47): each account keeps its scroll position for the session; the first visit shows the newest rows. Guide: Loans and Budgets chapters (UI-048). No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.118 | 2026-11-01 | Audit of the [1.0] requirements (#51). §23 rewritten: what is built and what is not. Status updated. §21: 0.90.0 is the release preview, with a freeze to 1.0.0; 1.0.0 no longer called the first release on real data. Every [1.0][R] requirement accepted by Stan, now [1.0][S] (146). TEST-070: `just check` runs `just trace`; REC-200 cited. TEST-100: migrations 0011, 0012, 0020, 0021 have their own tests. No schema change. **API change:** unused commands removed: `account_balances`, `inv_allocation`, `inv_gains`, `inv_get`, `inv_holdings`, `inv_income`, `inv_performance`, `schedule_get`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.117 | 2026-11-01 | CARD-060 (closes #6): merging a category moves spending cards to the target, listed once, so its spending stays on them; deleting a category or account takes it off every card, with an audit entry for each card changed. A card with tags whose last category is deleted becomes a tag-only card (CARD-070). No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.116 | 2026-11-01 | INS-030: the gear's Customize… reads "Customize <name>…"; New spending card… moves from the insight dialog to the gear. CARD-060: it opens the card's Customize blank, and OK makes the finished card on the insight shown; Cancel makes nothing. No schema change. **API change:** `spending_card_create` takes `accounts`, `categories`, `tags`, `columns`, `insight`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.115 | 2026-11-01 | CARD-070 ([Later] → [1.0], built): spending cards gain a Tags tab (filter; tags with no category list every spending category with a tagged line, scheduled lines included; tag delete and merge follow) and a Columns tab (any of Last Year, Year, Last Month, Month, Monthly Avg, 3 Yr Avg, at least one, fixed order). Last Year is the whole year, same period in its tooltip. ▲/▼ compares Monthly Avg with 3 Yr Avg. CARD-060: a category is listed by the columns shown; empty card text changed. **Schema change:** migration 0022 adds `spending_card.tags`, `spending_card.columns`. **API change:** `spending_card_update` gains `tags`, `columns`; `SpendingCard` gains `tags`, `columns`; `ExpenseRow` gains `last_year`, `same_period`, `last_month`, `three_year_total`, `three_year_avg`, `avg_trend`; `ExpenseCard` gains `columns`, `year_months`, `avg_months`, `avg_since`, `same_period_to`; new types `SpendingColumn`, `AvgTrend`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.114 | 2026-10-30 | REG-036: the foreign amount note replaces a memo QuickFill recalled and left unchanged, instead of following it; a typed or changed memo stays.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.113 | 2026-10-30 | REG-036 (new, closes #50): a foreign amount typed in Payment, Deposit, or a split line ("85 eur") becomes dollars at the rate for the transaction's date, with the original amount and rate in the memo; the book stays USD. SECU-070: currency rate lookup, off until the new setting is on. REG-130 (closes #49): the date warning fires more than 30 days past, was 7. REG-140 (closes #48): `ATM` and `DEP` are not check numbers. REC-110, CAL-030, CAL-010 (closes #46): Enter in the day dialog and the Due and overdue dialog records at once and stays; an estimate goes to the register; Edit on the next occurrence opens the register prefilled; a double click in the day dialog is Edit; the Calendar keeps its month. No schema change. **API change:** new command `fx_convert`; `Settings` gains `currency_lookup`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.7.112 | 2026-10-17 | RPT-050 (closes #40): CSV text cells that start with `=`, `+`, `@`, tab, CR, or `-` plus text get a leading apostrophe so spreadsheets do not run them as formulas; numbers and dates unchanged. RPT-040 (closes #41): Include all dates and Custom with no start no longer fail when the first transaction is after the end (empty range instead), and void transactions no longer set the first date. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.111 | 2026-10-17 | UI-080 (closes #44): Rename Book moves the book's inbox and names copy to the new name (never overwriting a file there) and writes a fresh names copy, so waiting entries are read and `kansha add` checks names right away; the import archive stays. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 0.7.110 | 2026-10-17 | LOT-100 (closes #29): editing a buy or reinvestment whose lot a later specific-ID sale picked no longer fails with "lot N is not an open lot"; the rewritten lots keep their IDs (same holding and source lot), so the pick survives with basis from the new cost. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.109 | 2026-10-17 | RPT-170 (closes #38): Holdings totals leave a holding with no price out of Cost Basis as well as Market Value and Gain/Loss, as the note says; its row still shows its basis. Totals with every holding priced are unchanged. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.108 | 2026-10-17 | CLI-020, CLI-040 (closes #37): an entry without an id gets one made from its file (SHA-256 over the entries as written, without the sender, and the entry's place), not a random one, so the same file shared twice or run twice adds nothing; `kansha add` keeps random ids. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.107 | 2026-10-17 | BAK-030, SET-070 (closes #42): with the stored backup folder missing (drive unplugged, book restored elsewhere), settings changes save instead of failing with "is not an existing folder"; only a newly chosen folder is checked; the Needs attention warning stays until another folder is chosen. The check and the save moved into kansha-core (`settings::store`). No schema change. No API change (doc comment of `settings_set` only).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.106 | 2026-10-17 | LOAN-040 (closes #30): the current balance is what is owed before the next payment; the difference is worked out against the register the day before the next due date and dated today or, when that payment is overdue, the day before it. A loan set up after a payment fell due now gets its reminder and the right first split, instead of no reminder (or an existing one ended). Saving refuses rather than ends the reminder while a balance is owed. No schema change. No API change (doc comment of `LoanSave.current_balance` only).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.105 | 2026-10-16 | POS-040: the Investments column "Price Day Change (%)" is now "Day Change (%)", to save width; saved views keep it (they store the column ID). No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.104 | 2026-10-16 | PRC-040 (closes #39): a downloaded quote in a currency other than USD (CAD, GBp pence, …) is refused and its ticker listed as failed, not stored as dollars; a reply without a currency is accepted as before. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.103 | 2026-10-16 | UI-060 (closes #31, fix 1): no Undo for an investment edit or delete that re-plans the holding's later lot events; undoing only the edited transaction left lots over-sold. The engine refuses an undo whose change audited any other transaction. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.102 | 2026-10-16 | BUD-020: Create Budget… averages the 12 whole months before the current one, not last calendar year. BUD-070: a line before each month; the figure header row in every Show choice; the month ▾ moves to the "Budget" heading and copies every category; the row copy icon's items name the category; each Budget cell has a ▾ (Apply forward, Apply to all, Set from the 12-month average). The month ▾ and row icon menus no longer close on the click that opens them, and both icons take the text color. **API change:** new command `budget_set_average`. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.7.101 | 2026-10-16 | UI-047: About Kansha says "Japanese for gratitude", shows "© 2026 sparsile. MIT License." with a License button for the full text, and gives feedback@astryx.tools. LICENSE holder is sparsile; Cargo, npm, and the installers say MIT. SECU-020: the start screen shows the app and schema versions. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.100 | 2026-10-14 | ACCT-220, LOAN-090: deleting a loan account deletes its terms and payment reminder (the loan's reminder could not be deleted, so the account could not be either); deleting an account with transactions says to delete them first or close it. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.99  | 2026-10-13 | LOAN-025: the payment shows as soon as the terms are typed (new command `loan_payment`); the lender's figure is typed in a field that opens beside "Use the lender's payment figure". Loan screen fields narrowed; a save error clears on the next edit; "the next payment must be due after the opening date" reworded. **API change:** new command `loan_payment`. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.98  | 2026-10-13 | BUD-020: Create Budget… never picks Balance Adjustment. BUD-030: Balance Adjustment counts only when budgeted, never in Everything Else. BUD-070: the row copy icon shows only with Details and Budget; category rows indented under their group. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.97  | 2026-10-13 | §12.5 Budgets built (BUD-010 … BUD-080): budgets, actuals, the Annual View, the Graph View's figures; its screen is next. BUD-030: a month's actual counts every transaction dated in it. BUD-040: over budget in words with ⚠ and a striped bar, never color alone. BUD-050: a new year copies from the nearest held year. BUD-060: whole dollars spread in whole dollars. BUD-070: To Date only in the current year; a row's copy icon copies the month last edited in it. **Schema change:** migration 0021 (`budget`, `budget_year`, `budget_category`, `budget_amount`; audit entity `budget`). **API change:** new commands `budget_list`, `budget_create`, `budget_copy`, `budget_rename`, `budget_delete`, `budget_categories_set`, `budget_year_create`, `budget_set`, `budget_set_period`, `budget_copy_month`, `budget_annual`, `budget_graph`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.96  | 2026-10-13 | §5.4 Loans built (LOAN-010 … LOAN-090). LOAN-015, LOAN-060, LOAN-070, LOAN-090 settled from [R] to [S] as built. LOAN-025: a rate change works the payment out from the balance before the first payment at the new rate. LOAN-030: payment number n settles the payment's rounding, as published tables do; when interest exceeds the payment it is paid alone; payments are numbered back from the next due date; days count between nominal dates. LOAN-060: editing the reminder opens the loan screen, deleting it is refused; Remind me, 7 days ahead; "# left" follows the balance. **Schema change:** migration 0020 (`loan`, `loan_rate`, `loan_other`; audit entity `loan`). **API change:** new commands `loan_get`, `loan_preview`, `loan_save`; `ScheduleRow` gains `loan`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.95  | 2026-10-13 | UI-048: Help > User's Guide, above About Kansha, opens the bundled Kansha User's Guide (`src-tauri/help/kansha-guide.pdf`, a bundle resource) in the PDF viewer; the status bar says why if it cannot. The guide's Markdown chapters are in `guide/chapters/`, built by `just guide` (pandoc, typst; layout from the Astryx guide). §21 and the release checklist §5: rebuild the guide before a release. No schema change. **API change:** new command `help_open_guide`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.94  | 2026-10-13 | New §12.5 Budgets (BUD-010 … BUD-090), from Stan and Quicken 2013 (`devdocs/budget-plan.md`): several named budgets by year, one amount per category and month; Budget menu with Create Budget… (categories used in the last 12 months, last year's monthly average); gear with Select categories, Copy, Edit name, Delete, Create (Budget reports [Later]); expenses-only summary band; Graph View (Monthly, Quarterly, Yearly with ◀ ▶; Quarter and Year to date; Last 3 and 6 months) with bars against the period's budget; Annual View (Details, Budget, Balance, Actual; To Date and year columns; month and row copy); Everything Else row; Total row; prompt to create a missing year. RPT-300 keeps only the reports. Requirements only; not built. Schema change and API change to come with the build.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.7.93  | 2026-10-13 | New §5.4 Loans (LOAN-010 … LOAN-090): loan terms on a Loan/Mortgage account (type, opening date, original balance, rate history, length, compounding daily/monthly/semi-annually, seven payment frequencies, current balance, payment, Other lines, extra principal); rate per payment (1 + r/m)^(m/p) − 1; payment computed or typed; each payment split from the register balance, daily compounding by actual days (actual/365); current balance set by an Opening Balance transaction dated today; a loan-owned reminder whose line amounts are computed per occurrence; amortization table. REC-200 moves from [Later] to [1.0]. ACCT-020 no longer says balance-tracking only. D-190 decided (`rust_decimal` `maths`). Requirements only; not built. Schema change and API change to come with the build.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.92  | 2026-10-12 | §21: release installers are built on GitHub. New `.github/workflows/release.yml`: a pushed `vX.Y.Z` tag fails unless it matches the version in `package.json`, `tauri.conf.json`, and `Cargo.toml`, then makes a draft release `vX.Y.Z` and attaches the `.deb` (ubuntu-22.04) and the NSIS installer (windows-latest, NASM for the vendored OpenSSL); run by hand, it builds both as workflow artifacts with no release. No tests in the workflow. Actions pinned by commit. `tauri.conf.json` drops the AppImage target. Release checklist §5 and §7: tag, push, and Publish through `/ship`. `ci.yml` stays disabled. Issue #22. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.7.91  | 2026-10-12 | CLI-030: `kansha add` amount and split line questions take sums (REG-035 grammar); `=` works the sum out in place; Enter on a sum shows the total and takes it; a split line's sum before its category has no spaces. Files and `kansha add <entry>` keep plain amounts. REG-035: `$-5` reads as `-$5`. rustyline gains its `custom-bindings` feature (no version change). Issue #21. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.90  | 2026-10-12 | RPT-050: Save PDF works on Windows through WebView2's PrintToPdf: chosen orientation, backgrounds printed, no header or footer, saved to Downloads and opened (issue #13). macOS still returns an error. §16.3 R4: new Windows-only deps `webview2-com =0.38.2`, `windows-core =0.61.2` (already in the build through wry). CONVENTIONS §3: workspace lint `unsafe_code` is now `deny`, not `forbid`; the Windows PDF module alone allows `unsafe` for WebView2's COM calls. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.89  | 2026-10-12 | CLI-040: Kansha watches the open book's inbox and reads it when files arrive, so the status bar note and count change without a click in the window; reading on focus stays. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.88  | 2026-10-12 | CLI-020: every split line has its amount; the line that took the rest is withdrawn (files and `kansha add`). CLI-030: in `kansha add` a split line is its amount and category at once, or the amount alone, after which its category is asked. `kansha help` says to quote names with spaces. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.87  | 2026-10-12 | CLI-040: the review list focuses the first ready entry's Approve and moves on after each approval or rejection; account and category boxes in the review row complete names as REG-030 does; with no entries left, Later becomes Close. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.86  | 2026-10-12 | CLI-040: Approve and open opens the split for editing with its lines showing; when that edit ends the review list opens again if entries are still pending. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.7.85  | 2026-10-12 | CLI-040, UI-060: Undo undoes approving a reviewed entry (transaction removed, entry pending again). CLI-040: the review list opens by itself only when the book opens with entries pending; entries arriving while the window is open change the File > Review entries… (n) count and a status bar note. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.84  | 2026-10-12 | CLI-020: `kansha run` also takes `today`, `yesterday`, and the book's date format, as `kansha add` does; both write dates out as `2026-10-12` before the inbox. CLI-040: a plain entry is edited in its review row; a split is edited after approval (Approve and open opens it in the register). No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.7.83  | 2026-10-12 | CLI-020: one split line per entry may leave out its amount and takes the rest (total, tax, items, last category). CLI-030: `kansha add` with no entry asks field by field, checks each answer at once against the names copy, shows the amount left after each split line, completes names with Tab, and keeps no history file. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.82  | 2026-10-12 | CLI-030: `kansha add` and `kansha run` check category and account names against a plain-text names copy beside the book (`<book>-names.txt`): case ignored, a unique last part resolves, an unknown or ambiguous name is an error listing close matches and saves nothing; with no copy, names are not checked and the answer says so; review still checks against the book. CLI-080: the copy is written each time the book closes and at each Export names for phones…. CLI-060 lists the copy as known plain-text exposure (names only). No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.7.81  | 2026-10-12 | §14.3 rewritten as Command line and file entry, CLI-010 … CLI-090, now [1.0] (CLI-090 phone app [Later], a stub): spending entries only, splits and refunds included, in the `kansha-entries 1` format; `kansha add` / `kansha run` and File > Import entries… write to an inbox beside the book with no key; entries are reviewed outside the ledger before they count; IDs stop a file being entered twice; File > Export names for phones… writes `kansha-names 1` (expense categories and spending accounts). D-150 withdrawn (no secret file); D-160, D-170, D-180 decided. MIG-200 matching covers approved entries. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.7.80  | 2026-10-12 | RPT-205: a new Itemized Categories or Itemized Payees report starts with Transfers off (was on); Customize turns them on. Saved reports keep their choice (one saved without it still includes them). The tax reports keep counting transfers mapped to a tax line (an IRA distribution, CAT-050). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.7.79  | 2026-10-12 | ACCT-030: a new Donor Advised Fund account defaults to Tax-Exempt (was Taxable), so its income and grants stay out of the tax reports; the deduction is the contribution into it. Existing accounts keep their setting (change it in Edit account details…). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.7.78  | 2026-10-12 | RPT-020: on a Categories tab (a report's Customize, a spending card's Customize…), ticking or unticking a category does the same to its subcategories at every depth; each can then be changed on its own. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.77  | 2026-10-12 | BAK-070: restoring another book's backup is easy to mistake for getting that book back, but it replaces the open book's data under the open book's name. The warning is now boxed and bold, pulses three times as it appears (not with reduced motion), and says to open the other book first (File > Open…) to restore it instead; the Restore button reads "Replace" and the open book's name, and is enabled only once a box confirming the replacement is ticked. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.76  | 2026-10-12 | UI-085 fix: Carry stopped with "account … is closed; reopen it to change its transactions" when a closed account had a balance on the carry date, and the copy's files were removed. The carried Opening Balance entry now goes into a closed account, which stays closed. With either Carry and closed accounts dropped, a closed account with money or shares on the carry date is now kept, so its balance carries (it was dropped, and its balance lost). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.75  | 2026-10-12 | UI-085: the carry date defaults to the last day of the previous year (was today), for both Carry choices. Each Start with and Balances tooltip ends with when to choose it (Standard: start fresh by hand with a category list you can update; Copy: a new book for a new year, or a practice book; Zero: a practice book or a fresh start; Carry: at year end, from balances alone; Carry and keep: once the new year has begun), and the Carry tooltips say to enter the last day of the year being closed; Copy closed accounts says to turn it off to leave long-closed accounts behind. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.7.74  | 2026-10-12 | UI-085: the carry date is on its own line ("Carry date:") under the Carry choice made, and gone with Zero; the choices read Carry each balance and Carry, and keep transactions after the carry date, in the dialog and the spec alike; Year-End Copy is written "year-end copy". The spec names investment actions in sentence case as the register does (0.7.71): Shares added, Cash in, Cash out, Roth conversion, Conversion in (INV-070, UI-085, and the lot CSV and QIF import notes). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.7.73  | 2026-10-12 | Wording check, part two. CONVENTIONS §6 Wording covers every label (dialog titles, headings, field labels, options, context menus, tabs, tooltips, placeholders), keeps Title Case for the menu bar, report names, and report and portfolio column headings (as Quicken), and is checked by `src/lib/labelCase.test.ts`. Labels changed to match: REG-170 field Cleared status; the schedule dialog's Transaction type; SEC-060 graph choices Market value and Price history (and the graph's series name); ACCT-240 the list's Net worth line and the Assets & debt section name; SET-080 "Show cents in account bar balances"; the undo label Replace all. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.7.72  | 2026-10-12 | Wording check. CONVENTIONS §6 gains a Wording rule: buttons, dialog titles, headings, and context menus in sentence case (menu bar stays Title Case), checked for buttons by a test; UI messages are sentences, engine messages lower case. Buttons and titles changed to match (Clear all, Select all, Replace all, Add row, Reset view, Download prices, Security details, Manage saved reports, Find and replace, Edit account details…, and others); Customize view's Add/Remove match the other pickers (Add ›, ‹ Remove). Invalid entries say "Enter a valid …". Engine messages say "line" not "posting", "void" not "voided", "cannot" not "can't", "more than zero" (the reconcile statement-item message, 0.7.71); in-progress reconcile says "resume or abandon it"; reconcile amount examples read "like 1,234.56". REG-170, SEC-060, PRC-040, POS-040, and RPT-020 text updated. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.71  | 2026-10-12 | Second nomenclature check. RCN-020: a cash account's reconcile lists are Amounts spent and Amounts received, an investment account's Cash out and Cash in; a credit card's interest is entered with the memo Finance charge (was Interest), and the form's messages say Finance charge. The engine's statement-item message names finance charges. INV-030: the investment register's Action names are in sentence case like the rest of the app (Cash in, Shares added, Transfer in, Roth conversion, …). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.70  | 2026-10-12 | Quicken nomenclature check. REG-010, REC-300, REC-065: a loan or other liability names its directions Increase and Decrease (0.7.69 had Increase and Payment); a cash account Spend and Receive (was Payment and Deposit). The entry row's "not both" and "valid amount" messages use the account's names. RCN-020: a bank account's payments list is Payments and checks; a credit card's interest box is Finance charges. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.7.69  | 2026-10-12 | REG-010, REC-300, REC-065: as in Quicken, a loan or other liability names its two directions Increase and Payment (was Charge and Payment), an other asset Decrease and Increase (was Payment and Deposit); credit cards keep Charge and Payment. Applies to the register, the schedule dialog and list, and the average choice. The engine's average errors say "amounts" instead of "payments". No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.68  | 2026-10-12 | REC-065: the schedule dialog's "Average of past payments" names the transaction type for the account and type chosen: payments, deposits, charges, cash outs, cash ins (with "of the last N …", its tooltip, and the message when N is missing). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.67  | 2026-10-12 | REC-300: the schedule list's Method names the transaction type for the schedule's account, as the schedule dialog does: Charge or Payment for a credit card, loan, or other liability; Cash out or Cash in for an investment account. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.66  | 2026-10-12 | REG-010: loan and other liability registers label their amount columns Charge and Payment too. The schedule dialog's Transaction Type names its two choices for the chosen account: Payment/Deposit, Charge/Payment for a liability, Cash out/Cash in for an investment account (stored values unchanged). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.65  | 2026-10-12 | REG-010: a credit card register labels its amount columns Charge and Payment (was Payment and Deposit), in the grid header, entry row, and amount messages. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.7.64  | 2026-10-12 | UI-085: a carried lot's Shares Added memo names its acquired date ("Opening Balance, acquired 2019-03-04"), as the register shows the carry date. A Zero or Carry copy of a book with imports no longer fails a foreign key (the audit log named its import batches). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.63  | 2026-10-12 | UI-085: a copy with Carry carries each investment lot open on the carry date (open shares and basis as Shares Added on that date, original acquired date kept; closes #14). New Balances choice *Carry and keep later transactions* (Year-End Copy, closes #15): transactions after the carry date are kept, later lot events point at the carried lots, reconciliations and occurrences after the date stay, a closed account with a kept transaction stays. Tooltips on every Start with and Balances choice. NFR-040: `just perf` times the investment register (2,500 rows) and a Year-End Copy of the large book (closes #12). No schema change. **API change:** `CopyBalances` gains `carry_keep`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.62  | 2026-10-11 | REG-170: Find/Replace… moves from the File menu to the Edit menu, after Find. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.61  | 2026-10-11 | REG-170: undoing a Replace All also deletes the tags, payees, and categories it created. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.60  | 2026-10-11 | New REG-170 Find/Replace (closes #17): File > Find/Replace… finds register rows by field (Amount, Category, Check #, Cleared Status, Date, Memo, Payee, Tag) and comparison, several rows joined by one Or/And, optionally within splits; Replace All sets one field on the checked rows, one confirmation for a date change or reconciled rows, bulk backup first, audited. UI-060: one Undo puts back a whole Replace All. BAK-020: Find/Replace is a bulk operation. No schema change. **API change:** new commands `find_transactions`, `replace_transactions`; new types `FindQuery`, `FindCondition`, `FindField`, `FindComparison`, `FindJoin`, `FindSort`, `FindResult`, `FoundRow`, `FoundKey`, `ReplaceSpec`, `ReplaceResult`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.59  | 2026-10-11 | TAG-030: one rule for a line with several tags: its tag set ("Trip, Work") is its group, in Tax Summary, the comparison reports (was the first tag by name), and the itemized reports. RPT-205: Itemized Categories and Itemized Payees can subtotal by Tag, then category (payee). §23 missing list updated. No schema change. **API change:** `ReportSettings` gains `by_tag`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.58  | 2026-10-11 | UI-050: the shortcuts are Ctrl+N, Ctrl+Z, and Ctrl+F only; Ctrl+F (new, Edit > Find) puts the cursor in the Search box. §23 missing list updated. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.7.57  | 2026-10-11 | UI-030 withdrawn (closes #9): no account view tabs; the Calendar (one account, projected balance) and the Reconcile view's history cover them. §23 missing list updated. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.56  | 2026-10-11 | SET-070: the saved window size is measured the way it is set (on Linux GTK's window size, not the whole window with its decoration shadow), so the start and working windows no longer grow at every opening (#16); a saved size is cut to the screen's free area. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.55  | 2026-10-11 | CAL-040: the Calendar's Account list offers only open Checking, Savings, Cash, and Credit Card accounts (money market, investment, loan, and other accounts left out), so a chosen account always has a projected balance (CAL-050); the bar puts the account list (no label word) and Projected balance left, the month centered (off center only when a side needs the room), Show entered transactions right. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.7.54  | 2026-10-11 | POS-040: Gain/Loss % column (gain ÷ cost basis; totals count priced equities only; sales use realized gain), not in a new view's columns; a heading sorts equities, lots, and sales by its column, ascending then descending, kept per view. No schema change. **API change:** `inv_portfolio` takes `sort` (`PortfolioSort`, `PortfolioColumn`); `PortfolioLot`, `PortfolioSale`, `PortfolioPosition`, and `PortfolioTotals` gain `gain_percent`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.7.53  | 2026-10-11 | UI-085 built: File > New… starts Empty, with Standard categories, or as a copy of the open book (balances Zero or Carry on a date, closed accounts copied or dropped); the start screen offers Empty and Standard. Details of the copy added to UI-085. No schema change. **API change:** `book_new` and `book_setup` gain `contents` (`NewBookContents`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.52  | 2026-10-11 | P-06 settled: the Standard categories list (UI-085) is the data file `crates/kansha-core/data/standard-categories.toml`, 87 categories with kinds, tax-related flags, and tax lines; built-in categories not repeated. Tax refunds are an income category (Tax Refund:Federal, Tax Refund:State). Applying it is still to be built with UI-085. No API or schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.51  | 2026-10-10 | REG-030: a short date is written out in full (year from today) on leaving the register Date, schedule start/end, occurrence date, and filter From/To fields. The Category field fills in the one category name that fits the path level being typed, Quicken style. No API or schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.7.50  | 2026-10-10 | REG-035 (new): amount sums with `+ - * /` in register Payment, Deposit, and split amounts; `=`, leaving the field, or Enter works them out in Rust, rounded half-even; negative Payment/Deposit is an error. No schema change. **API change:** new command `amount_eval`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.49  | 2026-10-07 | RPT-190: Cash flow is an option on Income/Expense by Category and by Payee: a TRANSFERS section lists money moved to or from accounts not chosen; transfers between chosen accounts are left out. D-90 decided. No schema change (saved reports without the option read as off). **API change:** `ReportSettings` gains `cash_flow`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.7.48  | 2026-10-07 | RPT-120 (Account balances/status) moves to [Later]: Net Worth (RPT-110) with Interval None and chosen accounts covers it (D-90). RPT-200 (Transaction report) moves to [Later]: Itemized Categories and Payees (RPT-205) and the search box (UI-070) cover it. No API or schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 0.7.47  | 2026-10-07 | REG-130: the date warning fires only for a date more than 7 days before today or more than 30 days after it (was any past date, or more than a year ahead), so a slightly late entry is not warned about and a wrong-year typo is. No API or schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.7.46  | 2026-10-06 | UI-085 (new): File > New… starts a book Empty (built-in categories only), with Standard categories, or as a copy of the open book without transactions (balances zeroed or carried as reconciled opening balances; closed accounts copied or dropped; investment holdings not copied). P-06 (new): the Standard categories list, to be drafted. Not built. No API or schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.45  | 2026-10-06 | REC-050: the schedule dialog no longer offers the weekend rule; new schedules have none, one already set is kept. The dialog's How often, Ends, and Entering sections become one Scheduling section, End, Remind days, and Mode on one line. No API or schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.7.44  | 2026-10-06 | REC-060, REC-065: the schedule dialog's "Amount is an estimate" checkbox is replaced by an Amount choice, Fixed or Average of past payments; old estimated splits and auto-entry schedules keep "Estimate (confirm each time)". Existing estimated, one-line, Remind schedules average their last 3 payments. **Schema change:** migration 0018 (data only: sets `average_of` = 3 and the amount to the average, 0.00 without payments). No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 0.7.43  | 2026-10-06 | New REC-065: an estimated, one-line, Remind schedule may take its amount as the average of its last N payments (default 3; fewer if fewer; 0.00 before the first), worked out again on save, entry, and edits, voids, deletes, or undos of its payments. REC-110: Enter's register path written down; a cash in or out of an investment account opens the investment register with it selected after entering. §18 notes `schedule.average_of`. **Schema change:** migration 0017 (`schedule.average_of`). **API change:** `ScheduleFields` gains `average_of`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.42  | 2026-10-06 | New CARD-070 [Later]: spending card averages over several years (a longer average beside this year's, ▲/▼ between them), with its open points; not designed or built. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.41  | 2026-10-06 | SET-070, SECU-020: the main window keeps a start page size and a working size for each screen resolution, in logical pixels, saved as the user resizes and on close, and fitted to the screen; its place is no longer kept. The config file's `window` is replaced by `window_sizes` (an old one is ignored). No schema change. **API change:** commands `window_save` and `window_restore` replaced by `window_mode`; new type `WindowMode`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.40  | 2026-10-06 | CARD-010: the Net worth card (now double width) lists each account group (Banking, Credit, Investments, Retirement, Assets, Liabilities, Other; those with an account), then Net worth, at December 31 of the last two years and today, money owed negative; it replaces the Cash and bank, Investments, Other assets, and Liabilities lines. No schema change. **API change:** `CardData` drops `cash`, `investments`, `other_assets`, `liabilities` and gains `years`, `groups` (new type `GroupBalances`), `net_worths`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.7.39  | 2026-10-05 | CARD-060: spending cards count past and scheduled transactions: Year and Month (renamed from YTD Expenses and MTD Expenses) run through the end of this month and add this month's pending scheduled occurrences (overdue ones from earlier months left out; an entered one counts once); Monthly Avg follows Year. A figure's tooltip says how much is scheduled. The heading adds "– Includes past and scheduled transactions". No schema change. **API change:** `ExpenseRow` gains `scheduled`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.38  | 2026-10-05 | CARD-060: a scrolling spending card shows two arrows at each faded edge, a third and two thirds across, about a capital letter high, in place of one small centred arrow. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.37  | 2026-10-05 | CARD-060: a spending card shows at most "Rows shown on spending cards" rows (Settings > Interface, 3–50, default 10); more scroll between a fixed header and Total with no scrollbar, a faded edge, and a faint pulsing arrow toward the hidden rows (a click scrolls a page); "Rows 1–10 of 24" under the table, clicked, shows every row. No schema change. **API change:** `Settings` gains `spending_rows`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.36  | 2026-10-05 | CARD-060: the Auto Expenses card becomes spending cards: any number, each with its own name, accounts, and spending categories (income categories can no longer be chosen). New spending card… in the insight dialog (INS-030) makes one; the card's gear has Customize… (now with a Name field) and Delete card…, which takes it off every insight. CARD-040: a spending card's ID is `spending:<id>`. **Schema change:** migration 0016 adds `spending_card`, turns the Auto Expenses settings (`auto_accounts`, `auto_categories`) and the card ID `auto_expenses`, where used, into the spending card "Auto Expenses", and lets the audit log record spending cards. **API change:** new commands `spending_card_list`, `spending_card_create`, `spending_card_update`, `spending_card_delete`, `spending_card_data`; new types `SpendingCard`, `SpendingCardId`; `auto_expenses` removed; `Settings` loses `auto_accounts`, `auto_categories`; `AuditEntity` gains `spending_card`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.35  | 2026-10-05 | CARD-060: a chosen category with no transactions this year is left off the Auto Expenses card; with none left, the card says "No spending this year in the chosen categories." UI-025: the history starts at the startup screen (SET-060), not Insights. No schema change. **API change:** `ExpenseCard` gains `chosen`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.34  | 2026-10-05 | New UI-025: Back and Forward arrows at the left of the navigation bar walk the screens visited (accounts, Insights tabs, Manage tabs, searches, report and panel windows). A docked window is brought to the top; a closed one reopens, a report with its last settings. Tooltips name the destination; dimmed when there is nowhere to go. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.7.33  | 2026-10-05 | RPT-210 headings: two lines under the title, colons lined up, with the Date range and Compare to texts and their dates; the range column headed with the Date range text; the average column "Avg spending" over the Compare to text, shortened ("Last 4 qtrs"; months spelled out). CSV: the two lines under the title. Last year against last year compares to the year before (2025 against 2024), not to itself. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.32  | 2026-10-05 | New RPT-210: Current Spending vs. Average Spending by Category and by Payee, under a new Reports > Comparison menu; builds RPT-040's comparison to prior periods. Compared periods end on the range's last day; for Custom dates, the whole periods before today's. Headings show the dates. RPT-040: the comparison reports' own date presets, with new Current week (week to date) and Last week, which follow SET-030's first day of the week. No schema change (report settings are JSON). **API change:** `ReportKind` gains `compare_category`, `compare_payee`; `DatePreset` gains `week_to_date`, `last_week`; new types `CompareTo`, `CompareGroup`; `ReportSettings` gains `compare`, `compare_group`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.31  | 2026-10-05 | New CARD-060: the Auto Expenses card lists the categories and accounts chosen with its gear's Customize… (Accounts and Categories tabs), each category on its own, with YTD, MTD, and monthly average (YTD over the months begun this year, as Quicken) and a Total row. CARD-040 names it. No schema change. **API change:** new command `auto_expenses`; new types `ExpenseCard`, `ExpenseRow`; `Settings` gains `auto_accounts`, `auto_categories`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.30  | 2026-10-05 | ACCT-240, SET-080: new Interface setting "Show cents in Account Bar balances" (default on); off, the account list's balances, section totals, and net worth are whole dollars, rounded half-even in Rust. New REG-160: warn when a line, split lines included, is in the top-level Uncategorized category (default on). REG-150's setting is labelled "Ask before saving changes to an existing transaction". No schema change. **API change:** `Settings` gains `account_bar_cents`, `warn_uncategorized`; `EntryWarning` gains `uncategorized`; `account_balances`, `section_totals`, `net_worth` return the account bar's figures.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.7.29  | 2026-10-05 | SET-030: dates in error messages from the engine show in the user's date format, not ISO (dates in file names and timestamps are left as they are). MIG-100 done and P-02 closed: the import result and the existing reports verified the import; no matching report layouts. D-70 decided: 6 decimal places, confirmed by the real import. D-80 decided: no parallel run; Kansha only since 2026-10-01, Quicken kept as a reference. D-130 decided: synthetic data ended 2026-10-01. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.28  | 2026-10-05 | INV-070, RPT-140: the Tax Summary by Category lists a Roth conversion's taxable part under INCOME, as Roth conversion [Roth IRA name], instead of under TRANSFERS. Tax Schedule and other Subtotal by choices unchanged. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.27  | 2026-10-05 | MSRV raised from 1.85 to 1.93: the pinned `specta` and `tauri-specta` `2.0.0-rc.25` (D-120) no longer build on 1.85; `specta` uses `fmt::from_fn` (stable in Rust 1.93) and `tauri-specta-macros` resolves `darling` 0.23 (Rust 1.88). Checked with `cargo +1.93 check --workspace`. The release checklist's MSRV check uses 1.93. Let-chains are now allowed; clippy (`collapsible_if`) rewrote 27 nested `if let` blocks as let-chains, with no change in behavior. Pins chosen under 1.85 (`age`, `zip`, `ureq`) stay. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.7.26  | 2026-10-04 | CARD-030: the Needs attention card's first line starts "As of 2:32 PM:", the local time the checks ran. Accounts reconciled: an account is named only if it has a transaction dated after its last reconcile (any, if never), replacing "used in the last year". No schema change. **API change:** `Attention` gains `as_of`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.25  | 2026-10-04 | CARD-030: the Needs attention card shows only problems, each with what to do, or "No problems found. 10 checks passed."; "Show checks" lists every check. New checks: changes from before Kansha was started with no backup after them (replaces the last backup's date), the last backup not checked at startup or failed (Verify backup… no longer counts), overdue reminders, accounts not reconciled in 60 days, transactions in Uncategorized, investment cash below zero. A backup folder not chosen is now a notice. BAK-080: the check at startup is recorded apart from Verify backup…. No schema change. **API change:** `attention` returns `Attention` (`checks`, `notices`; new types `AttentionCheck`, `Notice`; `CheckLine` removed; `CheckKind` values changed); `BackupStatus` loses `verified_path`, `verify_error`, gains `startup_checked_at`, `startup_path`, `startup_error`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.24  | 2026-10-04 | CARD-030: the Needs attention card lists every check on its own line with its result (Security prices, Old uncleared transactions, Backup folder, Last backup, Backup verification, Database integrity), ⚠ and words for a problem, "All clear." gone. The card loads only on an insight that shows it, and the integrity check runs once per opened book, then its result is kept and replaced by each backup's snapshot check and File > Integrity Check (the cards no longer wait about 1.8 s for it on the large book). BAK-080: right after unlocking, the book's last backup is fully checked in the background with the passphrase just typed; the result is recorded in the book. No schema change. **API change:** new commands `attention`, `backup_verify_latest(passphrase)`; `CardData.warnings` and `CardData.backup` removed (`Warning`, `WarningKind` replaced by `CheckLine`, `CheckKind`, `Finding`); `BackupStatus` gains `verified_path`, `verify_error`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.7.23  | 2026-10-04 | New CARD-050: the Net worth over time card (was "Net worth, last 12 months", CARD-040) shows 1, 2, or 5 years and can fit its axis to the data; both are book settings (`trend_years`, `trend_fitted`). NFR-040: balances on many dates are read in one pass per account; on the large book (100,000 transactions, 20 years) Net Worth by month went from 10.2 s to 0.11 s, the cards from 2.6 s to under 2 s. No schema change. **API change:** new command `net_worth_trend(years, fitted)`; `CardData.trend` removed; `Settings` gains `trend_years`, `trend_fitted`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.7.22  | 2026-10-04 | **INS-040 withdrawn**: a single insight can no longer be a navigation bar button; only Insights (`tools.insights`) can. UI-020 updated. A saved bar that still holds an insight (`insight:N`) drops it. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.21  | 2026-10-04 | No more "home" or "dashboard" names. §12.3: **DSH-010 … DSH-040 renumbered CARD-010 … CARD-040** (DSH-010 → CARD-010, DSH-020 → CARD-020, DSH-030 → CARD-030, DSH-040 → CARD-040); older entries here and migration 0014 keep the old IDs. CARD-040, INS-010: a new book's first insight is named "Status". INS-010: Insights is in Tools > Insights and can be put on the navigation bar; the nav bar item's stored ID is `tools.insights` (was `home`; a saved bar that still holds `home` drops it). **Schema change:** migration 0015 renames the insight 0014 made from "Dashboard" to "Status", unless renamed already or another insight is named "Status". No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.7.20  | 2026-10-04 | Names follow Insights, not the old fixed dashboard. §12 is "Reports and Insights"; §12.3 is "Household cards (was Dashboard)"; the DSH IDs stay. Text that said the dashboard warns now names the Needs attention card; the Settings look-ahead is "Due soon". Code: `reports/dashboard.rs` → `reports/cards.rs` (`card_data`, `CardData`); the view ID `dashboard` → `insights`; `src/lib/dashboard/` → `src/lib/insights/`. A new book starts on `insights`; a book still set to `dashboard` opens Insights as before (unknown startup values fall back to it). Nav bar items keep their stored ID `home`. No schema change. **API change:** command `dashboard` → `card_data`, type `Dashboard` → `CardData`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.19  | 2026-10-04 | TEST-070, TEST-090, TEST-150 built: `just trace` lists [1.0] engine requirements no test cites (INT-050 exempt: no caches exist); report snapshots (`insta`) of Net Worth, Capital Gains, Income/Expense, Tax Schedule, Tax Summary, Holdings, and Investment Income on the sample book for 2025, reviewed with `just snap-review`; `just cov` measures engine coverage (`cargo-llvm-cov`). §21 points to the new `devdocs/release-checklist.md`. §23 updated. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.18  | 2026-10-04 | New §14.3 Command line entry, **CLI-010 … CLI-070** [Later], under discussion: a limited command set (first: add a transaction) in a defined grammar; one-shot with a secret read from an owner-only file, or in the background from the tray; command entries are unverified, outside the ledger, until approved at the next sign-in; write-only, off by default, audited. New open decisions D-150 … D-180. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.17  | 2026-10-04 | UI-010: the Accounts button becomes a bar as wide as the panel; its triangle opens (kept open) or closes the panel, the rest drops the account list down while the panel is closed, the gear sits inside at its right. "Keep open" removed. The panel and drop-down slide open and shut; the panel stops level with the sheet. RPT-040: no line between the Date range groups.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.16  | 2026-10-04 | New §12.4 Insights, **INS-010 … INS-040**: the Home view is renamed Insights (navigation bar, new Tools > Insights after Investments, startup choice); one tab per insight in the title band; the gear offers Customize…, Create new insight…, Move left, Move right, Delete insight…; a new dialog modelled on Edit > Navigation Bar (Name, Available cards, the insight's cards, Add, Remove, Up, Down) replaces Customize dashboard; each insight can be a navigation bar button. DSH-040: the dashboard is the first insight. UI-020, SET-060 updated. **Schema change:** migration 0014 (new table `insight`; the setting `dashboard_cards` becomes the insight "Dashboard" and is removed; `audit_log` rebuilt to accept entity `insight`). **API change:** new commands `insight_list`, `insight_create`, `insight_update`, `insight_delete`, `insight_move`; new types `Insight`, `InsightId`; `Settings` loses `dashboard_cards`; `AuditEntity` gains `insight`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.15  | 2026-10-04 | RPT-040: Date range dropdown in groups split by a line (Include all dates; Monthly, Quarterly, Yearly; to date; Last … and Custom dates). Monthly, Quarterly, Yearly (Tax Schedule only, RPT-145) pick one period from a second dropdown: 13 months, 5 quarters, or 5 years, the current one first; a saved report keeps its period. This month, This quarter, This year no longer offered; saved reports using them still open. No schema change. **API change:** `DatePreset` values `monthly`, `quarterly`, `yearly`; new command `report_period_choices`, new type `PeriodChoice`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.14  | 2026-10-03 | Tax reports closer to Quicken, step 4 (`devdocs/tax-reports-design.md` §4.8–4.9). RPT-140: Tax Summary Subtotal by Category (default), Tax line, Account, Payee, Tag, Month, Quarter, Year, or none; no INCOME/EXPENSES/TRANSFERS sections except by Category. Subtotal by and Sort by on the report bar; column headings sort. New Tax Summary reports default to Last year, Account/Date; saved ones keep theirs. No schema change. **API change:** `ReportSettings.tax_group`, new type `TaxGroup`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.13  | 2026-10-03 | POS-040: an expanded account row keeps its rolled-up Cost Basis, Market Value (cash included), Gain/Loss, Day Gain/Loss, and Day %. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.7.12  | 2026-10-03 | RPT-020: saved report folders: one level, one folder per report, a permanent "Unfiled" folder where new saved reports go; Reports > Saved Reports lists folders as submenus of their reports, then Manage Saved Reports… (folder toggles; Open, Create folder, Move to folder, Rename, Delete). SECU-020: the passphrase window is 520×760, with more space above the mark. **Schema change:** migration 0013 (new table `report_folder` with "Unfiled" as ID 1; `saved_report.folder_id`, table rebuilt; `audit_log` rebuilt to accept entity `report_folder`). **API change:** new commands `saved_report_move`, `report_folder_list`, `report_folder_create`, `report_folder_rename`, `report_folder_delete`; new types `ReportFolder`, `ReportFolderId`; `SavedReport` gains `folder`; `AuditEntity` gains `report_folder`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.7.11  | 2026-10-03 | RPT-205: Itemized Categories and Itemized Payees use the compact layout (RPT-145): INCOME, EXPENSES, and TRANSFERS shaded, group totals on the heading lines (no closing "Total" lines), overall total kept. RPT-020: Totals on group heading on by default for them too; a saved report is headed by its name; a report from the Reports menu replaces the menu's open copy of it (asking to save changes first), and a saved report opened again replaces its open copy. No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.7.10  | 2026-10-03 | INV-010: a reinvested dividend may name no security; it is reinvested in the cash (no shares or lot; cash in, Dividends out). Reinvested capital gains still need one. INV-030: the investment form writes a date typed without its year out in full when the field is left; the register's Amount shows what a reinvestment reinvested (the cash balance is unchanged); the entry form's buttons are Enter/Next, Enter/Done, Cancel, Reset (Enter in a field no longer saves), and the register scrolls to its bottom after a new transaction. Menus (`UI-conventions.md`): Tools > Investments opens the Investments view (until now only a nav bar button). **Schema change:** migration 0012 (`investment_txn` rebuilt: `reinvest_dividend` may have no security, and then no shares). No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.7.9   | 2026-10-03 | INV-010: a dividend may name no security, when the account's cash (a settlement fund) paid it; it goes to Dividends and the income report's no-security row. MIG-020: Quicken's `Div` with no security imports as such a dividend, not misc income. SECU-020: the start screen drops the 感謝 *kansha* before the meaning; the mark is nearly twice its old size, and the passphrase window is 520×860. **Schema change:** migration 0011 (`investment_txn` rebuilt: `dividend` may have no security). No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.8   | 2026-10-03 | CAT-050: Tools > Categories > Set tax lines from QIF… is removed; it was a one-time tool for categories made before the import set tax lines (0.7.4), and has been run on the production book. No schema change. **API change:** commands `tax_lines_from_qif_preview` and `tax_lines_from_qif_apply` and types `TaxLinePlan`, `TaxLinePlanItem`, `TaxLinePlanStatus` removed.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.7   | 2026-10-03 | UI-047: Help > About shows the 感謝 mark and meaning, app and schema versions, a description, and kansha@sparsile.org. SECU-020: the passphrase screen opens in a small window with the mark, growing to working size when the book opens. The app is version 0.8.0. No schema change. **API change:** new command `schema_version`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.7.6   | 2026-10-03 | New INV-070: Roth conversion, in cash or in kind, from a traditional IRA or 401(k) into a Roth IRA, with optional nontaxable part and federal and state tax withheld; on 1099-R in the Tax Schedule and Tax Summary. §18 date order: changing or deleting an investment transaction puts its holdings' later lot events back in (as a true-up does) instead of being refused. CAT-050: forms in Quicken's order. **Schema change:** migration 0010 (`investment_txn` rebuilt: action `roth_conversion`, columns `nontaxable`, `withheld_federal`, `withheld_state`; built-in tax line sort orders). **API change:** `InvAction` gains `roth_conversion`; `InvInput` and `InvTxn` gain `conversion` (new type `ConversionTax`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7.5   | 2026-10-02 | Tax reports closer to Quicken, step 3 in part (`devdocs/tax-reports-design.md` §4.4, §4.6). RPT-020: Display option Totals on group heading (on by default for the two tax reports; CSV follows; no "Total Total"). RPT-145: compact layout: Date under the group headings, shaded form rows, one line per row, fitted to the page width (Description, Memo, Tag cut first, then Account; Category never). RPT-050: WebKitGTK does not repeat a table's heading row in print (the old text said it did); a compact report prints one table per page, split so a heading never ends a page. RPT-140: Tax Summary uses the same compact layout (Tax Item cut with Account); column S marks splits (tax reports show it, Itemized Categories and Payees hide it by default); Tag hidden by default in the tax reports. RPT-050: negatives in the negative color. Saved reports keep their columns. No schema change. **API change:** `ReportSettings.totals_on_heading: Option<bool>`; `Report` gains `totals_on_heading`, `compact`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.7.4   | 2026-10-02 | Tax reports closer to Quicken, step 1 (`devdocs/tax-reports-design.md` §4.1). CAT-050: Quicken tax codes map to built-in tax lines; Tools > Categories > Set tax lines from QIF… sets them once on categories with no tax line (preview, then apply after a bulk backup; audited; built-in categories untouched). MIG-020: the import sets the tax line on the categories it creates; the result counts lines set and codes with no Kansha line. No schema change. **API change:** new commands `tax_lines_from_qif_preview`, `tax_lines_from_qif_apply`; new types `TaxLinePlan`, `TaxLinePlanItem`, `TaxLinePlanStatus`; `ImportResult` gains `tax_lines_set`, `tax_codes_unmapped`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.7.3   | 2026-10-02 | REC-010: a schedule stores its transaction type (payment or deposit). Before, the type was only the sign of the lines, so a 0.00 schedule lost it: the list showed it as a deposit, and an amount set for one occurrence of a 0.00 payment went in as a deposit. A non-zero amount, one-time amount, or entered amount must go the type's way. REC-300: Method shows Payment or Deposit; a transfer is no longer listed as Transfer. The schedule dialog lists accounts most used by existing schedules first. **Schema change:** migration 0009 (`schedule.direction`, filled from the sign of each schedule's lines; 0.00 ones become payments). **API change:** `ScheduleFields` and `OccurrenceView` gain `direction`; new type `Direction`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.7.2   | 2026-10-01 | MIG-150 closed, not needed (schedules re-entered by hand); P-04 settled. INV-060: a gift with an empty memo gets "Gift / noncash donation". RPT-145: Schedule A non-cash line over $500 says "(Form 8283 needed)". No schema change. No API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.7.1   | 2026-10-01 | New INV-060: gift of shares (a DAF contribution) as Shares removed with a price and a recipient (category or non-investment account); lots leave at basis with no gain, the recipient gets shares × price, Opening Balance the difference. §18 investment rules. Entry form: Shares removed shows Price per share and Given to. NFR-040: 50 MiB page cache (CONVENTIONS §5). No schema change. No API change (`InvInput.counterpart` doc comment only; `trade_amount` accepts Shares removed).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.7     | 2026-10-01 | MIG-115 lot true-up built (Tools > Securities > True up lots…): one holding's lots set to the broker's cost-basis CSV (a Vanguard download reads as it is) as of a date; matching lots kept, the rest closed (disposal kind `true_up`, no gain) and the broker's opened, one audited `true_up` transaction against Opening Balance; later sales taken out and put back, choosing lots again; IRA/Roth compare shares only. §18 date-order exception. `share_balance_mismatch` counts true-up lots. AUD-010: prices are no longer audited; CONVENTIONS §5 exception. CAT-040: tithing columns dropped. **Schema change:** migration 0008 (investment action and disposal kind `true_up`; `category.tithable`, `category.giving` dropped; price audit entries deleted). **API change:** new commands `true_up_preview`, `true_up`; types `TrueUpPreview`, `TrueUpLine`, `TrueUpLot`, `TrueUpReplay`, `TrueUpStatus`; `InvAction` and `DisposalKind` gain `true_up`; `CategoryFields` loses `tithable`, `giving`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.6.13  | 2026-10-01 | New REC-115: schedules on investment accounts and transfers into them, entered as cash in or cash out (no split, not with linked cash, no projection). The schedule dialog and the calendar list investment accounts. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.6.12  | 2026-10-01 | PAY-020, new PAY-025: Tools > Payees becomes Memorized Payees, listing only memorized payees with Category, Memo, and Amount from each payee's last use; QuickFill uses the same values. "Show all payees" lists the rest; the defaults form is gone. No schema or API change (the `default_*` fields of `Payee` now carry last-use values in `payee_list` and `payee_search`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.6.11  | 2026-09-30 | PRC-050: a money market security's price is never flagged out of date (it stays at $1.00): not in Holdings, the dashboard's Needs attention card, or positions. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.6.10  | 2026-09-30 | DSH-030: only checking, savings, and credit card accounts are checked for old uncleared transactions; the investment-accounts line goes. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.6.9   | 2026-09-30 | ACCT-240: each account list section heading is a shaded band with the section's total at its right (the sum of every account in it, closed and unlisted ones too, so the sections add up to net worth). UI-070: the account gear sits at the view's right edge. No schema change. **API change:** new command `section_totals`; new type `SectionTotal`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.6.8   | 2026-09-30 | UI-070: a gear on every account view opens a menu (Edit Account Details…). The Accounts, Payees, Categories, Securities, and Tags views sit on a sheet like the other views. A tag dropdown (reminder lines and the register entry row) ends with "New tag…", which makes the tag in place; the reminder's column heading now lines up over its tag. SEC-060: Security Details gains an Update Prices card (date and price, newest first; New, Edit, Delete). UI-020: the account list panel is resized by dragging its inner edge (arrows nudge, Home or a double click restores). No schema change. **API change:** `Settings` gains `account_panel_width` (0 = stock; 160 to 800 pixels).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.6.7   | 2026-09-30 | UI-080: the passphrase and missing-key screens offer "Create a new book…", so a leftover book in the default folder no longer blocks making a new one. No schema change. No API change (`book_setup` also accepts a locked or key-less current book; it refuses a name already taken).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.6.6   | 2026-09-30 | ACCT-020: account type Donor Advised Fund (DAF), replacing the DAF security type of 0.6.3 (SEC-010; securities of that type become Other). New SET-080: Settings is a category list over one card with OK and Cancel; new Register and Notifications settings REG-070 (gray toggle), REG-100 … REG-150 (recall, memorize, capitalize, forget unused payees, out-of-date, check reuse, save confirmation). The Integrity check window has Close in place of Run again; Security Details lists no hidden securities. **Schema change:** migration 0007 (account type `donor_advised_fund`; security type `donor_advised_fund` removed; both tables rebuilt with foreign keys off). **API change:** `AccountType` gains and `SecurityType` loses `donor_advised_fund`; `Settings` gains `gray_reconciled`, `recall_payees`, `capitalize_names`, `auto_memorize_payees`, `purge_payees_months`, `warn_out_of_date`, `warn_check_reuse`, `confirm_save_change`; new commands `entry_warnings`, `payees_forget_stale`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.6.5   | 2026-09-30 | **DSH-040** built (was [Later]): Customize from a gear on the dashboard; the dashboard is one sheet with its title in a shaded band (view-title convention, Dashboard only for now). SEC-060: "Fit graph to data" box (fitted money axis in sub-dollar steps). POS-040: Show closed lots is kept per view. MIG-060: a file name matches the book's account and a transfer-named account by letters and digits. MIG-140: mapping step can keep sold-out new securities shown; empty opening `Cash` and `ShrsIn` with no shares are warnings. No schema change. **API change:** `security_chart` gains `fitted`; `Settings` gains `dashboard_cards`; `ImportOptions` gains `show_securities`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.6.4   | 2026-09-30 | DSH-030: investment accounts with old uncleared transactions are one line, naming none. Reconcile and Reminders show their content on a sheet. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 0.6.3   | 2026-09-30 | SEC-010: security type Donor Advised Fund (DAF). MIG-140: securities the import creates and no account holds afterwards are created hidden. RPT-010: date axis names days, months, or years. POS-040: the Customize dialog's Equities tab is named Securities. **Schema change:** migration 0006 (security type `donor_advised_fund`; the security table is rebuilt with foreign keys off). **API change:** `Chart` gains `x_unit`; `ImportResult` gains `securities_hidden`; `SecurityType` gains `donor_advised_fund`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.6.2   | 2026-09-30 | ACCT-240: groups gain Other (HSA default); the account list shows six sections with Assets & Debt, a panel-wide header with a gear opening Arrange accounts, and Net Worth at its foot. POS-040: the Investments bar's gear menu (Customize, Show closed lots; the Customize button goes); sales from lots, partial ones included, and sold-out equities. New **SEC-060** Security Details window. CAL-030: a click on a day opens its dialog; the day panel goes. **Schema change:** migration 0005 (account group `other`; the account table is rebuilt, with foreign keys off for that migration only). **API change:** `inv_portfolio` takes `closed`; new commands `account_arrange`, `net_worth`, `security_transactions`, `security_chart`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.6.1   | 2026-09-30 | POS-040: an expanded account lists its equities, then its cash. New **DSH-040** [Later]: dashboard cards with stable IDs, chosen and ordered by the user. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.6     | 2026-09-30 | Phase 9: Quicken QIF import built (`phase-notes/phase-9.md`), from the decisions in `phase-notes/import-proposal.md` Part A. §11 rewritten: facts and decisions (whole-file QIF, all of it, hidden accounts unticked, full investment history then a true-up); P-01, P-03, P-05 settled. MIG-010 … MIG-090, MIG-110, MIG-140, MIG-160, MIG-170 → [S] and detailed (test import, skip bad records, mapping problems stop the import, archive encrypted to the backup key, same-file warning). New **MIG-115** lot true-up (not built). MIG-100 partly built (import result per account). §18 import rules. §17.2, §17.4, §23, §24 (Phase 9 row). File > Import… enabled. No schema change. **API change:** new commands `pick_import_file`, `import_open`, `import_preview`, `import_run`, `import_cancel`, `import_batches`, `import_rollback`. New dependency `sha2 =0.10.9` (already built for `age`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.5.2   | 2026-09-30 | UI-040: the Investments screen is a window, one at most, so it can wait in the dock. PRC-040: Download Prices moves from the Tools menu to a button beside Customize on the Investments screen and downloads for its As of date (the latest price for today, else the close of the last trading day on or before it); downloaded prices round half-even to 4 decimals. New **PRC-060** [Later]: price pruning to weekly, month-end, and year-end closes. No schema change. **API change:** `prices_download` takes a `date`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.5.1   | 2026-09-30 | Code review of Phases 3 and 5; two fixes in the register entry row, then Stan's four review decisions and schedule splits. CAT-030: a payee's memorized default no longer keeps a category or tag from being deleted; the delete clears it (audited on the payee). §18 closed accounts: an account with a reconciliation in progress cannot be closed. INT-030: the reconciled-balance check counts cash postings only, as reconciliation does. Amounts typed with thousands commas must group by three ("1,2,3" is refused). REC-010: "method" is now "transaction type" (the schedule dialog's label); a schedule's split line may go the other way (a paycheck deduction), typed with a leading `-`. §18 register entry view: a split line may go the other way from the total (typed with a leading `-`), and a split may total zero; before, split amounts were magnitudes only, so a paycheck with deductions could not be entered, and editing one (from a schedule or an import) showed every line positive and could not be saved. Enter on the Tag field while a save was running saved the entry twice. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.5     | 2026-09-30 | Named books (`devdocs/phase-notes/books.md`), which closes the Phase 8 review's open finding (two books sharing a backup folder pruned each other's backups). New **UI-080** Books: `<name>.db`/`<name>.key` in any folder, name rules, File > New, Open, Recent, Rename Book, one book open at a time, start in the most recent book, window title. SECU-010 and SECU-080: named files; setup names the first book. BAK-035: backups are `<book>-…zip`, manifest records the book. BAK-040: only the open book's backups are pruned. BAK-070: another book's backup is flagged. SET-070: recent books. App identifier changed from `org.sparsile.kansha` to `tools.astryx.kansha` (moves the default data and config folders). No schema change. **API change:** new commands `book_new`, `book_open`, `book_rename`, `book_recent`, `pick_book_file`; `book_setup` takes `name` and `folder`; `BookStatus` gains `name` and `folder`; `Manifest.book`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.4.5   | 2026-09-30 | Code review of Phase 8; one fix. BAK-070: a crash between renaming the new database and the new key file into place (restore, setup's conversion) left them mismatched, and after a first conversion with no backup yet only a hand rename saved the data. Startup now finishes such a swap or undoes one that never started. Backup pruning per book left open (Stan). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 0.4.4   | 2026-09-30 | Code review of Phase 7; two fixes, both seen with an account filter. §18 report rules: a banking entry's category lines belong only to the account it was written in (a split with a transfer listed its expenses under the other account when its own was filtered out). A linked-cash buy, sale, or return of capital is now a transfer between the cash account and the investment account (it was missing from Itemized Categories); its realized gain stays with the investment account. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 0.4.3   | 2026-09-30 | Code review of Phase 4; one fix. REC-160: deleting a transaction whose occurrence a series edit left out of the series marks it skipped instead of returning it to Due (which left the schedule stuck: its only due item could not be entered). Checking whether a date is an upcoming occurrence no longer walks the series to the calendar's end. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.4.2   | 2026-09-30 | Code review of Phase 6; one fix. §18 investment rules: editing a split, sale, return of capital, share transfer, or shares removed no longer counts lots created later the same day (entry order), which could re-split a later buy or change a sale's lots and gain. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.4.1   | 2026-09-30 | Code review of Phases 1–2; four fixes. CAT-010: no `:` in a category name. RPT-020: merges and deletes update saved reports' filters (a merged ID becomes the survivor's; a deleted one is dropped). UI-070: one search line per transaction and account (an investment transaction once, not once per posting). §18 closed accounts: an open investment account's linked cash account cannot be closed. Hidden categories, payees, and tags stay a UI-only feature (the engine accepts them on new postings). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 0.4     | 2026-09-29 | Prototype review (`devdocs/phase-notes/prototype-review.md`). Spec brought up to date: header status; ACCT-100 (no icon-bar flag); REG-080 (menu as built, with Split); INV-010 table restored; POS-030 old recommendation removed; DSH-030 (uncleared over 60 days); AUD-020 (account history); BAK-030 (Setup warns, not Settings); SET-050, SET-070 (font); UI-010, UI-020 (Accounts panel, navigation bar); §16.1 CI off; §16.3 R4, R5; §17.2–§17.4 modules and layout; §18 undo and price rules; §20.2; §23 rewritten as what was built; §24 Phase 6; §25 replaced by a pointer to CLAUDE.md; this log in one order, newest first. New or changed and built: **BAK-045** timed backup (split out of SET-050); **PRC-030** price list import (ticker, price, optional `MM/DD/YYYY`; date picker; file picker or drop; replaces the dated CSV import; QIF prices only through MIG-140); **PRC-040** price download, [1.0], D-40 decided (Yahoo first, latest price, off until enabled); **PRC-050** Holdings marks stale prices; **SECU-070** the download setting; **SET-040** default lot method for new investment accounts; **UI-060** undo of the last register change (Edit > Undo, Ctrl+Z). No schema change. **API change:** `price_import_preview`/`price_import` take a `date`; `account_defaults` reads the book (returns a result); `Settings.default_lot_method`, `Settings.price_download`; new commands `undo_status`, `undo_apply`, `prices_download`.                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.3.37  | 2026-09-29 | Backup file names are `kansha-YYYYMMDD-HHMMSSZ-<kind>.zip` (old names still read). BAK-035, BAK-040, SET-050: timed backups, kind `timeout` (5 minutes after the first change, setting `backup_timeout_minutes`, 0 = off; only the newest kept, deleted once any other backup is newer; status bar shows start and finish). UI-047: Help > About shows the version. The app is version 0.7.0. No schema change. **API change:** commands `backup_timed_due`, `backup_timed_run`; `Settings.backup_timeout_minutes`; `BackupKind` gains `timeout`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.3.36  | 2026-09-29 | SET-025: Font picker (System, Arial, Verdana, Courier New) beside theme and size; themes no longer set a font; Nordic Courier removed (a stored one becomes Nordic with Courier New). SET-010, SET-020 reworded. No schema change. **API change:** `appearance_get` and `appearance_set` carry a `font` field (per-computer config file, optional).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.3.35  | 2026-09-29 | SET-010: Nordic theme (from lostsheep; filled navigation bar like Classic; light-blue OK, amber problem) and Nordic Courier (same, Courier New). Nordic is the default theme; the OS light/dark preference no longer picks one. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.3.34  | 2026-09-29 | SET-010: Matrix theme (colors from lostsheep, Courier New; cyan OK, amber problem). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.3.33  | 2026-09-29 | UI-045: status bar on the Accounts button row (notes clear after 30 s; alerts flash, 60 s). INT-030: an automatic check opens a window only for problems. Back Up Now and report exports report in the status bar. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.3.32  | 2026-09-29 | Phase 8 built (encryption, backup, restore, settings). BAK-035: file and entry names, backup kinds. BAK-040: only automatic backups are pruned. BAK-080: a snapshot with integrity problems is still backed up and the dashboard warns; a failed backup before a merge or import stops it. SECU-010: `kansha.key` layout, raw SQLCipher key. §16.3 R4: `age`/`zip` pins, `getrandom`, `flate2`, `tauri-plugin-dialog`. §17.4: `book.rs`, `security.rs`, `local_config.rs`. No schema change. API change: 18 new IPC commands (book, backup, restore, settings, appearance, pickers); `Dashboard.backup`; error kinds `wrong_passphrase`, `locked`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 0.3.31  | 2026-09-29 | SET-070: all settings in the book's `setting` table except per-computer ones (theme, font size, window geometry, recent books), which go to a config file in the OS configuration folder; no localStorage. SET-010, SET-020: stored per computer. BAK-030, DSH-030: a missing backup folder falls back to Downloads with a dashboard warning; no file is created at the missing path. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.3.30  | 2026-09-29 | Backup and encryption decided (§13.5 proposal adopted and removed). BAK-030 (every backup to the Settings folder, default Downloads), BAK-035 (zip layout), BAK-050, BAK-060 (public-key encrypted backups, `age`), BAK-070, BAK-075 (restore comparison window), BAK-080 rewritten or added. SECU-010 (random database key in a key file encrypted to the backup public key; no OS keyring), SECU-020 (backup passphrase at startup; Show database key), SECU-040 (change backup passphrase), SECU-080 (first-run setup), SECU-090 added; SECU-060 withdrawn. DSH-030, SET-050, D-20, D-110, §16.3 R4, §23, §24 Phase 8 updated. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.3.29  | 2026-09-29 | §13.5 added: proposal for backup and encryption (backup folder in Settings, default Downloads; zipped backups; database key in the OS keyring; backups encrypted with a public key, restored with a backup passphrase), with open questions. To be discussed before a final decision; BAK and SECU stand until then. D-20 under discussion. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.3.28  | 2026-09-29 | SET-010, SET-020: the theme and font size pickers move from the Settings dialog to the right end of the menu bar. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.3.27  | 2026-09-29 | TXN-040: un-void will not be offered. AUD-020: category, payee, and tag merges record a `merge` entry in the history of each transaction they change. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.3.26  | 2026-09-28 | SET-010: Classic theme added; themes are CSS files of variables (`src/css/themes/`), with global element styles in `src/css/base.css`. SET-020: one base font size on `<html>`, 10–24 px in 1 px steps, default 13; named text sizes in rem. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.3.25  | 2026-09-28 | REG-050: a split's Tag column shows only its own tag; Split button in the entry row. Calendar: only skipped items are struck through. Scrollbars are classic (they take width) instead of GTK overlay ones, which covered the register's last column. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.3.24  | 2026-09-28 | REC-160: deleting a transaction entered from a schedule gives its occurrence back (the latest one returns to Due with "# left" restored; an earlier, auto-entry, or deleted-schedule one becomes skipped); it was refused before. CAL-020, CAL-030: the calendar and its day dialog show register transactions too (not investment accounts or voids). Register scrolls continuously (all rows loaded, only those in view drawn); split lines get a Tag picker. New IPC command `calendar_transactions`. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.3.23  | 2026-09-28 | SET-060: "On startup open to:" setting (was Home screen); the Home button always opens the dashboard. REG-070: future rows italic with their own alternate-row tint, not dimmed; reconciled rows gray, in banking and investment registers. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.3.22  | 2026-09-28 | Tithing withdrawn: goal 5 no longer names it; CAT-040 keeps only the tax-related flag; RPT-130 and SET-040's tithing percentage **[Withdrawn]**. Giving is reviewed with existing reports. No schema or API change (the unused `tithable` and `giving` columns stay).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.3.21  | 2026-09-28 | §17.4: `src-tauri/src/commands/` is a folder, one file per area (was `commands.rs`). No requirement change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.3.20  | 2026-09-28 | RPT-050: Save PDF… (orientation, then a PDF in Downloads opened in the PDF viewer) replaces Print…; the system print dialog printed blank pages in landscape. Paper printing is from the PDF viewer. §16.3 R4: PDF through WebKitGTK's print operation on Linux (new Linux-only deps `webkit2gtk`, `gtk`). New IPC command `report_save_pdf`. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.3.19  | 2026-09-28 | RPT-050: printed reports leave out the graph and use 9 pt.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.3.18  | 2026-09-28 | LOT-110 (average cost; migration 0004 adds lot adjustment kind `average`) and LOT-115 (HIFO, minimum tax) built and moved to 1.0. POS-030 defined and built (IRR and time-weighted return; Investment Performance report); RPT-310 moved to 1.0. RPT-160, RPT-170, RPT-180 built. D-60 fully decided.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.3.17  | 2026-09-28 | UI-040: the window's close box also asks to save changed reports. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 0.3.16  | 2026-09-28 | UI-040: Calendar, Reminders, Accounts, and Reconcile open as dockable windows; File > Exit asks to save changed reports. CAL-030: day dialog (Enter, Edit, Skip, Close, New Schedule). No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 0.3.15  | 2026-09-28 | UI-040: reports open in windows with a dock bar (replaces tabs). RPT-020: closing a changed report asks to save. RPT-050: white report page, frozen table heading, hide graph or table. Reports menu grouped into Investing, Net Worth, Spending, and Tax submenus. No schema or API change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.3.14  | 2026-09-27 | Report toolbar: RPT-100 gains Income/Expense by Payee and the full interval list; RPT-150 lists its subtotals; RPT-205 gains sort by check number and descending order. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 0.3.13  | 2026-09-27 | Phase 7 (reports and dashboard). CAT-050 moved to 1.0 and built (migration 0003: tax lines; category and account transfer mappings). RPT-020 describes the shared Customize dialog. RPT-050 and RPT-150 accepted. RPT-145 (Tax Schedule) and RPT-205 (Itemized Categories and Payees) added. D-140 decided: hand-drawn SVG graphs. §16.3 PDF export through the print dialog. §18 gains report rules.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 0.3.12  | 2026-09-26 | POS-040 rewritten: the Investments screen (account, equity, and lot tree with named views, as-of date, and day change) replaces the six account tabs; an investment account opens as a register. Income, Performance, and realized gains wait for the reports. New IPC command `inv_portfolio`. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.3.11  | 2026-09-24 | Phase 6 (investments). §18 gains investment rules (postings per action, lot selection and rounding, splits, return of capital, the date-order rule for a holding's history, linked cash, money market funds, stale prices, account list value, investment cash reconciliation, lot seeding as an import, new integrity checks). §18 reconciliation rules: investment accounts with their own cash reconcile. LOT-115: refused until built, not in Phase 6. No schema change.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 0.3.10  | 2026-09-24 | SET-030: three date formats (MM/DD/YYYY default, DD/MM/YYYY, YYYY-MM-DD) for every user-facing date; logs and histories use `YYYY-MM-DDTHH:MM:SSZ`. NFR-080: theme focus colors (background and text) and select-on-focus, app-wide.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.3.9   | 2026-09-24 | Reconciliation uses statement sign: a credit card's ending balance is entered and shown as the statement prints it (owed = positive); charges positive, payments negative. Ledger sign unchanged elsewhere.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.3.8   | 2026-09-24 | Phase 5 (reconciliation). §18 gains reconciliation rules (check marks are cleared status, Finish scope, opening balance and change detection from the audit log, statement items, Balance Adjustment, abandon). INT-030 reconciled-balance check implemented. No schema change; 11 IPC commands added. Scenarios under `tests/scenarios/reconcile/`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.3.7   | 2026-09-24 | Navigation bar search (UI-070) replaces the register's text-search box; REG-040 no longer lists text search among the register filters.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 0.3.6   | 2026-09-24 | Phase 4b. REC-030: skipping an occurrence uses up one of "# left", like entering it (confirmed by Stan; §18 already said so).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.3.5   | 2026-09-24 | Phase 4a. §18 gains schedule rules (in-order handling, "# left" on skip, nominal vs. due date, one-time overrides, auto-enter review flag, soft delete). Migration 0002 adds `schedule_occurrence.needs_review`. Recurrence scenarios under `tests/scenarios/schedule/`.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 0.3.4   | 2026-09-24 | Phase 3 scope (§24) now names the category, tag, and payee management screens.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 0.3.3   | 2026-09-24 | D-10 decided: separate Payment and Deposit columns (REG-010).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 0.3.2   | 2026-09-24 | Phase 3a. §18 gains IPC conventions, register query, payee memorization, and audit view choices. `sample` module provides the synthetic dataset (TEST-110, D-130); NFR-040 measured (see phase-notes/phase-3.md).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 0.3.1   | 2026-09-24 | Phase 2 (ledger engine). §18 gains modeling choices for the register entry view, void, reconciled edits, closed accounts, and investment-account postings. TEST-110 names `testkit::Book`. §20.2 points to `tests/scenarios/README.md` for the implemented scenario format.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 0.3     | 2026-09-24 | Phase 1. §18 replaced by a pointer to `migrations/0001_init.sql` (the schema is now defined in SQL) and a short list of modeling choices. D-50, D-60, D-100, D-110 decided; D-10 marked schema-neutral. ACCT-020 and INV-050 accepted ([S]). LOT-115 added (HIFO and minimum-tax lot selection). LOT-110 notes that the schema accepts `average`. TEST-020: `Clock` also supplies UTC timestamps. §16.1: `bundled-sqlcipher-vendored-openssl`. §17.4 layout updated.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.2.1   | 2026-09-24 | D-120 decided: `tauri-specta`/`specta`/`specta-typescript` pinned to `2.0.0-rc.25` (DR-03), verified against Tauri v2 in Phase 0. §17.3 and §17.4 updated to reflect the built `src-tauri` layout and committed `bindings.ts`. §25 patch command corrected to `git apply` (matches CONVENTIONS.md; the draft had said `patch -p1`).                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 0.2     | 2026-09-23 | D-30 decided (Rust engine) and D-35 decided (Svelte 5 + Vite); Section 16 rewritten with decision record; layer diagram label updated; Sections 17.3 (frontend structure) and 17.4 (repository layout, `kansha-core` crate, `devdocs/`) added; Section 20 replaced with Testing Framework (TEST-010–160, including TEST-105 import tests) and scenario format; decisions table gains Status column and D-110–D-140; Part VI Prototype Plan added, including the single-patch convention for changes.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 0.1     | 2026-09-23 | Restructured from initial notes; added requirement IDs, release/source tags, recommendations, design rationale, open decisions, and migration placeholders.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
