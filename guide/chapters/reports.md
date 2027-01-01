# Reports

::: {.note title="At a glance"}
Pick a report from the **Reports** menu. It opens with sensible
settings; change the date range and the choices on its bar, or
**Customize…** it further. Click any amount to see the transactions
behind it. Save a report you'll run again, and export it to CSV or
PDF.
:::

## The Reports Menu

| Menu | Reports |
|:---|:---|
| Investing | Capital Gains, Investment Performance, Investment Income, Holdings, Asset Allocation |
| Net Worth | Net Worth |
| Spending | Itemized Categories, Itemized Payees, Income/Expense by Category, Income/Expense by Payee |
| Comparison | Current Spending vs. Average by Category, by Payee |
| Budget | Budget vs. Actual, Historical Budgets |
| Tax | Capital Gains, Tax Schedule, Tax Summary |
| Saved Reports | The reports you've saved, in their folders |

[Reports in Detail](appendix-reports.md) describes each one.

## The Report Window

::: {.shot id="report-window"}
Income/Expense by Category for last year: the bar with Date range
and Interval, the buttons Customize…, Save…, Expand all, Collapse
all, Export CSV, and Save PDF…, and the report with INCOME and
EXPENSES sections and a total.
:::

The bar across the top holds the choices you change most:

- **Date range**: a preset such as **Year to date**, **Last month**,
  **Last 12 months**, or **Custom dates…**. Some presets add a second
  list to pick which month, quarter, or year. A report from the menu
  opens at the period you last chose for it. **Custom dates** aren't
  remembered; the period you used before them is.
- **Interval** (the two Income/Expense reports): one column per
  week, month, quarter, year, and so on, or **None** for one column.
  Net Worth has its Interval under **Customize… > Display**.
- **Subtotal by** (Capital Gains, Tax Summary, the comparisons): how
  the rows are grouped. The itemized reports have theirs under
  **Customize… > Display**: by category (or payee), by tag first, or
  None (one list).
- **Sort by** (the itemized and tax reports): the order of the rows.
- **Compare to** (the comparisons): the past periods to average.

The buttons:

| Button | What it does |
|:---|:---|
| Customize… | Opens the full settings; see below |
| Save… / Save / Save as… | Keeps the report with its settings; see Saved Reports |
| Expand all, Collapse all | Opens or folds every group |
| Export CSV | Saves the report as a CSV file in Downloads, for a spreadsheet |
| Save PDF… | Saves it as a PDF, portrait or landscape, and opens it in your PDF viewer to print |

Reports with a graph have **Hide graph** and **Hide report** above
each part.

### See the transactions behind a number

Click any amount. Kansha opens the transactions that make it up,
each of which opens in its register. The list keeps the report's
filters, so it adds up to the amount. Close it to go back to the
report you came from. In a TRANSFERS section, an amount opens the
other account's register for the same dates.

Bold lines with an arrow are groups. Click a group's name to fold its
rows away (▸), and again to bring them back (▾). **Save PDF…** prints
the groups as you left them; **Export CSV** always writes every row.

::: tip
Before you trust a category's total, click it. A transaction in the
wrong category is easy to spot in the list, and fixing it fixes the
report.
:::

## Customize

**Customize…** opens the full settings, in tabs.

**Display:**

- **Title** of the report.
- **Totals only**: the totals without the rows under them.
- **Totals on group heading**: a group's total on its heading line.
  On to start with; off, the total follows the group's rows on a line
  of its own.
- **Cents (no rounding)**: show cents, or round to whole dollars.
- **Accounts with zero balances** (Net Worth).
- **Transfers** and **Cash flow (transfers to other accounts)**
  (Income/Expense): whether money moved between accounts shows.
  With Cash flow, money moved to or from accounts not chosen on the
  Accounts tab is listed in a TRANSFERS section.
  Money leaving an IRA, 401(k), Roth, HSA, or DAF for your own
  accounts isn't a transfer here: it's income, under **Retirement
  Distributions** (from a 529, **Education Distributions**). This
  income is money you can now spend, not taxable income: a qualified
  Roth or 529 withdrawal is still tax-free, and tax reports follow
  the account's tax lines. Gains realized inside those accounts are
  left out of the Realized Gain/Loss category.
- **Transactions** (the itemized reports): which cleared statuses to
  list (Uncleared, Cleared, Reconciled; all ticked lists every one),
  and **Amount from … to …**: only amounts of that size, whether money
  in or out. Leave an amount blank for no limit. For example, every
  payment of $500 or more: Amount from 500, to blank.
- **Show columns**: which columns appear; **Reset columns** puts them
  back.

**Accounts, Categories, Payees, Securities, Tags:** which ones the
report includes. **Contains** narrows the list as you type. **Select
all** and **Clear all** then act on the rows it shows, and on all of
them when it is empty. **Show hidden and closed**
lists those too. **(No payee)**, last on the Payees tab, is the
transactions without one.

::: tip
To see one account's spending, open Income/Expense by Category, go
to **Customize… > Accounts**, click **Clear all**, and tick that one
account.
:::

## Saved Reports

**Save…** keeps a report with all its settings, date range included,
under a name you give it, in a folder. **Save as…** keeps a copy
under a new name. The saved report appears under **Reports > Saved
Reports**, in its folder.

**Reports > Saved Reports > Manage Saved Reports…** opens, renames,
moves, and deletes saved reports, and makes folders. **Unfiled**
holds those not in a folder; it can't be deleted.

::: tip
Save a report with a relative date range, such as **Last year** or
**Last month**, and it shows the right dates every time you open it.
:::

## Tax Reports

The three Tax reports gather what your return needs:

- **Tax Schedule** lists each tax line, such as Schedule A charitable
  gifts or Schedule B interest, with the transactions under it. It
  follows the tax lines set on your categories and accounts (see
  [Categories, Payees, and Tags](categories.md)). Non-cash gifts to
  charity over $500 are marked **(Form 8283 needed)**.
- **Tax Summary** lists every tax-related transaction, subtotaled by
  category, tax line, account, payee, tag, or period.
- **Capital Gains** lists every sale with its proceeds, cost basis,
  and gain, short-term and long-term apart. It leaves out the
  tax-deferred and tax-exempt accounts.

All three start at **Year to date** the first time. To file last year's return, set
**Date range** to **Last year**.

::: why
Kansha's numbers come from what you entered. Your broker's 1099-B and
the bank's 1099-INT are the numbers the IRS has. Compare them before
you file; if they differ, find out why, and fix Kansha or ask the
broker.
:::

## Printing

**Save PDF…** asks for portrait or landscape, saves the PDF, and
opens it in your PDF viewer. Print from there.
