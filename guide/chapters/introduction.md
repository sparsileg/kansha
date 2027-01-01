# Introduction

*Know where your money went. Trust every number.*

Kansha keeps your household accounts: checking, savings, credit
cards, loans, and investments. You enter what you spend and earn,
Kansha remembers the bills that come every month, and you reconcile
each account against its statement. For investments it keeps every
lot with its cost basis, so capital gains come out right at tax
time. Reports and the Insights cards show where the money went, what
you're worth, and what goes on your tax return.

Kansha is an open-source personal finance app similar to Quicken,
but without subscription fees. It reads the QIF files Quicken
exports, so years of history come with you (see [Coming from
Quicken](coming-from-quicken.md)).

*Kansha* is Japanese for *gratitude*; the brushstrokes on the
cover are the word in Japanese script.

::: {.note title="Quick Start"}
The first time Kansha starts, it asks for three things: a name for
your book, a folder for its backups, and a passphrase. Then add an
account and start entering transactions. [Getting
Started](getting-started.md) has the details.

If you'd rather look around first, choose **Load sample data** in a
new, empty book. It fills the book with three years of made-up
accounts and transactions to try things on.

Stuck anywhere? Press **F1** for help with the screen or dialog in
front of you.
:::

## Getting Help as You Go

::: {.tip title="Press F1, wherever you are"}
Whatever screen you're on, and whatever dialog you have open, press
**F1**. The part of this guide about exactly that screen or dialog
opens in a window over it. You don't lose your place: press **F1**
again, or **Escape**, and you're back where you were, and a dialog
keeps everything you typed.
:::

F1 knows where you are. In a register it explains the register; in
the Reconcile window, reconciling; in the Add Account dialog, adding
an account; on the passphrase screen, opening Kansha each day. The
help menu has it too: **Help > Help for this screen**.

In the help window, a link to another part of the guide opens that
part in the same window, and **‹ Back** returns. The title and the
buttons stay put while the text scrolls. **Open in the User's Guide**
goes on to the whole guide at that part, with its contents and
search; it isn't offered over a dialog, since the dialog would hide
the guide.

Hold the pointer over a button or a choice and a tooltip says what
it does. Many choices in dialogs also say when to pick them.

