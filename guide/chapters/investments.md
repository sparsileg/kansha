# Investments

::: {.note title="At a glance"}
An investment account holds securities as well as cash. Each buy,
sell, dividend, or reinvestment is entered in the account's register
through a dialog that knows what the action needs. Kansha keeps the
**lots** (which shares were bought when, and for how much) so it can
work out capital gains. The **Investments** screen shows every
holding at today's prices.
:::

## Investment Accounts

The investment types are Brokerage, Traditional IRA, Roth IRA, HSA,
401(k)/403(b), Donor Advised Fund, and 529 education savings (see
[Accounts](accounts.md)).
Each has:

- its **holdings**: shares of securities, in lots;
- its **cash**, kept in the account itself or in a linked checking
  or savings account;
- a **tax treatment**, which decides whether its income and gains
  show on the tax reports;
- a **default lot method**, which decides which lots a sale takes.

## Securities

A security is a stock, fund, bond, or anything else with shares and
a price. Choose **Tools > Securities** to list them.

::: {.shot id="securities"}
Tools > Securities with the list on the left and one fund's Name,
Ticker, Type, Class, and the Prices table on the right, with Import
prices…, Seed lots…, and True up lots… below.
:::

| Field | What it's for |
|:---|:---|
| Name | The security's name |
| Ticker | Its symbol, such as `VTI`; price downloads use it |
| Type | Stock, ETF, mutual fund, bond, money market, CD, or other |
| Class | Its asset class, for the Asset Allocation report: US equity, US small/mid, Intl (international) equity, Emerging mkts, Short-term, Intermed (intermediate), Long-term, and Intl bonds, TIPS (inflation-protected), Muni bonds, Cash, Real estate, Commodities, Other |
| CUSIP | Optional |
| Notes | Anything you like |
| Hidden | Keeps an old security out of the lists and price downloads |

**New security** adds one; a new security takes its type's usual
asset class.

**Split across classes** is for a fund that holds several kinds of
investment, such as a balanced fund (60% stocks, 40% bonds) or a
target-date fund. Tick it, then list each class with its percent;
**Add class** adds a row and **×** removes one. The percents must
add up to exactly 100, with at most two decimals. The Asset
Allocation report then splits the fund's value across those classes.
The securities list shows its mix, such as "US equity 60%, Intermed
bonds 40%". A target-date fund's mix changes over the years; update
it when the fund publishes a new one.

**Delete** works only for a security no transaction uses; hide it
otherwise.

## The Investment Register

Click the account in the Accounts panel.

::: {.shot id="investment-register"}
A brokerage register: rows with Date, Action, Security, Shares,
Price, Comm., Amount, Cash, Clr, and Memo, a reinvestment and a sale
among them, and the line New transaction: type or click here at the
bottom.
:::

| Column | What it holds |
|:---|:---|
| Date | The trade date |
| Action | Buy, Sell, Dividend, and so on |
| Security | What was bought, sold, or paid |
| Shares, Price, Comm. | The shares, the price per share, and the commission |
| Amount | The money involved |
| Cash | The account's cash after this transaction |
| Clr | `c` or `R`, as in any register |
| Memo | A note |

A cash balance below zero shows **⚠ below zero**: usually a missing
deposit or a sale entered after the buy it paid for.

### Export to check against your broker

To compare the register with your broker's activity download, choose
**File > Export > Investment Transactions (CSV)…**. Pick the
**Account** (the one whose register you were viewing is already
chosen) and a **Date range** (Year to date at first, or Custom
dates), and click **Export**. Every transaction in the range goes to a
CSV file in your Downloads folder, oldest first, with the register's
columns; the status line says where. Shares and prices are written in
full (87.251, 15.39643), not rounded as the register shows them, so
a typo of a thousandth of a share stands out. Shares that leave the
account are negative, so the **Shares** column adds up; stock splits
have no number there. Cash is the running balance, as in the register.

