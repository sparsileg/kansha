# Backups and Restore

::: {.note title="At a glance"}
Kansha backs up the book by itself: when it closes, a few minutes
after a change, and before anything big. Each backup is one
file in the backup folder, encrypted and opened with the book's
passphrase, if it has one. **File > Restore…** brings a book back from one, and
shows what you'd gain or lose first.
:::

## How Backups Work

A backup is a single `.zip` file holding the whole book, encrypted
with the backup passphrase unless the book has none. Its name says which version of Kansha,
which book, when, and why:

```
Kansha-0.118.0-household-1791829805-close.zip
```

The long number is the time, in seconds since the start of 1970 (Unix
time): the higher, the newer. **Verify backup…** and **File >
Restore…** show it as a date and time, and your file manager shows the
file's own date. In the backup made before an upgrade, the version is
the one you upgraded from. Backups from before 0.118.0 keep their
names, such as `household-20261012-183005Z-close.zip`, and work as
before. The last word is the kind:

| Kind | Made |
|:---|:---|
| manual | When you choose **File > Back Up Now** |
| close | When the book closes |
| timeout | A few minutes after a change, while you work |
| bulk | Before a change to many transactions, such as a merge or Replace all |
| import | Before an import |
| migration | Before a new version of Kansha updates the book |
| restore | Before a restore replaces the book |

::: why
A backup made just before a big change means the change can always
be taken back, however it goes. That's why Kansha doesn't ask: the
backup costs a second and could save the book.
:::

## Settings > Backups

Choose **Edit > Settings…** and **Backups**.

::: {.shot id="settings-backups"}
Settings, Backups page: the Backup folder with Browse… and Use
Downloads, the three numbers for keeping backups, and the Backup
tools list with Apply.
:::

- **Backup folder**: where every backup goes. **Browse…** picks
  another; **Use Downloads** goes back to Downloads. If the folder
  goes missing, such as a USB drive that isn't plugged in, Kansha
  says **⚠ This folder is missing…**.
- **Keep the newest automatic backups**: 10 to start with.
- **… plus one per month for (months)**: 12 to start with, so a year
  of month-end backups stays too.
- **Back up after a change (minutes, 0 = off)**: 5 to start with.

Kansha removes older automatic backups beyond those. **Manual
backups are never removed**; delete them yourself when you no longer
want them. Another book's backups are left alone too, even when both
books have the same name and share the folder.

::: tip
Make the backup folder one that's copied off the computer: a cloud
folder such as Dropbox or OneDrive, or a network drive. The backups
are encrypted, so a cloud service can store them but can't read
them. (Backups of a book without a passphrase are not.)
:::

### Backup tools

Pick one from **Backup tools** and click **Apply**:

- **Change backup passphrase…**: a new passphrase for the book and
  for backups made from now on. Older backups keep the passphrase
  they were made with; keep a note of it as long as you keep them.
