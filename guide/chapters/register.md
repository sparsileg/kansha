# The Register

::: {.note title="At a glance"}
Each account has a register: its transactions, one per row, oldest
at the top, with the running balance down the right. Enter a new one
on the line at the bottom. Click a row, or press Enter on it, to
change it. Most of the work in Kansha happens here.
:::

This chapter covers the register of a bank, cash, card, loan, or
other account. Investment accounts have their own register; see
[Investments](investments.md).

## Open a Register

Click the account in the Accounts panel. The register opens with the
newest transactions in view and the entry line ready at the bottom.

::: {.shot id="register"}
A checking account register: the filter bar on top, rows with Date,
Num, Payee, Payment, Deposit, Category, Tag, Memo, Clr, and Balance,
a split row, future rows in italics below the line at today, the
entry line at the bottom, and the footer with Cleared, Current, and
Ending balances.
:::

## The Columns

| Column | What it holds |
|:---|:---|
| Date | When the transaction happened |
| Num | A check number, or anything you like such as `ATM` or `EFT` |
| Payee | Who the money went to or came from |
| Payment, Deposit | The amount, in the column for its direction |
| Category | The category, a transfer account, or `--Split--` |
| Tag | An optional tag (see [Categories, Payees, and Tags](categories.md)) |
| Memo | A note |
| Clr | `c` once cleared, `R` once reconciled |
| Balance | The account's balance after this transaction |

When the window is too narrow for all the columns, or the font is
large, the register scrolls sideways to the Balance.

The two amount columns are named for the kind of account:

| Account | Money out | Money in |
|:---|:---|:---|
| Checking, savings, money market | Payment | Deposit |
| Credit card | Charge | Payment |
| Cash | Spend | Receive |
| Loan, other liability | Increase | Decrease |
| Other asset | Decrease | Increase |

Click a column heading to sort by it; click it again to reverse the
order. The heading shows ▲ or ▼. The line at today shows only when
the register is sorted by date.

Transactions dated after today are in italics, below a line that
marks today. They're in the **Ending** balance, but not yet in
**Current**.

### The footer

- **Cleared**: the balance of the cleared and reconciled
  transactions. It should match the bank's balance, give or take
  what hasn't reached the bank yet.
- **Current**: the balance as of today.
- **Ending**: the balance after the last transaction, future ones
  included.
- **Available credit**, for a credit card with a credit limit.

## Enter a Transaction

Click the entry line at the bottom, or press **Ctrl+N** or
**Insert**. Fill in the fields left to right, pressing **Tab** to
move on, then press **Enter** or click **Enter**.

**Date.** Type it in the book's date format. A short date is
completed: `3/5` is March 5 of this year. In the date field, **+**
and **-** move the date a day forward or back, and **t** sets it to
today.

**Num.** Optional. In a checking account, type `n` for the next
check number: as soon as you type it, Kansha fills in the highest
check number in the account plus one, so after `1041` comes `1042`.
Leading zeros stay (`0099` becomes `0100`), and words like `ATM` or
`EFT` don't count. If the account has no numbered check yet, Num is
emptied: type the first number yourself.

**Payee.** As you type, Kansha offers the payees that start with what
you've typed, in any case, and finishes the name, the rest selected:
keep typing to replace it, or Tab to take it. For a new name that
starts an old one, such as `Shell` when you have `Shell Oil`, press
Delete to remove the rest: Tab then keeps what you typed. Only the
name is filled in. If the payee has a scheduled bill in this account, Kansha asks
about its next one, however far off: "Is this the scheduled payment
to … due … for …?". **Yes** fills
the transaction in from the schedule, the cursor on the amount, and
saving it enters that bill. **No** keeps just the name.

**Amount.** Type it in one of the two columns. The amount can be a
sum: `12.50+3.25` or `3*4.99`. Type `=` or move on, and Kansha works
it out. If it isn't an amount Kansha can read, such as `2x3`, or is more
than ten billion dollars, it says so and leaves what you typed for you
to correct.

For a purchase in another currency, type the amount and its code:
`85 eur` or `60+25 chf`. Kansha looks up that day's rate, fills in the
dollars, and adds the original amount and rate to the memo, such as
`EUR 85.00 @ 1.1193`. A memo filled in from last time gives way to
this; one you typed stays. This needs **Allow currency rate lookup
(internet)** ticked in **Settings > Register**. The dollars are an
estimate: when the statement comes, type the real charge over them.
Changing the date afterwards doesn't change the amount.

**Category.** Kansha offers matches as you type, one level at a time:
type `au`, take `Auto`, then `:`, and only Auto's subcategories are
offered. To move money to another account, pick the account instead;
accounts are listed after the categories (see Transfers below).

