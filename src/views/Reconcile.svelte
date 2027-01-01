<script lang="ts">
  import { onDestroy, onMount, untrack } from "svelte";
  import { completeDate, dateExample, datePattern, displayDate, parseDate } from "../lib/format/date";
  import { followDateFormat } from "../lib/format/followdate.svelte";
  import { formatCount, formatMoney, isZeroMoney, parseMoney, splitPaymentDeposit } from "../lib/format/money";
  import AccountBalance from "../lib/components/AccountBalance.svelte";
  import { buildStart, emptyStartForm, isReconcilable, reconcileLabels } from "../lib/reconcile/form";
  import { reconcileEdit, reconcileNew } from "../lib/reconcile/jump";
  import { listsState } from "../lib/state/lists.svelte";
  import { reconcileState } from "../lib/state/reconcile.svelte";
  import type { CompareState, Download, Item, OpeningCheck, ReconciliationId } from "../lib/types/bindings";

  const accounts = $derived(
    listsState.accounts.filter((a) => a.status === "open" && isReconcilable(a)),
  );
  const account = $derived(
    reconcileState.accountId === null ? undefined : listsState.account(reconcileState.accountId),
  );
  const isCard = $derived(account?.account_type === "credit_card");
  const names = $derived(reconcileLabels(account));
  const session = $derived(reconcileState.session);

  /** Categories to pick from, by path. */
  const categoryChoices = $derived(
    listsState.categories
      .filter((c) => !c.hidden)
      .map((c) => ({ id: c.id, path: listsState.categoryPath(c.id) }))
      .sort((a, b) => a.path.localeCompare(b.path)),
  );

  // Shown again (Back, Back to Reconcile, RCN-080): a session kept from
  // before reads its lists again, so what was added or changed in the
  // register shows.
  onMount(() => {
    if (reconcileState.session !== null) void reconcileState.refresh();
  });

  // ---- Rows: click checks, double click or Enter opens (RCN-080) --------

  /** How long a click waits for a second one before it saves its check.
   * The check shows at once; a double click takes it back. */
  const DOUBLE_CLICK_MS = 250;
  let pending: { timer: ReturnType<typeof setTimeout>; item: Item; checked: boolean } | undefined;

  /** Save the waiting click's check now. */
  function flush() {
    if (!pending) return;
    clearTimeout(pending.timer);
    const { item, checked } = pending;
    pending = undefined;
    void reconcileState.check([item.txn_id], checked);
  }
  onDestroy(flush);

  function rowClick(e: MouseEvent, i: Item) {
    if (e.target instanceof HTMLInputElement || reconcileState.busy) return;
    // The second click of a double click checks nothing.
    if (e.detail > 1) return;
    flush();
    const checked = !i.checked;
    reconcileState.mark([i.txn_id], checked);
    pending = {
      item: i,
      checked,
      timer: setTimeout(() => {
        pending = undefined;
        void reconcileState.check([i.txn_id], checked);
      }, DOUBLE_CLICK_MS),
    };
  }

  function rowOpen(i: Item) {
    if (pending?.item.txn_id === i.txn_id) {
      // The first click of this double click: take its check back.
      clearTimeout(pending.timer);
      reconcileState.mark([i.txn_id], !pending.checked);
      pending = undefined;
    } else {
      flush();
    }
    void reconcileEdit(i.txn_id);
  }

  function rowKey(e: KeyboardEvent, i: Item) {
    // Enter opens; Space on the checkbox still checks.
    if (e.key !== "Enter") return;
    e.preventDefault();
    rowOpen(i);
  }

  // ---- The download beside the register (RCN-090) ------------------------

  const stateLabel: Record<CompareState, string> = {
    matched: "✓ Both",
    amount_differs: "⚠ Amounts differ",
    posted_after: "⚠ Posted after the statement",
    not_in_download: "⚠ Not in download",
    not_covered: "? Outside the download's dates",
    in_review: "⚠ In Review entries",
    rejected: "⚠ Rejected in review",
    deleted: "⚠ Deleted from register",
    voided: "⚠ Void in register",
    dated_after: "⚠ Dated after the statement",
    moved: "⚠ Not in this account now",
  };
  const itemsById = $derived(
    new Map([...(session?.payments ?? []), ...(session?.deposits ?? [])].map((i) => [i.txn_id, i])),
  );
  /** Transactions that agree with the download and are not checked yet. */
  const uncheckedMatches = $derived(
    (session?.download?.rows ?? []).flatMap((r) =>
      r.state === "matched" && r.txn_id !== null && itemsById.get(r.txn_id)?.checked === false ? [r.txn_id] : [],
    ),
  );

  // ---- Start form --------------------------------------------------------

  /** A date left with only month and day gets the current year, as the
   * register's does (#71); empty or unreadable text stays as typed. */
  const complete = (text: string) => completeDate(text.trim(), listsState.today);

  let form = $state(emptyStartForm());
  followDateFormat((fix) => {
    form.statementDate = fix(form.statementDate);
    form.interest.date = fix(form.interest.date);
    form.service.date = fix(form.service.date);
  });
  let formError = $state<string | null>(null);
  /** A download's balance and date, shown beside the empty form: the
   * statement's own are typed (#107). */
  let fromFile = $state<{ date: string; balance: string; inReview: number } | null>(null);
  $effect(() => {
    // A different account starts a blank form, interest in its own category.
    // Only the account is tracked: the body writes the form it would read.
    void reconcileState.accountId;
    untrack(() => {
      form = emptyStartForm();
      form.interest.category =
        listsState.categories.find((c) => c.system === "interest")?.id ?? null;
      formError = null;
      fromFile = null;
    });
  });
  $effect(() => {
    // A download's balance (#107) shows on the form of its account,
    // after the reset above; taken once.
    const o = reconcileState.offer;
    if (o === null || o.account !== reconcileState.accountId) return;
    untrack(() => {
      fromFile = { date: o.statement_date, balance: o.statement_balance, inReview: o.in_review };
      reconcileState.offer = null;
    });
  });

  /** "Use this balance": reconcile to the download, with no statement. */
  function useFileBalance() {
    if (!fromFile) return;
    form.statementDate = displayDate(fromFile.date);
    form.balance = formatMoney(fromFile.balance);
  }

  async function start(e: SubmitEvent) {
    e.preventDefault();
    if (account === undefined) return;
    const r = buildStart(account.id, form, listsState.today, names.interestItem);
    if (!r.ok) {
      formError = r.error;
      return;
    }
    formError = null;
    await reconcileState.start(r.input);
  }

  // ---- Statement correction ---------------------------------------------

  let editDate = $state("");
  let editBalance = $state("");
  let editError = $state<string | null>(null);
  $effect(() => {
    if (session) {
      editDate = displayDate(session.reconciliation.statement_date);
      editBalance = formatMoney(session.reconciliation.statement_balance);
      editError = null;
    }
  });

  async function updateStatement(e: SubmitEvent) {
    e.preventDefault();
    const date = parseDate(editDate, listsState.today);
    const balance = parseMoney(editBalance);
    if (date === null || balance === null) {
      editError = `Enter a date like ${dateExample()} and an amount like 1,234.56.`;
      return;
    }
    editError = null;
    await reconcileState.update(date, balance);
  }

  // ---- History -----------------------------------------------------------

  let shownItems = $state<{ id: ReconciliationId; items: Item[] } | null>(null);
  $effect(() => {
    void reconcileState.accountId;
    shownItems = null;
  });
  async function toggleItems(id: ReconciliationId) {
    if (shownItems?.id === id) {
      shownItems = null;
      return;
    }
    shownItems = { id, items: await reconcileState.items(id) };
  }

  const ready = $derived(session !== null && isZeroMoney(session.difference));
  const allChecked = (items: Item[]) => items.length > 0 && items.every((i) => i.checked);
  const ids = (items: Item[]) => items.map((i) => i.txn_id);
  const statusLabel: Record<string, string> = {
    in_progress: "In progress",
    finished: "Finished",
    abandoned: "Abandoned",
  };