- **Remove passphrase…** and **Set a passphrase…**: see [Books Without
  a Passphrase](#books-without-a-passphrase).
- **Show database key…**: after the passphrase, shows the key that
  unlocks the book file itself. With it, a database tool such as DB
  Browser for SQLite (SQLCipher build) can open the book to look,
  not to change.
- **Verify backup…**: opens a backup, checks it, and says **✓ The
  backup opens and passes the integrity check.**

::: tip
Once a month, run **Verify backup…** on the newest backup. A backup
you've never opened is only a hope.
:::

## Books Without a Passphrase

A book can be kept without a passphrase. Kansha then opens it at once,
without asking, and neither the book nor its backups are encrypted.

::: {.note title="Who can read it"}
**Anyone who can read the files can read everything in them**: someone
using your login on this computer, whoever finds a lost laptop or USB
drive, and the cloud service your backups are copied to. Choose this
only if you accept that.
:::

Tick **No passphrase** when you make the book, on the Set up screen or
in **File > New…**. For a book you already have, pick from **Settings >
Backups > Backup tools**:

- **Remove passphrase…** asks for the current passphrase, then keeps
  the book without one. Older backups still need the passphrase they
  were made with, so keep your record of it.
- **Set a passphrase…** encrypts the book and the backups made from
  now on. Older backups stay unencrypted: delete them if nobody else
  should read them.

Kansha backs up the book before either change, and nothing in the book
changes. Copies of files you imported earlier stay as they were kept.

## Restore

Choose **File > Restore…**, or **Restore from a backup…** on the
passphrase screen, and click **Choose backup file…**.

::: {.shot id="restore"}
The Restore from backup window: the backup's Book, Made, Kind, Kansha
version, and Schema version, and the table comparing transactions
and balances in the backup with the current book.
:::

Kansha opens the backup and shows:

- the **Book** it came from, when it was **Made**, its **Kind**, and
  the **Kansha version** and **Schema version** that made it (for a
  backup made before an upgrade, also the version you upgraded from);
- each account's **Transactions** and **Balance**, in the backup and
  in the current book;
- how many problems its integrity check found, if any, and what
  another program changed in it;
- whether the restored book will have a passphrase, if that differs
  from the current one: it's the same as in the backup;
- what's **Only in the backup**, and what's **Only in the current
  book (lost by restoring)**.

**Show only rows that differ** hides the accounts that match.

Restoring replaces the whole book with the backup. Kansha backs up
the current book first, as a **restore** backup, so even a restore
can be undone.

From the passphrase screen the current book isn't open, so Kansha can't
back it up or compare it, and the window says so. Instead it keeps a
copy of the book's files beside it, named like
`household-before-restore-20261012-183005Z`. To get that book back, use
**Open another book…** and its old passphrase. Kansha never deletes the
copy; delete it yourself when you no longer need it.

To restore another book's backup into this one, tick **Replace this
book with the other book's data**. Kansha asks so it doesn't happen
by mistake.

::: note
A backup from a newer version of Kansha can't be opened by an older
one. Install the newer Kansha first.
:::

## Take Your Data Out

**File > Export > All Transactions (CSV)…** writes every transaction
to one file that any spreadsheet opens, to keep, to look through, or
to move to another program. Choose the dates (**All dates** to start
with) and click **Export**. The file goes to your Downloads folder and
never replaces an earlier one.

Every account is in it, closed ones too. Each row has its date,
account, payee, category, tags, memo and amount; an investment
transaction also has its action, security, shares, price and
commission.

- A split has a row for each of its lines. The number in the
  **Transaction** column is the same for all rows of one transaction.
- A transfer has a row in each of its two accounts.
- An account's amounts add up to its balance; an investment account's
  add up to its cash.
- A voided transaction is there at 0.00, with **Void** under
  **Cleared**.
- Shares that leave an account are negative, so its **Shares** column
  adds up. Stock splits have no number there: their ratio is under
  **Action**.
- **All dates** includes transactions you have dated ahead, so the
  amounts add up to the balance after those.
- Notes attached to a transaction are not in the file.

::: warning
The file is not encrypted: anyone who has it can read it. Delete it
when you no longer need it. It isn't a backup either; Kansha can't
restore a book from it.
:::

## Move to Another Computer

1. On the old computer, choose **File > Back Up Now**.
2. Copy that backup to the new computer, or use the shared backup
   folder.
3. Install Kansha on the new computer. On the **Set up** screen,
   choose **Restore from a backup**, pick the file, and type its
   passphrase, if it has one.

Or copy the book's two files, `.db` and `.key` (only `.db` for a book
without a passphrase), and open them with
**Open another book…** (see [Getting Started](getting-started.md)).

## Integrity Check

**File > Integrity Check** checks the whole book: every transaction
balances, each holding's shares equal its open lots, lots keep their
cost basis, a return of capital lowers the basis before it counts as
a gain, nothing points at something that isn't there, and the book
itself works the way Kansha made it (a line that says something "was
not made by Kansha" means another program changed the file). It
only looks; it changes nothing. It ends with **No problems found.**
or a list of what's wrong. Below that it shows how much room the
change history (see History, next) takes: its number of entries, its
size, and its share of the book. **Settings > Data** can run it each
time the book opens.

## History

Every change to the book is recorded. **History…**, in a register's
right-click menu, the investment entry dialog, or the account
dialog, lists a transaction's or account's changes: the **Field**,
the value **Before**, and the value **After**. A payee, category or
account deleted since shows its number and "(deleted)". **File > Integrity
Check** shows how much room the record takes.

## New Books and Year-End

**File > New…** makes another book. Besides **Empty** and **Standard
categories**, it can start as a **Copy of this book**, with a choice
of balances:

- **Zero**: the accounts and categories, no transactions.
- **Carry each balance**: each account starts with its balance on
  the **carry date**.
- **Carry, and keep transactions after the carry date**.

**File > Rename Book…** renames the book and its files; it asks for
the passphrase, if there is one.

::: tip
There's no need to start a new book each year. A Kansha book holds
decades without slowing down, and reports pick any dates you like.
:::
