# Reports in Detail {.appendix}

Each report, what it shows, and the choices it has beyond the date
range. Every report has **Totals only** in Customize, except Asset
Allocation and Budget vs. Actual. See [Reports](reports.md) for the window they share.

## Investing

**Capital Gains.** Every sale in the date range, lot by lot: shares,
date bought, date sold, proceeds, cost basis, and gain or loss,
short-term and long-term apart. For checking against the broker's
1099-B. **Subtotal by**: Short vs. long-term, Month, Quarter, Year,
Account, Security, or Don't subtotal. Filters: Accounts, Securities.
With no accounts chosen, it covers the taxable accounts only.

**Investment Performance.** How each account's investments did over
the date range: the internal rate of return and the time-weighted
return, which leaves out the effect of money moved in and out. A
dividend paid after you sold everything counts in the time-weighted
return as if paid on the day of the sale.
Filter: Accounts.

**Investment Income.** Dividends, interest, short- and long-term
capital gain distributions, and other income, by security and
account, whether paid in cash or reinvested. Filters: Accounts,
Securities.

**Holdings.** Each holding on a date: shares, cost basis, market
value, and unrealized gain. An account's own cash is a row of its
own. A holding with no price has no market value. Filters: Accounts,
Securities; with only some securities ticked, cash is left out unless
**Cash**, last in the list, is ticked too.

**Asset Allocation.** Market value by asset class on a date, as a
table and a chart. Investment cash counts as Cash. Click a class to
open Holdings for its securities, or for Cash, the cash too. Filter: Accounts.

## Net Worth

**Net Worth.** Assets, liabilities, and net worth by account group,
on a date or over time, with a graph. **Interval** (in Customize):
None for one date, or a column per week, month, quarter, year, and
so on. **Accounts with zero balances** shows the empty ones. Filter:
Accounts; with a few accounts and Interval None, it's a list of their
balances.

## Spending

**Itemized Categories.** Every transaction in the range, grouped
under INCOME, EXPENSES, and TRANSFERS by category and subcategory,
with totals on each heading. **Sort by**: Date/Account,
Account/Date, or Amount; the Date, Account, and Num headings sort
too. **Subtotal by** (Customize): Category, Tag then category, or
None (one list): every transaction in a single list with one total,
and a Category column to name each one. Transfers are off until you
turn them on in Customize. Filters: Accounts, Categories, Payees,
Tags, and under **Customize… > Display > Transactions**, cleared
status and an amount range.

**Itemized Payees.** The same, grouped by payee. With Subtotal by
None, a Description column names each payee.

**Income/Expense by Category.** Totals for each category, with
subcategories folded into their parents, for the range. **Interval**
spreads them into a column per week, month, quarter, or year, to see
trends. **Cash flow (transfers to other accounts)** adds a TRANSFERS
section listing money moved to or from accounts not chosen, such as
a loan payment or a deposit to a brokerage, so the total is what the
chosen accounts gained or lost. Filters: Accounts, Categories,
Payees, Tags.

**Income/Expense by Payee.** The same, totaled by payee.

## Comparison

**Current Spending vs. Average by Category.** Spending in the range
beside the average of the periods before it. **Date range** offers
weeks, months, quarters, and years: Current week, Last week, Current
month, and so on. **Compare to** offers periods to match:

| Date range | Compare to |
|:---|:---|
| A week | Last 4, 8, or 12 weeks |
| A month | Last 3, 6, or 12 months |
| A quarter | Last 4, 8, or 12 quarters |
| A year | Last year, Last 3 or 5 years |

The compared periods end on the range's last day, so they include it.
Periods with nothing count, at zero. Filters: Accounts, Categories,
Payees.

**Current Spending vs. Average by Payee.** The same, by payee.

## Budget

**Budget vs. Actual.** Each category of a budget with its budget,
actual, difference, and percent of budget. The rows and figures match
the budget's Annual View. Everything Else opens to show the categories
it covers. Click a figure to see its transactions.

| Choice | What it does |
|:---|:---|
| Budget | Which budget; shown when the book has more than one |
| Columns by | Total only, Month, Quarter, or Year |
| Sort by | Category, or Difference with the worst first |
| Only over budget | Just the expense categories over budget; the total covers only those |

- The month in progress is marked "so far".
- **Projected year end** appears when the range is all of this year.
  It adds what you spent in the finished months to the budget for this
  month and later.
- A year the budget has no amounts for shows a blank budget, not 0.
- Past years use the budget's amounts as they are now, including any
  you changed since.

**Historical Budgets.** Budget vs. Actual with every year a budget
holds, through this one, side by side. It opens on the first budget by
name; pick another in **Budget**.

## Tax

**Capital Gains.** The Investing report above, starting at Year to date.

**Tax Schedule.** Amounts by tax form and line, such as Schedule A,
B, and D, with the transactions under each, from the taxable
accounts. Money paid out of a retirement account and the tax withheld
from it are listed too; money moved between two retirement accounts
is not. Schedule D comes from the lots sold, by holding period.
The form rows are shaded and the totals sit on the heading lines.
**Date range** also offers **Monthly**, **Quarterly**, and
**Yearly**, for estimated taxes. Non-cash gifts to charity over $500
are marked **(Form 8283 needed)**. Filters: Accounts, Categories,
Payees, Securities.

**Tax Summary.** Every tax-related transaction: tax-related
categories, investment income, taxable gains, and withholding.
**Subtotal by**: Category (the default, with INCOME, EXPENSES, and
TRANSFERS), Tax line, Account, Payee, Tag, Month, Quarter, Year, or
Don't subtotal. **Sort by** as the itemized reports. Starts at Year
to date, sorted Account/Date. Filters: Accounts, Categories, Payees,
Tags.

::: note
Kansha gathers the numbers for a return; it doesn't work out the
tax.
:::

## Date Ranges

| Choice | Covers |
|:---|:---|
| Include all dates | Everything in the book |
| Month to date, Quarter to date, Year to date | From the start of the period to today |
| Last month, Last quarter, Last year | The whole period before this one |
| Last 30 days, Last 12 months | Back from today |
| Custom dates… | Any from and to dates |
| Monthly, Quarterly, Yearly | Tax Schedule and Budget vs. Actual: a second list picks which one |

Budget vs. Actual offers whole months only. With Yearly, a budget that
holds a single year has no second list.

The comparison reports have their own list: Current and Last week,
month, quarter, and year. The first day of a week follows **Settings
> Interface**.