**Tag** and **Memo.** Optional. To make a tag, choose **New tag…**
at the end of the Tag list and type its name; Enter, Tab, or clicking
elsewhere (even **Save**) makes it. Escape goes back to the list.

::: tip
Press **Escape**, or click **Cancel**, to throw away what you've
typed on the entry line.
:::

If you go to another account or view before saving, what you typed is
still there when you come back. Kansha asks before it closes the book
with something not saved.

### Warnings

Kansha may ask before saving a transaction that looks like a mistake:

- its date is more than 30 days ago or more than 30 days ahead;
- its check number is already used in this account (`ATM` and `DEP`
  don't count);
- a line has no category.

Each warning can be turned off in **Settings > Notifications** (see
[Settings and Themes](settings.md)).

## Splits

A split is one transaction with more than one category: a store
receipt that was part groceries and part household goods, or a
paycheck with salary, taxes, and a 401(k) contribution.

Click the **Split** icon at the end of the entry line, or choose
`--Split--` as the category. The split panel opens.

::: {.shot id="split-panel"}
The split panel under a paycheck: lines for Salary, Tax:Fed,
Tax:State, and a transfer to the 401(k), each with Amount, Tag, and
Memo, the Add line button, and Remainder showing a check mark.
:::

Give each part a category or transfer account and an amount. A part
going the other way, such as the taxes taken out of a paycheck, is
typed with a leading `-`. **Add line** adds another line. When the
lines add up and each line with an amount has a category, **Add
line** becomes **Enter** (**Save** when you're changing a
transaction), so you can enter it from there. Change an amount so
something is left, or clear a category, and it's **Add line** again.

When you move to an empty line, Kansha fills in what's left. Change
an earlier line or the total, and that line follows, until you type
in it.

With **First split line category** set in **Settings > Register**
(say Tax:Sales), a new split starts with it on line 1 and the cursor
on its amount. With the Split icon, the category you'd chosen moves
to line 2.

**Remainder** shows what's left to assign. When the lines add up to
the transaction's amount it shows **✓**; until then, **✗** and the
amount left. A transaction is saved only when the remainder is zero.

::: tip
For a paycheck, enter the net pay that reached the bank as the
amount, then split it: gross salary as a positive line, and each
deduction as a negative line. The tax reports then see every part.
:::

## Transfers

Money moved between two of your accounts, such as a credit card
payment from checking, is a **transfer**. Enter it once, in either
account, and put the other account in the **Category** column.
Kansha writes it in both registers.

In the other register, it shows with the account you entered it from
as its category. To jump there, right-click the row and choose **Go to
other side of transfer**.

::: why
A transfer isn't income or spending. It only moves money between
your own accounts, so it changes no category and leaves net worth as
it was. Entering it as a transfer, not as an expense in one account
and income in the other, keeps the reports honest.
:::

## Change a Transaction

Double-click a row, or select it and press **Enter**. It opens for
editing where it is; change it as you would a new one, then click
**Save** or press **Enter**. Enter then moves on to the next row, so
you can work down the register.

Right-click a row, or press **Shift+F10** or the Menu key, for more:

| Command | What it does |
|:---|:---|
| Edit | Opens it for changing |
| Split | Opens it with the split panel |
| Mark cleared / Mark unmarked | Sets or clears the `c` in Clr |
| Go to other side of transfer | Opens the other account's register at this transaction |
| Move… | Moves it to another account (see below) |
| Schedule this… | Makes a schedule from it (see [Scheduled Transactions](scheduled.md)) |
| History… | Every change made to it: the field, before, and after |
| Void | Keeps the transaction but makes its amount zero |
| Delete | Removes it |

**Undo** (**Ctrl+Z**, or **Edit > Undo**) takes back the last change
in a register: an entry, a change, a move, or a delete.

**Move…** fixes a transaction entered in the wrong account, such as
the wrong credit card. Choose the right account and click **OK**. The
transaction leaves this register and appears in that one, unmarked;
nothing else about it changes. Move works between checking, savings,
cash, and credit card accounts. A reconciled transaction cannot be
moved: unreconcile it first.

### The keyboard

With a row selected:

| Key | What it does |
|:---|:---|
| ↑ ↓ | Previous or next row |
| Home, End | First or last row |
| Page Up, Page Down | A page up or down |
| Enter | Change the row |
| Space | Mark it cleared, or unmark it |
| Delete | Delete it |
| Insert, Ctrl+N | Go to the entry line |
| Shift+F10, Menu key | The right-click menu |

## Filter the Register

The bar above the rows narrows what's shown: **From** and **To**
dates, **Payee**, **Category**, **Tag**, and **Cleared** (All,
Unmarked, Cleared, or Reconciled). **Clear all** shows everything
again.

## Search Every Account

**Ctrl+F**, or **Edit > Find**, puts the cursor in the search box on
the navigation bar. Type and press **Enter**: the search window lists
the transactions whose payee, category, memo, note, check number,
account name, or amount matches, newest first, with how many matched.
When there are very many, the newest are shown; add a word to narrow
the search.

In a register, tick **This account** beside the box to search only
that account; **Search all accounts** in the search window widens it
again.

Click a result to go to it in its register, selected. When a word
matches a line of a split, that line is listed under its
transaction; click the line to open the transaction with its split
showing and the matching line ringed.

The search stays open in the dock at the bottom, named for what you
typed. Change the transaction, then click the search in the dock to
return to your place in the results and open the next one. The search
is run again each time you return, so the list shows your changes, and
a transaction that no longer matches is gone from it. A new search
replaces the last one; **Back** returns to an earlier one. Close the
search with its **Close** button, or by emptying the search box while
it shows.

## Find and Replace

**Edit > Find/Replace…** finds transactions that match one or more
conditions and changes them all at once:

1. Choose a field (Amount, Category, Check #, Cleared status, Date,
   Memo, Payee, or Tag), a comparison (Contains, Exactly, Starts
   with, Ends with, Greater, Less, and so on), and the value.
   Payee and Category list the names that match as you type. Choose
   one, or leave part of a name for **Contains** to find. With
   **Exactly**, Tab fills in the only name left. Leading zeros in a
   date don't matter: `2/1/2021` finds 02/01/2021, and with
   **Contains**, `2/1` finds February 1 of any year.
2. **Add row** for more conditions, joined by **And** or **Or**.
   **Show matches within splits** lists matching split lines.
3. Tick the matches to change, or use **Select all**.
4. Choose the **Replace** field, type what goes in **With:**, and
   click **Replace all**. The Replace field starts as Payee and
   changes to match whenever you change a Find field, so it's
   usually already right; changing it doesn't touch the Find rows. A
   payee or category fills in as you type, as in the register, and Tab
   takes the only payee, category, or tag left; a new name works too.

::: tip
Kansha backs up the book before **Replace all**, and one Undo
reverses the whole replacement.
:::

## Cleared and Reconciled

When a transaction shows on your bank statement or online banking,
mark it cleared: press **Space** on it, or right-click and choose
**Mark cleared**. Clr shows `c`.

Reconciling with a statement changes cleared transactions to `R`
(see [Reconciling](reconciling.md)). Reconciled transactions show in
gray, which Settings can turn off. Changing one asks first, since it
would undo work you've checked against a statement.

A closed account's transactions can't be changed until the account
is reopened (see [Accounts](accounts.md)).

## Bank and Card Downloads

The website of your bank or credit card can download an account's
activity as an OFX or QFX file (often called "Quicken" or "Money"
format). **File > Import > Bank or Card (OFX/QFX)…** matches its rows
against the transactions you typed in and adds the rest to **Review
entries**, not straight to the register. Choose the file, or drop it
on the window.

Each statement in the file goes to the checking, savings, money
market, or credit card account whose account number ends in the same
four digits (set in the account's details). If none or several do,
choose one; Kansha remembers the choice for next time. **Leave out**
skips a statement. Kansha keeps US dollars only: a statement or a row
in another currency is not imported, and the window names its currency.
Anything else in the file that can't be read is listed there too, so
you can enter it by hand.
Downloads from Vanguard and Fidelity have their own import (see
[Investments](investments.md)).

::: warning
**Importing bank downloads is experimental.** Checking, savings, and
money market files are not very well tested yet: so far only with
made-up files, not one from a real bank, and banks write them a little
differently. Back up first (see
[Backups](backups.md)), and check each import against your bank's
website. **All imports…** can roll one back. If
your bank's file doesn't work, please write to
`feedback@astryx.tools` and say which bank it is. Don't send the
file: it holds your account number and transactions.
:::

### Matching What You Typed

A row matches a transaction you typed in the same account when
the amounts are the same (a split purchase matches by its total), the
dates are close enough (10 days apart at most, unless you change
it), and the transaction has not been
matched already. Reconciled transactions match too, so a download that
reaches back past what you entered and reconciled sends only the new
rows to Review entries. The match marks your transaction cleared (a
reconciled one stays reconciled) and changes nothing else: your payee, category and splits
stay. The row does not go to Review entries.

A check is matched by its number first: a check you wrote months ago
is still found when it is cashed. A check with another number is never
taken for it, even for the same amount.

Banks post some charges late (hotels, car rentals, holidays). Change
**Match entries up to … days** in the import window, from 0 to 30,
and the list updates at once. Kansha keeps the number you imported
with for next time. A wider window catches late posting. A narrower
one is safer when you buy the same thing for the same amount often.

Before you import, the window lists each row and what happens to it.
Rows going to Review entries are shaded blue and in bold; rows to
check are shaded red. Unshaded rows match an entry.
When several transactions could match, the closest date wins; the row
is marked **⚠ Several entries could match** so you can pick another.
A transaction on the same day with a payee like the row's but another
amount is a **near match**, often a slip in the amount you typed. It
is never matched unless you choose it. **Match … (amount differs)**
keeps the amount you typed. **Match …, change it to …** sets your
transaction to the bank's amount. A split or reconciled transaction
keeps its amount: fix it in the register. Any row can be sent to
Review entries instead.

Below the rows, **Not in the download** lists the transactions in the
account, dated within the file's dates and not cleared, that no
row matches. The bank has not posted them yet, or the amount or date
was mistyped. Check them against the bank's site.

### Reconcile from the Download

After the import, Kansha offers **Reconcile …** for each account whose
file gives a balance. Type the statement date and ending balance from
your statement, as always. The transactions the download matched are
already checked, being cleared; those after the statement date are not
listed. Reconcile shows the download's rows beside your own, so you can
see what is only in one of them (see
[Compare with a Download](reconciling.md#compare-with-a-download)).

If a matched transaction has lost its `c`, import the file again: it
is cleared again.

Below the two boxes is the download's own balance and its date. It is
the balance on the day you downloaded the file, so it seldom equals a
statement's. With no statement at hand, click **Use this balance** to
reconcile to the download instead.

If a reconciliation for that account is already in progress, it opens
as it was. If some of the file's rows still wait in Review entries, the
offer and Reconcile say how many: the difference may not reach zero
until you approve or reject them. A file with nothing new still offers
Reconcile, so you can download just to reconcile.

### Rows for Review

Rows arrive with no category, marked **⚠ No category yet**. In
Review entries, **Edit** each one and choose its category, or click
**Split** to give parts of it different categories. **Approve** enters
it in the account's register, already cleared.

Amounts are what you spent. Money coming in, such as a paycheck or a
refund, is below zero and marked **Money in**; it can take an income
category. A check shows its number, which goes into the register too.

### Transfers and Card Payments

A payment from checking to your credit card is a transfer: type the
other account in brackets as its category, such as `[Checking]`. It
is in both accounts' downloads, but Kansha enters it once:

- Once the transfer is in the register, the other account's download
  matches it and marks its side cleared.
- If both rows are already in Review entries, give each the other
  account and approve them. The second one joins the transfer the
  first one entered, and the status bar says so.

### Payee Rules

The bank's names are often long and full of store numbers, like
`COSTCO WHSE #1234 SEATTLE WA`. When you change such a row's payee in
Review entries and save, Kansha offers a rule above the list: **When
the bank's name contains `COSTCO WHSE`, use payee `Costco`.** Change
the text, pick **starts with** instead of **contains**, or change the
payee, then **Save rule**. **No** saves nothing; Kansha never makes a
rule you didn't accept.

From the next download on, a row whose name matches a rule arrives
with that payee, case ignored. The first rule made wins when several
match. The bank's own name shows under the payee. A rule sets only
the payee: the category stays blank for you to choose. Rows already
waiting in Review entries, rows matched to what you typed, and
entries from the command line or a file are left as they are.

The rules are listed in **Tools > Payees** (see [Categories, Payees,
and Tags](categories.md)).

### Duplicates

Kansha knows a row by its date, amount and the bank's name for it, so
a download that overlaps the last one adds only the new rows. It
counts them: of two equal charges on one day, one received before,
the other is new. OFX and QFX files of one account can be mixed. **Start
each download about a week before the last one ended**: some banks
leave out part of the first day. A row still waiting in Review entries is
not added twice. If you have typed it in the register since, the next
import matches it and takes it out of Review entries. A row you
approved, rejected or matched is skipped. A rejection you undid
(**Edit > Undo**) makes the row waiting again.

A row you approved and whose transaction you have since deleted shows
**Imported before, since deleted**. It is skipped unless you choose
**Add to Review entries again**; it is never added twice.

**Repeats in Review entries** lists entries that wait there although
the same charge came in before. Some banks give a charge a new ID in
each download, and earlier versions of Kansha took it for a new one.
Importing removes them; the register does not change.

**All imports…** lists the downloads with the other imports. Rolling
one back takes its rows out of Review entries, deletes the
transactions approved from it, with the categories and splits you
chose for them, and puts back the cleared mark of each transaction it
matched as it was. An amount it changed to the bank's goes back too,
unless you changed it again since. Of two downloads of the same card,
roll back the newer first.