</script>

{#snippet itemTable(title: string, items: Item[])}
  <div class="col">
    <h2>{title}</h2>
    {#if items.length === 0}
      <p class="dim">None.</p>
    {:else}
      <div class="scroll">
        <table>
          <thead>
            <tr>
              <th>Date</th><th>Check #</th><th>Payee</th><th>Memo</th><th class="r">Amount</th>
              <th class="box">
                <input
                  type="checkbox"
                  aria-label="Check all {title.toLowerCase()}"
                  checked={allChecked(items)}
                  disabled={reconcileState.busy}
                  onchange={(e) => void reconcileState.check(ids(items), e.currentTarget.checked)}
                />
              </th>
            </tr>
          </thead>
          <tbody>
            {#each items as i (i.txn_id)}
              {@const cols = splitPaymentDeposit(i.amount)}
              <!-- The whole row toggles; double click opens it in the register.
                   The checkbox is its keyboard control: Space checks, Enter opens. -->
              <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
              <tr
                class:checked={i.checked}
                title="Click to check; double-click or Enter to open in the register"
                onclick={(e) => rowClick(e, i)}
                ondblclick={(e) => {
                  if (!(e.target instanceof HTMLInputElement)) rowOpen(i);
                }}
                onkeydown={(e) => rowKey(e, i)}
              >
                <td>{displayDate(i.date)}</td>
                <td>{i.check_num}</td>
                <td>{i.payee_name}</td>
                <td>{i.memo}</td>
                <td class="r num">{cols.payment || cols.deposit}</td>
                <td class="box">
                  <input
                    type="checkbox"
                    aria-label="Check {i.payee_name || 'transaction'} {displayDate(i.date)}"
                    checked={i.checked}
                    disabled={reconcileState.busy}
                    onchange={(e) => void reconcileState.check([i.txn_id], e.currentTarget.checked)}
                  />
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
{/snippet}

<!-- One line per transaction: the bank's side, the register's, its box. -->
{#snippet downloadTable(d: Download)}
  {@const agree = d.rows.filter((r) => r.state === "matched").length}
  <div class="col">
    <div class="compare-head">
      <h2>Download and register</h2>
      <span>
        {formatCount(agree)} in both{agree < d.rows.length ? `; ${formatCount(d.rows.length - agree)} to look at` : ""}
      </span>
      <button
        type="button"
        title="Check every transaction that agrees with the download"
        disabled={uncheckedMatches.length === 0 || reconcileState.busy}
        onclick={() => {
          flush();
          void reconcileState.check(uncheckedMatches, true);
        }}
      >
        Check all in both
      </button>
    </div>
    {#if d.starts_after}
      <p class="err">
        ⚠ The first downloaded row is dated {displayDate(d.first)}, and the last statement ended {displayDate(d.starts_after)}. If the bank
        posted anything in between, import a download that covers those days.
      </p>
    {/if}
    {#if d.ends_early}
      <p class="err">
        ⚠ The last downloaded row is dated {displayDate(d.last)}, before the statement date. If the bank posted anything after it, import a
        newer download.
      </p>
    {/if}
    <div class="scroll">
      <table>
        <thead>
          <tr>
            <th>Bank date</th><th>Bank name</th><th class="r">Bank amount</th>
            <th class="side">Date</th><th>Check #</th><th>Payee</th><th>Memo</th><th class="r">Amount</th>
            <th class="box" aria-label="Checked"></th>
            <th>Compared</th>
          </tr>
        </thead>
        <tbody>
          {#each d.rows as r, n (n)}
            {@const i = r.txn_id === null ? undefined : itemsById.get(r.txn_id)}
            <!-- As the lists' rows; with nothing in the register, only read. -->
            <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
            <tr
              class:checked={i?.checked}
              class:plain={!i}
              title={i ? "Click to check; double-click or Enter to open in the register" : undefined}
              onclick={(e) => {
                if (i) rowClick(e, i);
              }}
              ondblclick={(e) => {
                if (i && !(e.target instanceof HTMLInputElement)) rowOpen(i);
              }}
              onkeydown={(e) => {
                if (i) rowKey(e, i);
              }}
            >
              <td>{r.bank ? displayDate(r.bank.date) : ""}</td>
              <td>{r.bank?.name ?? ""}{r.bank?.check_num ? ` #${r.bank.check_num}` : ""}</td>
              <td class="r num">{r.bank ? formatMoney(r.bank.amount) : ""}</td>
              <td class="side">{i ? displayDate(i.date) : ""}</td>
              <td>{i?.check_num ?? ""}</td>
              <td>{i?.payee_name ?? ""}</td>
              <td>{i?.memo ?? ""}</td>
              <td class="r num">{i ? formatMoney(i.amount) : ""}</td>
              <td class="box">
                {#if i}
                  <input
                    type="checkbox"
                    aria-label="Check {i.payee_name || 'transaction'} {displayDate(i.date)}"
                    checked={i.checked}
                    disabled={reconcileState.busy}
                    onchange={(e) => void reconcileState.check([i.txn_id], e.currentTarget.checked)}
                  />
                {/if}
              </td>
              <td class="state" class:bad={r.state !== "matched" && r.state !== "not_covered"}>{stateLabel[r.state]}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
{/snippet}

{#snippet openingWarning(oc: OpeningCheck)}
  <div class="warn" role="status">
    <strong>⚠ Opening balance changed.</strong>
    The last statement ended at {formatMoney(oc.expected)}, but reconciled transactions now add up
    to {formatMoney(oc.actual)}.
    {#if oc.changed.length > 0}
      These reconciled transactions changed since:
      <ul>
        {#each oc.changed as c (c.txn_id)}
          <li>
            {c.date ? displayDate(c.date) : "Undated"}: was {formatMoney(c.was)}, now
            {formatMoney(c.now)}
            ({c.action === "delete" ? "deleted" : c.action === "void" ? "voided" : "edited"})
          </li>
        {/each}
      </ul>
    {:else}
      No change since then is on record.
    {/if}
  </div>
{/snippet}

<section class="reconcile" class:in-session={session !== null}>
  <header>
    <label>
      Account
      <select
        value={reconcileState.accountId ?? ""}
        disabled={reconcileState.busy}
        onchange={(e) => void reconcileState.select(Number(e.currentTarget.value))}
      >
        {#if reconcileState.accountId === null}<option value="">Choose…</option>{/if}
        {#each accounts as a (a.id)}
          <option value={a.id}>
            {a.name}{reconcileState.inProgress.includes(a.id) ? " (in progress)" : ""}
          </option>
        {/each}
      </select>
    </label>
  </header>

  {#if reconcileState.error}<p class="err" role="alert">{reconcileState.error}</p>{/if}

  <!-- The content on a sheet (base.css), the window's color around it. -->
  <div class="page sheet">
  {#if account === undefined}
    <p>{accounts.length === 0 ? "No account can be reconciled yet." : "Choose an account."}</p>
  {:else if session}
    {@const rec = session.reconciliation}
    <div class="summary">
      <form onsubmit={updateStatement} class="statement">
        <label>Statement date <input bind:value={editDate} size="10" onblur={() => (editDate = complete(editDate))} /></label>
        <label>Ending balance <input bind:value={editBalance} size="12" class="num" /></label>
        <button type="submit" disabled={reconcileState.busy}>Update</button>
        {#if editError}<span class="err">{editError}</span>{/if}
      </form>
      <dl>
        <dt>Opening balance</dt><dd><AccountBalance amount={session.opening} /></dd>
        <dt>Checked {names.checkedOut} ({session.checked_payment_count})</dt>
        <dd><AccountBalance amount={session.checked_payments} /></dd>
        <dt>Checked {names.checkedIn} ({session.checked_deposit_count})</dt>
        <dd><AccountBalance amount={session.checked_deposits} /></dd>
        <dt>Cleared balance</dt><dd><AccountBalance amount={session.cleared_balance} /></dd>
        <dt>Statement ending balance</dt><dd><AccountBalance amount={rec.statement_balance} /></dd>
        <dt class="diff">Difference</dt>
        <dd class="diff" class:bad={!ready}>
          <span class="num">{formatMoney(session.difference)}</span>
          <span>{ready ? "✓ Ready to finish" : "≠ Not yet zero"}</span>
        </dd>
      </dl>
    </div>

    {#if !session.opening_check.matches}{@render openingWarning(session.opening_check)}{/if}

    <!-- Mirrored (#72): Finish, the way out, on the right. -->
    <div class="actions">
      <button type="button" disabled={reconcileState.busy} onclick={() => void reconcileState.abandon()}>
        Abandon
      </button>
      <button
        type="button"
        disabled={ready || reconcileState.busy}
        onclick={() => void reconcileState.adjust()}
      >
        Balance Adjustment…
      </button>
      <button
        type="button"
        title="Enter a transaction in the register; it comes back checked"
        disabled={reconcileState.busy}
        onclick={() => void reconcileNew()}
      >
        New
      </button>
      <button type="button" disabled={!ready || reconcileState.busy} onclick={() => void reconcileState.finish()}>
        Finish
      </button>
    </div>

    <div class="cols">
      {#if session.download}
        {@render downloadTable(session.download)}
      {:else}
        {@render itemTable(names.outs, session.payments)}
        {@render itemTable(names.ins, session.deposits)}
      {/if}
    </div>
  {:else}
    {@const oc = reconcileState.opening}
    <form class="start" onsubmit={start}>
      <h2>New statement</h2>
      {#if oc && !oc.matches}
        {@render openingWarning(oc)}
      {:else if oc}
        <p class="dim">Opening balance: {formatMoney(oc.expected)}</p>
      {/if}
      <label>Statement date <input bind:value={form.statementDate} size="10" placeholder={datePattern()} onblur={() => (form.statementDate = complete(form.statementDate))} /></label>
      <label>
        Ending balance
        <input bind:value={form.balance} size="12" class="num" placeholder="0.00" />
      </label>
      {#if isCard}<p class="dim">Enter the balance you owe as the statement shows it.</p>{/if}
      {#if fromFile}
        <p class="dim from-file">
          Type the date and balance from your statement. The download's balance on {displayDate(fromFile.date)} was
          {formatMoney(fromFile.balance)}.
          <button type="button" title="Reconcile to the download instead of a statement" onclick={useFileBalance}>Use this balance</button>
        </p>
        {#if fromFile.inReview > 0}
          <p class="err from-file">
            ⚠ {formatCount(fromFile.inReview)} rows of the download wait in Review entries. The difference may not reach zero until you approve or
            reject them.
          </p>
        {/if}
      {/if}
      <fieldset>
        <legend>{names.interest} (optional)</legend>
        <label>Amount <input bind:value={form.interest.amount} size="10" class="num" /></label>
        <label>Date <input bind:value={form.interest.date} size="10" placeholder="statement date" onblur={() => (form.interest.date = complete(form.interest.date))} /></label>
        <label>
          Category
          <select bind:value={form.interest.category}>
            <option value={null}>Choose…</option>
            {#each categoryChoices as c (c.id)}<option value={c.id}>{c.path}</option>{/each}
          </select>
        </label>
      </fieldset>
      <fieldset>
        <legend>Service charge (optional)</legend>
        <label>Amount <input bind:value={form.service.amount} size="10" class="num" /></label>
        <label>Date <input bind:value={form.service.date} size="10" placeholder="statement date" onblur={() => (form.service.date = complete(form.service.date))} /></label>
        <label>
          Category
          <select bind:value={form.service.category}>
            <option value={null}>Choose…</option>
            {#each categoryChoices as c (c.id)}<option value={c.id}>{c.path}</option>{/each}
          </select>
        </label>
      </fieldset>
      {#if formError}<p class="err" role="alert">{formError}</p>{/if}
      <button type="submit" disabled={reconcileState.busy}>Start reconciling</button>
    </form>

    <h2>History</h2>
    {#if reconcileState.history.length === 0}
      <p class="dim">No reconciliations yet.</p>
    {:else}
      <table class="history">
        <thead>
          <tr>
            <th>Statement date</th><th class="r">Ending balance</th><th class="r">Opening</th>
            <th>Status</th><th class="r">Items</th><th></th>
          </tr>
        </thead>
        <tbody>
          {#each reconcileState.history as h (h.reconciliation.id)}
            {@const r = h.reconciliation}
            <tr>
              <td>{displayDate(r.statement_date)}</td>
              <td class="r"><AccountBalance amount={r.statement_balance} /></td>
              <td class="r"><AccountBalance amount={r.opening_balance} /></td>
              <td>{statusLabel[r.status] ?? r.status}</td>
              <td class="r">{h.item_count}</td>
              <td>
                {#if h.item_count > 0}
                  <button type="button" onclick={() => void toggleItems(r.id)}>
                    {shownItems?.id === r.id ? "Hide items" : "Show items"}
                  </button>
                {/if}
              </td>
            </tr>
            {#if shownItems?.id === r.id}
              <tr>
                <td colspan="6">
                  <table class="items">
                    <tbody>
                      {#each shownItems.items as i (i.txn_id)}
                        <tr>
                          <td>{displayDate(i.date)}</td>
                          <td>{i.check_num}</td>
                          <td>{i.payee_name}</td>
                          <td>{i.memo}</td>
                          <td class="r"><AccountBalance amount={i.amount} /></td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    {/if}
  {/if}
  </div>
</section>

<style>
  .reconcile {
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    min-height: 0;
  }
  /* The sheet fills the window. In a session, statement, totals, and
     buttons stay put and each item list scrolls on its own; otherwise
     the sheet scrolls. */
  .reconcile {
    flex: 1;
  }
  .page {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 0.75rem;
    padding: 0.75rem 1rem;
    overflow: auto;
  }
  .in-session .page {
    overflow: hidden;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.5rem;
    align-items: baseline;
  }
  h2 {
    margin: 0.25rem 0;
    font-size: var(--fs-heading);
  }
  .err {
    color: var(--bad);
  }
  .dim {
    opacity: 0.75;
  }
  .summary {
    display: flex;
    flex-wrap: wrap;
    gap: 1rem 2rem;
    align-items: flex-start;
  }
  .statement {
    display: flex;
    flex-direction: column;
    gap: 0.4rem;
  }
  dl {
    display: grid;
    grid-template-columns: auto auto;
    gap: 0.2rem 1rem;
    margin: 0;
  }
  dt {
    text-align: left;
  }
  dd {
    margin: 0;
    text-align: right;
  }
  .diff {
    font-weight: bold;
    border-top: 1px solid currentColor;
    padding-top: 0.2rem;
  }
  dd.bad {
    color: var(--bad);
  }
  .num {
    font-variant-numeric: tabular-nums;
    text-align: right;
  }
  .warn {
    border: 2px solid var(--bad);
    padding: 0.5rem 0.75rem;
  }
  .warn ul {
    margin: 0.25rem 0 0;
  }
  .actions {
    display: flex;
    gap: 0.5rem;
  }
  .cols {
    display: flex;
    gap: 1rem;
    flex: 1;
    min-height: 12rem;
  }
  .col {
    flex: 1 1 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .compare-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 1rem;
    align-items: baseline;
  }
  .col > p {
    margin: 0.25rem 0;
  }
  /* Where the bank's side ends and the register's begins. */
  .side {
    border-left: 2px solid var(--line);
  }
  .state {
    white-space: nowrap;
  }
  .state.bad {
    color: var(--bad);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--line-soft);
  }
  table {
    border-collapse: collapse;
    width: 100%;
  }
  .scroll thead th,
  .history thead th {
    background: var(--head-bg);
    color: var(--head-fg);
    border-bottom: 1px solid var(--line);
  }
  .scroll thead th {
    position: sticky;
    top: 0;
    z-index: 2;
  }
  /* Stripes by position, as in the registers. */
  .scroll tbody tr:nth-child(even) td,
  .history > tbody > tr:nth-child(even) td {
    background: var(--row-alt);
  }
  .scroll tbody tr {
    cursor: pointer;
  }
  .scroll tbody tr.plain {
    cursor: default;
  }
  .box {
    width: 1.8rem;
    text-align: center;
  }
  .box input {
    width: 1.25rem;
    height: 1.25rem;
    margin: 0;
    cursor: pointer;
  }
  /* The row being worked on is as plain as the field being typed in. */
  .scroll tbody tr:focus-within td,
  .scroll thead th:focus-within {
    background: var(--focus-bg);
    color: var(--focus-fg);
  }
  .scroll tbody tr:focus-within {
    outline: 3px solid var(--focus-ring);
    outline-offset: -3px;
  }
  th,
  td {
    padding: 0.15rem 0.5rem;
    text-align: left;
  }
  th.r,
  td.r {
    text-align: right;
  }
  /* Over the stripes. */
  .scroll tbody tr.checked td {
    background: color-mix(in srgb, var(--good) 14%, var(--row-bg));
  }
  .start {
    display: flex;
    flex-direction: column;
    gap: 0.5rem;
    align-items: flex-start;
    max-width: 32rem;
  }
  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
  }
  .items {
    margin-left: 1rem;
    width: auto;
  }
</style>