This guide is for when you want more than a tooltip: what a screen is
for, how to read it, and what to do next. [Your First
Month](first-month.md) follows a month of household money from start
to finish. [Recipes](recipes.md) walks through common jobs, and
[Something Doesn't Look Right](troubleshooting.md) explains the most
common surprises. The [Glossary](appendix-glossary.md) defines the
terms.

**Help > User's Guide** opens the whole guide inside Kansha: the
contents on the left, the chapter on the right. Type in its
search box to find every section that holds all your words, matched
from the start of a word, so "split" also finds splits; sections where
they sit close together come first. Put words in quotes,
"Roth IRA", to find them side by side. The ▲ ▼ buttons, or Enter
and Shift+Enter, step through the matches one at a time. A small
typo is forgiven: reconcile with a letter left out still finds
reconcile. Quicken's words work too, so
QuickFill finds memorized payees. **Back**
returns to the section you came from. **Help > User's Guide (PDF)**
opens this guide as a PDF in your web browser or PDF reader
application, to print or keep. It comes from astryx.tools, so it needs
the internet, and it is the guide for the newest version of Kansha.

New to Kansha? **Help > Take a Tour** points out the main areas in ten
short steps (see [Getting Started](getting-started.md)).

## What Do You Want to Do?

Start from your question and go to the screen that answers it.

| I want to… | Go to |
|:---|:---|
| Bring my Quicken history into Kansha | [Coming from Quicken](coming-from-quicken.md) |
| Add a bank, card, loan, or investment account | [Accounts](accounts.md) |
| Set up the categories my spending goes into | [Categories, Payees, and Tags](categories.md) |
| Enter what I spent or earned | [The Register](register.md) |
| Bring in a download from my bank's or card's website | [The Register](register.md), Bank and Card Downloads |
| Have Kansha remember bills and paychecks | [Scheduled Transactions](scheduled.md) |
| See what's coming up and what my balance will be | [Scheduled Transactions](scheduled.md), the Calendar |
| Check an account against its statement | [Reconciling](reconciling.md) |
| Split loan payments into principal and interest | [Loans](loans.md) |
| Record buying, selling, and dividends | [Investments](investments.md) |
| Bring in my Vanguard or Fidelity downloads (CSV or QFX) | [Investments](investments.md), Import from Vanguard or Fidelity |
| Keep a spreadsheet's shares and prices up to date | [Investments](investments.md), Holdings for a Spreadsheet |
| See where my money went | [Reports](reports.md), [Insights](insights.md) |
| Plan my spending and track it by category | [Budgets](budgets.md) |
| Get the numbers for my tax return | [Reports](reports.md), Tax reports |
| Enter a purchase from the terminal or a text file | [Entering from the Command Line](command-line.md) |
| Keep my data safe, or move it to another computer | [Backups and Restore](backups.md) |
| Take everything out, for a spreadsheet or another program | [Backups and Restore](backups.md), Take Your Data Out |
| Change dates, colors, or what opens at startup | [Settings and Themes](settings.md) |

## Your Data Stays With You

Everything you enter is stored on your own computer, in one file
called a *book*. No account is needed, and your accounts, amounts, and
transactions are never sent anywhere. Kansha uses the internet for
three things only, each one your choice, and never by itself:

| For | It asks | It sends |
|:---|:---|:---|
| **Prices**, when you click **Download prices**, if you turned on **Allow price download** in Settings | Yahoo Finance | The ticker of every security that has one and isn't hidden, even if you hold none of it, one request each. For a past day, also the dates around it |
| **Currency rates**, when you enter an amount such as `85 eur`, if you turned on **Allow currency rate lookup** in Settings | Frankfurter (frankfurter.dev) | The currency code and the transaction's date, never the amount |
| **A new version**, when you choose **Help > Check for a New Version…** | GitHub | Nothing more |

Each request also carries Kansha's version number and, as on any
website, shows the server your internet address. Nothing in it says
who you are, how many shares you hold, or what is in your book.

Some buttons and links hand a web address to another application
instead. Kansha adds nothing about you; that application tells the
site what it always does:

- This guide is part of Kansha and opens without the internet. Its PDF
  is on the Kansha website, astryx.tools: **Help > User's Guide (PDF)**,
  or **Open the PDF** in the guide, opens it in your web browser or PDF
  reader application.
- **Open downloads page**, when there is a new version, opens GitHub in
  your web browser.
- A web link in this guide opens in your web browser. There is one, to
  the IRS, in [Investments](investments.md).

Two things are outside Kansha. A service such as Dropbox sends the
files you keep in its folder, a backup folder there included. On
Windows, Kansha draws its window with Microsoft's WebView2: the
installer downloads it from Microsoft if it is missing, and WebView2
updates itself and can send Microsoft diagnostic data and crash
reports. Your Windows privacy settings control some of that; Kansha
doesn't.

The book is encrypted, unless you choose to have no passphrase. Without
your passphrase, the file can't be read, by anyone.

::: why
Encryption protects you if the computer or a backup drive is lost or
stolen. It also means that **nobody can recover your book if you
forget the passphrase**: not Kansha, not its author, not a computer
shop. Keep the passphrase in a password manager, or written down
somewhere safe, from the day you set it.
:::

Kansha backs up the book by itself: when you close it, a few minutes
after you change something, and before any big change such as an
import. A backup on the same disk doesn't survive a failed disk, so
choose a backup folder somewhere else: a USB drive, a network drive,
or a cloud-synced folder (see [Backups and Restore](backups.md)).

## New Versions

**Help > Check for a New Version…** asks GitHub, where Kansha is
published, for the newest version. It says **You have the latest
version**, or **Version … is available** with a button that opens the
downloads page in your browser. Kansha never checks by itself and
never installs anything: download the new version and install it over
the old one. Your book stays as it is; Kansha backs it up first if the
new version needs to update it.

## Moving Around

::: {.shot id="main-window"}
The main window with a checking account's register open: the menu
bar, the navigation bar with its buttons and the Search box, the
Accounts panel on the left, and the status bar.
:::

Across the top is the **menu bar**: File, Edit, Tools, Reports,
Budget, and Help. At its right end are the book's name and the theme, font, and
text size lists.

Under it is the **navigation bar**. Its buttons go straight to the
screens you use most; to start with, Insights, Reminders, Calendar,
Reconcile, and Investments. You choose its buttons and their order
in **Edit > Navigation Bar…**: any menu item or any account can have
a button. The Reminders button shows how many reminders are due.

At the left end of the navigation bar are **Back** and **Forward**.
They step through the screens you've visited since the book was
opened, like a web browser's. Hold the pointer over one to see where
it goes. At the right end is the **Search** box: type a payee, a
category, a memo, a check number, or an amount to find every
transaction that matches.

The **Accounts** bar sits under the navigation bar. Click the
triangle at its left to open the Accounts panel, the list of all
your accounts with their balances, grouped by type; click an account
to open its register. With the panel closed, click the rest of the
bar to drop the list down instead. The gear at its right arranges
the list. **Edit > Settings…** puts the panel on the left or the
right.

On the same row, on the other side, is the **status bar**. Kansha
reports there when it has made a backup or saved an export. A note
clears itself after 30 seconds. An alert, such as a backup that
failed, is in bold, flashes, and stays for a minute.

### Windows and the dock

Reports, searches, the Calendar, Reminders, Reconcile, and
Investments each open in a window that fills the space under the bars. Several can be
open at once. The ones underneath wait in the **dock**, a row of
labels at the bottom of the main window; click a label to bring that
window back to the top. As the dock fills, the labels shorten; point at
one to see its whole name. Opening an account's register leaves the
windows in the dock.

### Keyboard shortcuts

| Keys | What they do |
|:---|:---|
| F1 | Help for the screen or dialog in front of you; F1 again closes it |
| Ctrl+N | A new transaction in the register |
| Ctrl+Z | Undo the last change in a register (outside a text field) |
| Ctrl+F | Put the cursor in the Search box |

In a dialog, Tab moves from field to field and stays inside it, and Esc
closes it. A question that would delete something starts on **Cancel**:
press Tab to change to another button, then Enter.

On a Mac, use Cmd for Ctrl. The register itself works entirely from
the keyboard (see [The Register](register.md)).