## Enter a Transaction

Click the line **New transaction: type or click here**, or start
typing on it. The entry dialog opens. Choose the **Action** first;
the fields change to suit it.

::: {.shot id="investment-entry"}
The investment entry dialog for a Sell: Trade date, Security, Shares,
Price per share, Commission, Net proceeds, and the lot picker listing
the open lots with Shares to take.
:::

| Action | What it records |
|:---|:---|
| Buy | Shares bought with the account's cash; enter **Total cost** |
| Sell | Shares sold; enter **Net proceeds** |
| Dividend, Interest | Cash paid by a security |
| Reinvest dividend | A dividend used to buy more shares |
| Reinvest ST / LT capital gain | A capital gain distribution used to buy more shares |
| ST / LT capital gain distribution | A fund's capital gain paid as cash |
| Return of capital | Cash paid back, which lowers the cost basis |
| Stock split | **Old shares** become **New shares**; cost stays the same |
| Transfer shares | Shares moved to another of your investment accounts, lots and all |
| Shares added | Shares that arrived without cash: enter **Cost basis** and **Originally acquired** |
| Shares removed | Shares that left without cash, such as a gift to charity |
| Roth conversion | Shares or cash moved from a traditional IRA to a Roth |
| QCD | A qualified charitable distribution: cash from a traditional IRA straight to a charity |
| Cash in, Cash out | Money moved into or out of the account: from or to a bank account, a category, or another investment account |
| Fee | A fee charged to the account |
| Tax withheld | Tax held back from a payment; choose a **Category** for state tax |
| Misc income, Misc expense | Anything else |

The fields every action shares:

- **Trade date** and **Settlement date** (optional).
- **Shares**, **Price per share**, and **Commission**. Kansha works
  out shares × price, with the commission, and shows it under the
  amount; leave the amount empty to take it.
- For a buy or sell, the amount is shares × price ± commission, and
  the fields keep to it. Of **Price per share** and the amount, the
  one you typed last stays and the other follows when you change
  **Shares** or **Commission**. Until you type either, the price
  stays: add a missed fee to a saved sale and its net proceeds
  change. The field Kansha filled in is shown in italics; type over
  it to keep your own figure.
- For a reinvestment, the amount is the dividend paid and stays.
  Changing **Shares** or the amount works out **Price per share**
  again; a price you type after that is kept.
  With no security, a dividend is reinvested in the account's cash
  (its money market held as cash). An account that holds its money
  market as a security needs the fund chosen, such as VMFXX.
- **Memo**.

The buttons at the bottom:

- **Enter/Next** saves and opens a fresh dialog for the next one.
- **Enter/Done** saves and closes.
- **Reset** clears the dialog; **Cancel** closes it without saving.
- When changing an existing transaction: **Delete** and
  **History…**.

::: note
A dividend, interest, or capital gain distribution needs no
category: Kansha files it under its built-in investment income
categories, where the Investment Income and Tax Schedule reports
find it.
:::

### Gifts of shares

To give shares to a charity, choose **Shares removed**, and under
**Given to (optional; needs the price)** name the charity and enter
the price on the day. Kansha records the gift at shares × price,
with no gain, and the Tax Schedule flags non-cash gifts over $500 as
**(Form 8283 needed)**.

### Roth conversions

