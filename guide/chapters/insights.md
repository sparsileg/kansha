# Insights

::: {.note title="At a glance"}
**Insights** is the home page: tabs of cards, each card a small
report that keeps itself up to date. A new book starts with one tab,
**Status**. Add tabs, choose their cards, and make spending cards of
your own.
:::

## Open Insights

Click **Insights** on the navigation bar, or choose **Tools >
Insights**. It's also what Kansha opens to at startup, unless
Settings says otherwise (see [Settings and Themes](settings.md)).

::: {.shot id="insights"}
The Status insight: the Net worth card with three year-end columns,
This month, Net worth over time, Due soon, and Needs attention with
its check mark.
:::

## The Cards

| Card | What it shows |
|:---|:---|
| Net worth | Each account group, and net worth, today and at the last two year-ends |
| This month | This month's income and spending so far |
| Net worth over time | A graph over 1, 2, or 5 years; **Fit graph to data** zooms in on the line |
| Due soon | Scheduled transactions due in the next 14 days |
| Needs attention | Problems in the book, each with where to fix it |
| Budget | This month against a budget: what is left or over, how far through the month you are, and the three categories most over. Choose the budget on the card; click the card to open it. Its gear changes the rest: see Budget Card, below |
| Spending cards | Spending in the categories you choose; see below |

**Due soon** looks ahead 14 days unless Settings says otherwise.

### Needs attention

Kansha runs a set of checks each time Insights opens:

- the last integrity check, the last backup, and whether it was
  verified;
- whether the backup folder is there;
- prices that are stale or missing;
- overdue scheduled transactions;
- transactions not cleared after 60 days;
- accounts not reconciled in 60 days;
- uncategorized transactions;
- investment cash below zero.

When all pass, the card shows **✓ No problems found.** and how many
checks passed. Otherwise it shows **⚠** and lists each problem.
**Show checks** lists every check, passed or not.

::: tip
Glance at Needs attention once a week. It catches the small things,
such as a payment with no category, before they add up.
:::

## Spending Cards

A spending card totals the categories you choose: everything for the
house, or food in all its subcategories. It shows the **Year**, the
**Month**, and the **Monthly Avg**, one row per category.

To make one, click ☰ on the insight's tab and choose **New spending
card…**. Give it a **Name**, then tick its **Categories**, and on the
**Accounts** tab the accounts it counts. **OK** puts it on the insight
you are looking at. To show it on another insight, add it from that
insight's **Available cards**.

Its **Tags** tab counts only lines with a checked tag. Check tags and
no categories, and the card lists every spending category with those
tags. Its **Columns** tab picks what the card shows: **Last Year**
(the whole year; its tooltip gives the same months as **Year**),
**Year**, **Last Month**, **Month**, **Monthly Avg**, and **3 Yr Avg**,
the monthly average over the last three full calendar years. With both
averages shown, ▲ or ▼ says this year's is above or below the longer
one.

**Rows by**, next to the name, makes the rows tags instead of
categories: one row per trip, say, across every category and account.
A line with two tags is one row, "Trip, Work", counted once. With no
tag checked, untagged spending is the last row, **(No tag)**, so the
rows add up to the total; check tags to list only those. Check no
categories to count every spending category.

The gear on a spending card opens these settings again. **Delete
card…**, at the bottom left, removes the card from every insight; to
only take it off one insight, use that insight's **Customize**.
**Settings > Interface** sets how many rows a spending card
shows before it scrolls (10 to start with).

## Budget Card

The Budget card's gear sets:

- **Period**: **This month**, or **Year to date**, January through this
  month. Year to date evens out bills that come once or twice a year.
- **Categories listed**: **Most over budget**; **Closest to the
  limit**, which also lists categories not over yet, with the percent
  spent and what is left; or **Ones I choose**, always listed, over or
  not.
- **How many**: 3, 5, or 10. **Ones I choose** lists all you check.

The card shows this year. If the budget you choose has no amounts for
this year, the card shows the nearest year it does have:

- **A coming year**: January, or the whole year with **Year to date**,
  and the date the year starts.
- **A past year**: December, or the whole year, and the percent spent.

A bill already paid in full counts as 100% spent, so it can be listed
as closest to the limit.

## Arrange Insights

**+** after the tabs makes a new insight. **☰** on the tab you are
looking at holds:

- **Customize … insight…**: its **Name**, and its cards. **Available
  cards** lists the cards not on it; **On this insight (in order)**
  lists those on it. **Add ›** and **‹ Remove** move a card between
  the two; **▲ Up** and **▼ Down** change the order.
- **New spending card…**: see above.
- **Move left**, **Move right**: the tab's place.
- **Delete … insight…**: removes the tab.

::: tip
Make a second insight called **Taxes**, with spending cards for
charity, medical, and the other deductions you track. In December it
answers "how are we doing for the year?" at a glance.
:::
