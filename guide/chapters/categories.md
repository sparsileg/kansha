# Categories, Payees, and Tags

::: {.note title="At a glance"}
A **category** says what money was for: groceries, salary, rent. A
**payee** says who it went to or came from. A **tag** marks
transactions across categories, such as everything for one trip.
Each has its own list under **Tools**, where you can rename, hide,
merge, and delete.
:::

## Categories

Every transaction line has a category, or a transfer account instead
(see [The Register](register.md)). The reports add up the categories
to show where money came from and went.

Each category is **Income** or **Expense**. Categories nest: a
category can sit under another, and its full name is the path, with
`:` between the levels, such as `Auto:Fuel` or `Tax:Fed`. A report
can show the parent with its subcategories folded in or spread out.

### The category list

Choose **Tools > Categories**.

::: {.shot id="category-manager"}
Tools > Categories with the list of categories on the left and the
selected category's Name, Kind, Parent, Tax-related, Tax line, and
Hidden fields on the right, with Merge into below.
:::

The **Used** column says how many transactions, scheduled
transactions, and loans use each category. A transaction counts once
however many of its split lines are in the category, and a parent
counts only its own uses, not its subcategories'. A row shown in
reverse (light on dark in a light theme), with **0 unused**, is used
by nothing and can be deleted. A parent with subcategories and a
built-in category show a plain 0, as they can't be.

Click a category to see and change it:

| Field | What it's for |
|:---|:---|
| Name | The category's own name, without its parent. It can't contain `:`, and no other category under the same parent can have it |
| Kind | Income or Expense. It can't change once the category is created |
| Parent | The category it sits under, or **(top level)** |
| Tax-related | Ticked when the category matters for taxes |
| Tax line | The line of the tax form it belongs on |
| Hidden | Keeps it out of the lists you pick from |

**New** adds a category. To make a subcategory, set its **Parent**.
To move a category, with everything under it, to another place,
change its Parent.

You can also make a category as you type it in the register: type a
name that isn't in the list, and Kansha asks whether to create it.

### Tax lines

A tax-related category with a tax line set shows up on the **Tax
Schedule** report under that line, such as Schedule A, medical and
dental, so the report reads like the form (see [Reports](reports.md)).
The Standard categories come with the usual ones set already.

### Built-in categories

A few categories belong to Kansha itself:

| Category | What it holds |
|:---|:---|
| Opening Balance | Each account's starting balance |
| Uncategorized | Lines entered with no category |
| Balance Adjustment | What reconciling adds to make an account match its statement |
| Tax Withheld | Tax held back from an investment payment |
| Dividends, interest, capital gains | Investment income, filled in by the investment register |

Only a built-in category's tax settings and **Hidden** can change.

### Merge, hide, or delete

- **Merge into** moves every transaction from this category to the
  one you choose, then removes this one. Use it to clean up two
  categories that mean the same thing.
- **Hidden** keeps a category you no longer use out of the lists,
  while its old transactions stay where they are. Reports still show
  it.
- **Delete** works only for a category that has no subcategories
  and that no transaction, scheduled transaction, or loan uses.
  Built-in categories can't be deleted. To delete a parent such as
  `Cars`, first move its subcategories under another **Parent**, or
  merge `Cars` instead, which takes its subcategories along. For
  anything else, hide it or merge it.

::: tip
Merging can't be taken back with Undo, but Kansha backs up the book
first. Look at the category in a report before you merge, so you
know what's moving.
:::

## Payees

A payee is created the first time you type a new name in the register.
Kansha offers it again as you type, in any case: `walmart` finds
`Walmart`. It fills in only the name. A payee with a scheduled bill
asks whether this is its next one (see [The Register](register.md)).

Choose **Tools > Payees** to see the list. **Show hidden payees**
adds the hidden ones. **Used** says how many transactions, scheduled
transactions, loans, and payee rules use each payee, right beside its
name. A
row shown in reverse, with **0 unused**, is used by nothing and can
be deleted.

Click a payee to:

- change its **Name**, which renames it on every transaction;
- tick **Hidden**, so it's no longer offered as you type;
- **Merge** it into another payee, so a misspelling such as
  `Kroger's` joins `Kroger` (its payee rules move too);
- **Delete** it, if nothing uses it.

A payee no transaction, schedule, or loan uses isn't offered as you
type. After Find/Replace changes every `Walmrt` to `Walmart`,
`Walmrt` stops coming up; it stays in the list until you delete it,
or until Data Cleanup does.

### Payee rules

Below the list, **Payee rules for bank and card downloads** lists the
rules that rename a download's rows as they arrive (see [The
Register](register.md)). Each says what the bank's name contains or
starts with, and the payee to use. **Add rule** makes one; **Edit**
changes one; **Delete** removes it. Rows a rule already renamed keep
their payee. Two rules can't have the same text and kind.

### Cleaning up unused payees

**Edit > Data Cleanup…** removes payees nothing uses. Tick **Clean up
unused payees**; the number beside it says how many there are,
hidden ones included. **Show…** lists them. **Clean up** deletes them
all and the dialog says how many went. This can't be undone, though
Kansha makes a backup first. A payee a transaction, schedule, loan,
or payee rule uses is never touched.

Settings decides whether names are capitalized, and whether only
payees used in the last few months are offered (see [Settings and
Themes](settings.md)).

## Tags

A tag marks transactions that belong together but have different
categories: everything for a vacation, a rental property, or a
wedding. Quicken calls them classes.

Choose **Tools > Tags** to list them. **Used** says how many
transactions and scheduled transactions carry each tag, each
transaction once. A row shown in reverse, with **0 unused**, can be
deleted. **New** adds one; click one to change its **Name**, hide
it, **Merge** it into another, or **Delete** it.

In the register, type the tag in the **Tag** column. In a split,
each line can have its own tag. Every spending and tax report can be
filtered to one tag or a few (see [Reports](reports.md)).

::: tip
Use a tag instead of a new category when the question is "how much
did this one thing cost?" Groceries on vacation are still groceries;
tag them `Maine 2026` and the trip's total is one report away.
:::
