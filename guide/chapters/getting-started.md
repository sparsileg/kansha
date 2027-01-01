# Getting Started

::: {.note title="At a glance"}
Install Kansha, then answer the three questions on its setup screen:
a name for the book, where its backups go, and the passphrase that
locks both. After that, Kansha asks for the passphrase each time it
starts. (You can also choose to have none.)
:::

## Install Kansha

Kansha runs on Kubuntu and other Ubuntu-based Linux systems, and on
Windows. Both installers are on the **Releases** page of Kansha's
GitHub repository. Download the newest one for your system.

### Kubuntu and Ubuntu

Download `Kansha_amd64.deb`, open a terminal in the folder you saved
it to, and install it:

```
sudo apt install ./Kansha_amd64.deb
```

Kansha then appears in the application menu. To install a newer version, do the
same with the newer file; your books and settings stay as they are.

### Windows

Download `Kansha_x64-setup.exe` and run it.

The installer isn't signed, so Windows may show a blue box saying
**Windows protected your PC**. Click **More info**, then **Run
anyway**. The installer puts Kansha in the Start menu.

::: why
Signing an installer means buying a certificate every year, which a
free, single-user app doesn't need. The warning only says that
Windows doesn't know who made the file. Download Kansha only from its
own Releases page, and the file is the one that was built there.
:::

### Uninstall Kansha

Uninstalling removes the app, not your books or backups.

- **Kubuntu and Ubuntu:** `sudo apt remove kansha`.
- **Windows:** Settings > Apps > Installed apps, Kansha, Uninstall.
  Leave **Delete the application data** unticked. Ticked, it deletes
  Kansha's data folder, and with it any book kept there, the one
  Kansha suggests at setup included. Backups in other folders stay.

Install Kansha again and it opens the same book.

## Set Up Your First Book

A **book** is where Kansha keeps everything: your accounts,
transactions, categories, schedules, and settings. It is two files
side by side in one folder: `<name>.db`, the data, and `<name>.key`,
the key that unlocks it (a book without a passphrase has no `.key`
file). Most people need one book.

The first time Kansha starts, it shows the **Set up** screen. It has
three steps, top to bottom.

::: {.shot id="setup-screen"}
The Set up screen on first start: 1. Book with Create a new book
chosen, the Name and Folder, Start with; 2. Backup folder;
3. Backup passphrase with its warning.
:::

### 1. Book

Leave **Create a new book** chosen. (If you already have a Kansha
backup, choose **Restore from a backup** instead; see [Backups and
Restore](backups.md). To use a book you already have, for example on
a USB drive, click **Open an existing book…**.)

**Name** is the book's name. It becomes the name of the book's files
and of its backups, so it can use only letters, digits, `-`, and
`_`, up to 40 of them: `household`, `kansha`, `smith-family`.

**Folder** is where the book's files go. Kansha suggests its own
data folder; click **Browse…** to choose another.

**Start with** decides what the new book holds:

- **Empty** has only the few categories Kansha itself needs. Choose
  it if you're going to import your Quicken data, which brings its
  own categories.
- **Standard categories** adds a ready-made list of household
  categories, such as Food:Groceries and Tax:Fed, with the
  tax-related ones already marked and matched to their lines on the
  tax forms.
  Choose it if you're starting fresh.

::: note
A book from a very early Kansha, before books were encrypted, is
encrypted here and the old file deleted, unless you tick **No
passphrase**. Deleted isn't wiped: until the
disk is written over, a recovery tool could still find it. That
matters only if you sell or give away the disk.
:::

### 2. Backup folder

Kansha makes backups by itself, and they all go to this folder. It
starts as your Downloads folder.

Click **Browse…** and choose a folder that isn't on this computer's
disk: a USB drive, a network drive, or a folder that a cloud service
such as Dropbox or OneDrive keeps in sync.

::: why
A backup in Downloads is on the same disk as the book. If the disk
fails or the computer is lost, both go together. A backup somewhere
else is the only copy that survives.
:::

### 3. Backup passphrase

Type a passphrase twice. It unlocks the book, and every backup of
it.

::: {.note title="Write it down now"}
**If the passphrase is lost, the book and every backup are lost with
it.** Kansha can't recover it and can't open the book without it.
Before you click Create book, save it in a password manager or write
it down and keep it somewhere safe.
:::