Choose **Roth conversion** in the traditional IRA. Enter the **Value
converted**, the **To Roth IRA** account, any **Federal tax withheld**
and **State tax withheld**, and the **Nontaxable part** if some of
the money was already taxed (from Form 8606 or the plan's 1099-R).
With no security chosen, the conversion is in cash. Tax withheld is
paid from the IRA's cash on top of the value converted; leave it
empty if you pay the tax from elsewhere.

### Cash to or from a bank account

Choose **Cash out** for money going to your bank account, or **Cash
in** for money coming from it, and pick the account under **From or
to**. With a checking or savings account there is a **Payee**, filled
in with this account's **Institution** (see [Accounts](accounts.md)).
Change it or clear it as you like; when you type, Tab fills in the
only payee left in the list. The bank account's register shows
it too. To give an older transfer a payee, open it here and type one.

### Cash rollovers between investment accounts

To move cash from one investment account to another, such as a
rollover from one IRA to another, choose **Cash out** and, under
**From or to**, pick the other account from **Investment accounts**.
Kansha takes the cash from this account and adds it to the other.
The other account's register shows the move as **Cash in**, and the
Security column names the other account in both registers. To change
or delete the move, open it in the account it was entered in.

Reports don't count cash moved between two retirement accounts as
income. Cash from a retirement account to a taxable account is
counted as Retirement Distributions.

Kansha won't let a Cash out move cash from a traditional IRA or
401(k) into a Roth IRA, because that is a conversion: use **Roth
conversion** instead. An account that keeps its cash in a bank
account isn't listed: pick the bank account instead.

### Qualified charitable distributions (QCD)

A QCD pays a charity straight from a traditional IRA. It is not
taxable income, and it is not a Schedule A deduction either.

Choose **QCD** in the traditional IRA (other accounts don't offer
it). Type the charity in **Payee (charity)**: a new name joins your
payee list, and a payee you know fills in its usual category. Pick
the **Charity (category)**, such as Charity, and enter the
**Amount**. The register shows the charity in the Security column,
and the Itemized Payees report lists the gift under it.

Kansha then:

- takes the money from the IRA's cash;
- counts it as Charity spending in Income/Expense and budgets, not as
  Retirement Distributions income;
- lists it on the Tax Schedule under 1099-R **Qualified charitable
  distrib.**, and leaves it off Schedule A.

::: note
Don't record a QCD as a cash out to checking and then a check to the
charity: reports would count it as a taxable distribution, and the
gift as a Schedule A deduction.
:::

::: note
Kansha does not check whether you may make a QCD. The rules can
change: as of 2026, you must be 70½ or older on the day of the gift,
and the yearly limit per person rises with inflation. Check the
current rules in IRS
[Publication 590-B](https://www.irs.gov/publications/p590b) before
you give.
:::

### Retirement money to a donor advised fund

A donor advised fund (DAF) can't receive a QCD. Money moved from an
IRA, 401(k), HSA, or Roth IRA to a DAF is a taxable distribution.
When you save such a move (in the register or the investment
dialog), Kansha asks first, and suggests recording it as a
distribution to your own account, then a gift to the DAF. If you
save it anyway, reports count the cash as Retirement Distributions
income.

## Lots and Lot Methods

A **lot** is one purchase of a security: its date, its shares, and
what they cost. When you sell, the shares come out of one or more
lots, and the gain is the sale price minus what those lots cost.
Shares held more than a year are long-term; the rest short-term.
Shares bought on the last day of a month are long-term from the first
day of the month after, a year later.

**Lot method** decides which lots a sale takes:

| Method | Takes |
|:---|:---|
| First in, first out | The oldest lots first |
| Choose lots | The lots you pick in the dialog |
| Average cost | Shares at the average cost of all lots (mutual funds) |
| Highest cost first | The most expensive lots, for the smallest gain |
| Minimum tax | Losses first (short-term, then long-term), then long-term gains, then short-term gains |

Each account has a **Default lot method** (see
[Accounts](accounts.md)), and each security in it can have its own.
**Settings > Investments** sets the method for new accounts.

For **Choose lots**, the sell dialog lists each open lot with its
**Acquired** date, **Open shares**, and **Term**. Type the number to
sell from each under **Shares to take**.

::: why
The IRS lets you choose which shares you sold, as long as you tell
your broker at the time. If your broker sold specific lots, choose
the same ones here, so Kansha's gains match the 1099-B.
:::

### Matching your broker

Kansha's lots can drift from your broker's: an old import with no
lots, a sale where the broker chose different shares, or a cost basis
the broker adjusted. To fix a holding:

1. Download the cost-basis list (unrealized gains, by lot) from the
   broker as CSV.
2. In **Tools > Securities**, pick the security and click **True up
   lots…**.
3. Choose the **True-up date**, and the file, or paste its text into
   **Or paste the CSV**.
4. Click **Compare**. Kansha lists its lots beside the broker's.
5. Click **True up**. Kansha adjusts its lots to match, with the
   **Memo** you give.

For a traditional IRA, Roth, HSA, or 401(k), where the cost doesn't
matter for taxes, only the shares are compared.

**Seed lots…** starts holdings from a CSV with one row per lot:
account, security, acquired, quantity, cost basis. Each lot becomes
a **Shares added** transaction on the seeding date and keeps its
acquired date. Use it for shares from before your records start.
**Preview** checks the file first.

## Import from Vanguard or Fidelity

**File > Import > Vanguard or Fidelity…** reads Vanguard's transaction
download or Fidelity's account history and adds what is not yet in
your registers. On Vanguard's site, download your transactions as
QFX (Quicken), one file or one per account. If the dates include a
Roth conversion, download them as CSV instead: Vanguard's QFX can
leave conversions out. On Fidelity's,
download **Activity & Orders** history as CSV; one file holds all
your accounts, and files for several date ranges can be chosen
together. The steps below are the same for all of them; see
**Fidelity's history** and **QFX downloads** further on for what
differs.

1. Drop one or more downloads on the dashed box, or click **Choose
   files…** and pick them.
2. Under **Accounts**, each Vanguard account number goes to the
   investment account with the same **Account number** (see
   [Accounts](accounts.md)). Choose another, or **Skip**.
3. Check each account's **Start date**. Rows before it are left out.
   The date Kansha fills in is usually right; see **The start date**
   below.
4. Answer what the file cannot say:
   - **Money from / to**, once per account: where contributions come
     from and withdrawals go (a **Transfer (Outgoing)** of cash is a
     withdrawal), an account or a category. Kansha
     remembers it. One row can go elsewhere: in **Rows**, change its
     **Note** from the choice shown there, such as **Savings (from
     section 1)**. A row you don't change follows section 1.
     A transfer with a checking or savings account gets the
     investment account's **Institution** as its payee.
   - **Converts to**: the Roth IRA a conversion goes to. With one
     Roth IRA in the book, it is that one. If the Roth keeps its
     money market fund as cash and the traditional IRA keeps it as a
     security, a conversion of that fund shows as two rows: a **Sell**
     and a **Roth conversion** in cash.
   - A **Transfer (Outgoing)** of shares is a gift: **Shares
     removed**, to **Charity:Noncash** if you have it, at the price
     in your price list that day. Enter the price from the receipt,
     or choose **Transfer to account**.
5. Look over the preview. The line under the summary lists its parts;
   click one to go to it. Each part has a heading band. Rows fade out
   at the edge of a box when more are hidden, and the bar under it
   says how many (**▼ 2 more rows below**): scroll, or click the bar.
   **End of the list** means you have seen them all.
6. In **Rows**, **Import** rows are new. **In the register** rows
   match a transaction you have. A **Near match** is close but not
   the same (other shares, or the commission). Choose **Leave out**,
   **Import as well** if it is really new, or **Update register
   entry** to give your entry Vanguard's shares, price, commission,
   and amount; its date stays. An entry that is reconciled, or a sale
   whose lots you chose by hand with other shares, is not updated:
   the result lists it, and you change it yourself. Downloads that
   overlap (a year's file and a quarter's) are safe to choose
   together: a row exactly the same as one in another file is left
   out, **also in** that file. Two identical rows in one file are
   both kept.
7. Click **Test import**. Nothing is written; the window scrolls to
   the result, and **Test import** becomes **Import**. Change any
   answer above and it is **Test import** again.
8. Click **Import**. The window then shows only the result and
   **Close**.

::: {.shot id="vanguard-preview"}
The Import from Vanguard or Fidelity window after choosing a download: the
summary, the line listing its four parts, the Accounts table with
Import into, Start date, and Money from / to, the Securities table
with one new fund, and the Rows table fading out at the bottom.
:::

**The start date.** A download often goes back over months you
already have. The start date tells Kansha where to begin in each
account, so old history you entered in another way isn't added again.

- Kansha sets it to five days before the newest transaction in that
  account's register, not from the file. Transactions dated after
  today don't count. An account with no transactions has none, so
  every row is read.
- Those five days let Kansha compare the file with what you typed
  lately. A sale you entered without its fee shows as a near match.
- **Set an earlier date** when a row before it is missing from your
  register, perhaps because the broker posted it late. Such rows are
  marked **⚠ Before start** under **Rows** and named under **Notes**.
  Rows already in your register are still recognized, but check any
  marked **Import** before you go on: old history entered differently
  may not match.
- **Set a later date** to skip rows you don't want.
- **None** reads every row. Use it for a new account.
- **Default** changes it back to five days before the newest
  transaction. A date you change applies to this import only.

The result shows each fund's shares and the cash, Vanguard's beside
Kansha's after the import; **≠** marks a difference. The holdings in
the file are used only for this check: the import enters
transactions, never balances, unless you adjust a holding.

If you choose several files that list the same account's holdings,
Kansha checks against one of them, the newest, and names it under the
table. CSV files don't say what day their holdings are of, so when two
of them differ, that account is not checked: import one file at a
time.

To fix a fund whose shares differ, tick **Adjust** on its row and
click **Import**. Kansha adds **Shares added** or **Shares removed**
for the difference, dated today, at Vanguard's price, with the memo
"Match Vanguard holdings". A difference under 0.01 share is usually
rounding from old records, and is ticked for you after **Test
import**. A larger one is left unticked: it is probably a missing
transaction, so find and enter it first. Undoing the import also
removes the adjustments. Cash is never adjusted.

A file can list a transaction before its share balance includes it,
often the day after a dividend. When the file's newest transactions
make up the whole difference, the row names them and is left
unticked. Leave it so and import: a file downloaded a day or two later
should agree.

::: {.shot id="vanguard-result"}
The window after Test import: the Rows box with its "2 more rows
below" bar, then the result, 16 transactions would be imported, and
the holdings table where Vanguard's shares and Kansha's agree.
:::

How rows become transactions:

- A **Dividend** and its **Reinvestment** become one **Reinvest
  div**, on the reinvestment date.
- Vanguard's trade dates are kept, and new rows are marked cleared.
- Money market rows (VMFXX and sweeps) follow the account's
  **Money market funds** setting: held as cash, only its dividends are
  entered; held as a security, they are buys, sells, and reinvested
  dividends.
- A row that takes back or corrects an earlier one, such as a
  dividend below zero, is listed under **Cannot be imported**. Tick
  **Import the rest and leave these rows out**, and enter the
  correction yourself.
- A sale in an account that chooses lots takes the oldest lots
  first. Kansha lists them; open each and choose its lots.
- A row counts as already in the register when the same kind of
  transaction, fund, and shares or amount is there within five days,
  or when a day's rows add up to one entry, or when a reinvested
  dividend was entered as a dividend and a buy. Shares rounded to
  fewer places still match. Reading the same file twice is safe: the
  second time every row is **In the register**.

**Fidelity's history.** Fidelity's file reads the same way, with
these differences:

- Its **Action** text says what each row is: **DIVIDEND RECEIVED**
  and **REINVESTMENT** become one **Reinvest div**; **YOU SOLD** and
  **YOU BOUGHT** are sells and buys, an exchange being one of each.
- **PURCHASE INTO CORE ACCOUNT** on the day of a money market
  dividend, for its amount, is that dividend reinvested. Any other
  (**MORNING TRADE**, after a sale) is a sweep: left out when the
  money market is held as cash, a buy of it when held as a security.
  The core funds (SPAXX and the like) are treated as money market.
- **REDEMPTION FROM CORE ACCOUNT** is the other way: a sweep out.
- **NORMAL DISTR** (an IRA distribution) and **RETURN EXCESS CONTR**
  are withdrawals: a **Cash out** to **Money from / to**. The tax
  Fidelity held back, **FED TAX W/H** and **STATE TAX W/H**, comes
  in rows of its own: each a **Tax withheld** to the Tax Withheld
  category. The withdrawal is what reached you; with the tax it is
  the whole distribution, as reports show it.
- **TRANSFER OF ASSETS** of cash (from another HSA, say) is a
  **Cash in** from **Money from / to**: your old account if it is in
  Kansha, or **Opening Balance**.
- **ROLLOVER SHARES** (shares arriving in kind from a 401(k)) is
  **Shares added** on its **as of** day, the cost basis being the
  value Fidelity gives.
- A row whose Action Kansha does not know is listed as not
  understood and is not imported. Enter it yourself.
- The file has no holdings, so the result has no holdings check.
  Compare the shares with Fidelity's Positions page.

**QFX downloads.** A QFX or OFX file (Vanguard's **Quicken**
download) goes through the same window and steps as the CSV. What
differs:

- Each transaction carries the broker's own id. Once imported, a
  later download leaves it out by that id, even if the broker
  changed its date or amount, or you deleted the transaction (the
  row then says **imported before, since deleted**; enter it by hand
  if you want it back). When the amount or shares differ from your
  register, or the date is more than five days off, the row is marked
  **⚠** and **Notes** names both figures. Nothing is changed: if the
  file is right, correct the transaction yourself. A near match you
  did not choose is not remembered, so it comes back next time.
- Money moving through the settlement fund is paired with the buy,
  sale or dividend it paid for. A settlement-fund purchase with
  nothing to pair shows as **Funds received**; a sale with nothing to
  pair, as **Withdrawal**. Each needs a money source, as in the CSV.
- Vanguard's cash deposit counts as cash in the holdings check. When
  part of it is waiting to pay for a purchase that hasn't settled, a
  note under the table gives the amount.
- A dividend and its reinvestment listed as two rows become one
  reinvested dividend, even when the reinvestment is dated some days
  later.
- Vanguard's QFX can leave out Roth conversions. When it sells more
  of a fund than your Roth IRA holds, **Notes** says so. Download the
  same dates as CSV and import that instead, or enter the conversion
  first (see Roth conversions). For a period with a conversion, use
  the CSV from the start.
- A transaction type the import does not know (a split, a return of
  capital) is listed as an error with its type, not guessed. Enter
  it by hand.
- Rollback forgets the ids too, so the same file can be imported
  again.

**An account older than the file.** The file starts partway through
the account's life, so enter what it held the day before the first
row: **Seed lots…** (see Matching your broker) or **Shares added**,
and the cash as **Cash in**. Then
import with **Start date** **None**.

**Money from outside the book.** Contributions someone else pays,
such as gifts into a child's Roth IRA, need a source. Make an income
category such as **Gifts Received**, with no tax line, and choose it
as the account's **Money from / to**.

::: note
The import does not change prices. **All imports…** lists each
import; **Roll back…** removes one, across all its accounts, and
puts back the old figures of entries it updated (not if you changed
one since). An older import waits until a newer one into the same
accounts is rolled back; see
[Undo an Import](coming-from-quicken.md#undo-an-import).
:::

## Prices

Kansha values each holding at the latest price it has.

- **Download prices**, on the Investments screen, fetches a
  price for every security that has a ticker and isn't hidden: the
  latest, or the closing price for the date in **As of**. It
  needs **Allow price download (internet)** ticked in **Settings >
  Investments**; until then Kansha never asks for prices. A ticker that
  got no price is named in the status bar. A money market fund isn't:
  without a price, it counts as $1.00 a share.
- **File > Import > Prices…** reads a file of prices: one line per
  security, `ticker, price`, with an optional date as `MM/DD/YYYY`.
  Drop the file on the dialog or click **Choose file…**, which opens
  on your Downloads folder.
- In **Tools > Securities**, the **Prices** table takes a price by
  hand: date, price, **Add**.
  A security with no ticker, such as many 529 and donor advised fund
  portfolios, needs its prices entered this way (see **Set Up a 529 or
  Donor Advised Fund** in [Recipes](recipes.md)).
- A buy, sell, or reinvestment of a security with no ticker adds its
  **Price per share** to the **Prices** table, if that date has no
  price yet. Correct the trade's price and the one it added follows.
  Deleting the trade leaves the price.

A price older than 7 days counts as stale, and **Needs attention** on
Insights says so. **Settings > Investments** changes the number of
days.

## Holdings for a Spreadsheet

If you keep a spreadsheet of your holdings, for rebalancing say,
Kansha can keep its shares and prices up to date. It writes one CSV
file your spreadsheet links to, **kansha-holdings.csv**: one line per
account and security you hold today, with account, account number,
ticker, security, asset class, shares, price, and price date. An
account's own cash is a **Cash** line, the amount as shares at a price
of 1. Buys dated after today aren't counted yet.

**File > Export > Holdings** writes it now. In **Settings >
Investments**, choose its folder (Downloads unless you choose one)
and tick **Write the holdings file after each change**: from then on
Kansha rewrites it whenever shares or a price change (a buy, a sale,
a price download), a moment after you save. If it can't write it,
the status line says why.

::: warning
The file isn't encrypted. Anyone who can open the folder can read
your account names and numbers, shares, and prices.
:::

To link it in LibreOffice Calc:

1. **Sheet > Insert Sheet from File…**, choose `kansha-holdings.csv`,
   and tick **Link**.
2. **Tools > Options > LibreOffice Calc > General**, **Update links
   when opening**: **Always**.
3. On your own tabs, look the figures up, for instance shares of VTI
   in one account:
   `=SUMIFS($'kansha-holdings'.F:F; $'kansha-holdings'.A:A; "Brokerage"; $'kansha-holdings'.C:C; "VTI")`,
   and its price: `=VLOOKUP("VTI"; $'kansha-holdings'.C:G; 5; 0)`.

Any spreadsheet that can link to a CSV file works the same way.

## The Investments Screen

Click **Investments** on the navigation bar.

::: {.shot id="investments-view"}
The Investments screen: the bar with View, As of, Download prices,
and the ☰ menu, and the table of holdings with
Quote/Price, Shares, Cost Basis, Market Value, Gain/Loss, and Day
Gain/Loss.
:::

The table lists each holding with its **Quote/Price**,
**Shares**, **Cost Basis**, **Market Value**, **Gain/Loss** in money
and percent, and **Day Gain/Loss**. The day's gain is for the shares
you hold: shares bought that day count from what you paid.

After a stock split, Kansha divides the last price from before it by
the split, so the value stays right until a new price arrives. Enter
the split in every account that holds the security. Type a price as
the shares traded on its own date; do not adjust old prices yourself.

- **As of** shows the holdings on another date.
- **View** switches among five views: **Default** and **Custom 2**
  through **Custom 5**.
- **Customize…**, in the ☰ menu, sets what a view shows: its **Columns**,
  **Accounts**, and **Securities**. **Reset view** puts it back.
- **Show closed lots**, in the ☰ menu, includes lots already sold.

Click a security to open its details: a graph of its market value or
price history over a range you choose, with **Fit graph to data** to
zoom in on the line.

::: tip
Set up **Custom 2** with only your retirement accounts and **Custom
3** with only the taxable ones. Switching views is then one click.
:::