A passphrase is easier to remember and harder to guess than a
password: four or five ordinary words with spaces between them, such
as `copper kettle on the porch`, is a good one. You'll type it each
time Kansha starts. With fewer than 12 characters, Kansha says it's
short; it takes it anyway. Whoever gets hold of a backup, from a synced
folder or a lost drive, can try as many passphrases as they like, so
length is what protects it.

If you don't want a passphrase, tick **No passphrase**. Then nothing
is encrypted: anyone who can read the book's files or its backups can
read everything in them. You can change this later, either way; see
[Books Without a Passphrase](backups.md#books-without-a-passphrase).

Click **Create book**. The window grows to its working size and the
new book opens.

## Your First Look

A new book has no accounts, so Kansha shows **No accounts yet** with
two buttons:

- **New account…** starts your own book. [Accounts](accounts.md)
  explains the account types and what to enter. Start with your main
  checking account, with its balance from your last statement.
- **Load sample data** fills the book with about three years of
  made-up accounts, transactions, schedules, and investments, ending
  a few weeks from today. Use it to try Kansha out.

::: tip
Try the sample data in a book of its own: make a book called
`sample` (**File > New…**), load the sample data there, and click
around as much as you like. When you're done, **File > Recent**
switches back to your real book.
:::

::: tip
Not sure what a screen or a dialog is for? Press **F1**. The part of
this guide about it opens over it; **F1** again or **Escape** closes
it, and you carry on where you were.
:::

If you're coming from Quicken, don't add accounts by hand: import
them, with their history (see [Coming from
Quicken](coming-from-quicken.md)).

### Take the tour

**Help > Take a Tour** points out Kansha's main areas in ten short
steps: the account list, a register, entering a transaction,
Investments, Insights, budgets, reports, Settings, and backups. You
only look; the tour changes nothing in your book. **Next** and
**Back** move through it, and **Skip** or **Escape** ends it at any
step. When it ends, you're back on the screen you started from. Each
step has a link to its part of this guide; following it ends the
tour.

The tour shows more in a book with a few accounts. If yours has no
cash, checking, savings, credit card, or investment account, the
first step says which to add. You can add them first or take the tour
as it is.

## Opening Kansha Each Day

From then on, Kansha starts with a small window showing the book's
name and asks for the **Backup passphrase**. Type it and click
**Open**. A wrong passphrase is simply asked for again. A book without
a passphrase opens at once; to change to another book, use the **File**
menu.

::: {.shot id="passphrase-screen"}
The small passphrase window with the Kansha mark, the book's name and
path, the Backup passphrase box, and the links underneath.
:::

A book can be open in only one Kansha window at a time. If you see
**this book is already open in another Kansha window**, go to that
window, or close it first.

Kansha opens the book you used last. Under the passphrase box are
links for the other choices:

- **Open:** followed by the names of the other books used on this
  computer. Click one to open it instead.
- **Open another book…** picks a book's `.db` file from a folder.
- **Create a new book…** makes a new book beside the others.
- **Restore from a backup…** brings back a book from one of its
  backups.

When the book opens, Kansha shows the screen chosen in Settings,
Insights to start with (see [Settings and Themes](settings.md)).

When you're done, close the window or choose **File > Exit**. Kansha
backs up the book as it closes.

## Pick a Theme and Text Size

Three lists at the right end of the menu bar change how Kansha looks:

- **Theme**: Nordic (the default), Light, Dark, Classic (which looks
  like Quicken 2013), and Matrix (green on black).
- **Font**: System (your computer's own), Arial, Verdana, or Courier
  New.
- **Font size**: from 10 to 24 pixels; 13 is the default. Everything
  grows with it, the columns too.

Changes take effect at once. These three are kept for this computer,
not in the book, so the passphrase window uses them too.

## Where Kansha Keeps Things

| What | Kubuntu | Windows |
|:---|:---|:---|
| Books, unless you chose another folder | `~/.local/share/tools.astryx.kansha/` | `%APPDATA%\tools.astryx.kansha\` |
| This computer's settings: theme, font, window size, recent books | `~/.config/tools.astryx.kansha/config.json` | `%APPDATA%\tools.astryx.kansha\config.json` |
| Backups | The backup folder you chose | The backup folder you chose |

A book can live anywhere, a USB drive included. To move one, close
Kansha and move both its files, `.db` and `.key` (if it has one), together; then
start Kansha and open it with **Open another book…**. The empty
`.lock` file beside them can stay behind; Kansha makes a new one.

::: note
Every other setting, such as the date format or which screen opens
at startup, is kept inside the book. It moves with the book and
comes back when a backup is restored.
:::
