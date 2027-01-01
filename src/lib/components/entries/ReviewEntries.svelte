<script lang="ts">
  // File > Review Entries… (CLI-040): entries from the command line and
  // files, outside the ledger until approved. A name that did not resolve
  // is marked with ⚠ and its reason, not by colour alone. An entry is
  // edited here, split lines too; a split can also be approved and opened
  // in the register to edit.
  // Rows come grouped by account (Rust sorts them); a bank or card
  // download's rows arrive with no category, to fill in here (MIG-207).
  // Their amounts are spending; money in is below zero, and an income
  // category fits it (#131). It is a
  // window (a panel), so it waits in the dock while a register is used.
  // When a download row's payee is changed, a renaming rule is offered
  // for later downloads (#110); it is saved only when accepted.
  import { onMount, tick } from "svelte";
  import { call, commands } from "../../api";
  import { completeDate, displayDate, parseDate } from "../../format/date";
  import { followDateFormat } from "../../format/followdate.svelte";
  import { formatMoney, parseMoney } from "../../format/money";
  import { openAccount } from "../../shell/nav";
  import { confirmState } from "../../state/confirm.svelte";
  import { entriesState } from "../../state/entries.svelte";
  import { bookSettings } from "../../state/booksettings.svelte";
  import { listsState } from "../../state/lists.svelte";
  import { registerState } from "../../state/register.svelte";
  import { transactionChanged } from "../../state/refresh";
  import { statusState } from "../../state/status.svelte";
  import type { NameCheck, PendingView, RuleMatch, RuleOffer, SplitEdit } from "../../types/bindings";
  import NameCombo from "./NameCombo.svelte";
  import PayeeBox from "./PayeeBox.svelte";
  import SplitLines, { emptyLine, isBlankLine, type Line } from "./SplitLines.svelte";

  let error = $state<string | null>(null);
  /** The entry being edited, and its fields as typed. With split lines
   * it is a split, and `category` is not used. */
  let editing = $state<number | null>(null);
  let form = $state({ date: "", payee: "", amount: "", account: "", category: "", memo: "", splits: [] as Line[] });
  followDateFormat((fix) => (form.date = fix(form.date)));
  let splitLines = $state<SplitLines>();

  /** The renaming rule offered after a payee edit, as typed (#110). */
  let offer = $state<(RuleOffer & { bank: string }) | null>(null);

  let table = $state<HTMLTableElement>();
  let closeButton = $state<HTMLButtonElement>();

  // Read on each showing: names made in a register meanwhile (a new
  // category, an account) now resolve.
  onMount(() => void entriesState.load().then(focusNext));

  const entries = $derived(entriesState.list.entries);
  const ready = $derived(entries.filter((e) => e.ready));
  /** Where a new account's rows start: a heading row goes before it. */
  const heads = $derived(
    new Set(entries.filter((v, i) => i === 0 || shown(v.account) !== shown(entries[i - 1].account)).map((v) => v.id)),
  );

  /** Focus the first ready entry's approve button, else the first
   * entry's Edit, so Enter goes on through the list. */
  async function focusNext(): Promise<void> {
    await tick();
    if (entries.length === 0) return closeButton?.focus();
    const v = ready[0];
    table?.querySelector<HTMLElement>(v ? `tr[data-entry="${v.id}"] .go` : "tr[data-entry] .edit")?.focus();
  }

  function close() {
    void entriesState.close();
  }

  /** What an entry's category may be: for a download's row, income and money market accounts too. */
  function choices(v: PendingView): string[] {
    const l = entriesState.list;
    return v.fitid === null ? l.categories : [...l.categories, ...l.money_market.map((a) => `[${a}]`), ...l.income];
  }

  function fail(e: unknown) {
    error = e instanceof Error ? e.message : String(e);
  }

  function shown(n: NameCheck): string {
    return n.resolved ?? n.given;
  }

  async function approve(ids: number[]): Promise<void> {
    try {
      const done = await call(commands.entriesApprove(ids));
      error = null;
      // An open register shows the new transactions at once, and Payees
      // a payee made by approving.
      await Promise.all([entriesState.load(), transactionChanged(), listsState.refreshPayees()]);
      const n = ids.length;
      // The other side of a transfer already in the register (#131).
      const joined = done.joined > 0 ? ` ${done.joined} matched a transfer already entered, not added again.` : "";
      statusState.show(`Approved ${n} entr${n === 1 ? "y" : "ies"}.${joined} Edit > Undo takes ${n === 1 ? "it" : "them"} back.`);
      await focusNext();
    } catch (e) {
      fail(e);
    }
  }

  /** Approve a split, then open it in its register with its lines to
   * edit; the list comes back when that edit ends. */
  async function approveAndOpen(v: PendingView): Promise<void> {
    try {
      const done = await call(commands.entriesApprove([v.id]));
      await Promise.all([entriesState.load(), transactionChanged(), listsState.refreshPayees()]);
      if (done.account !== null && done.txns.length > 0) {
        // Opening the register puts this window in the dock.
        await openAccount(done.account);
        await registerState.goToTransaction(done.account, done.txns[0]);
        registerState.editSplit = true;
        registerState.editing = done.txns[0];
        entriesState.reopenAfter = done.txns[0];
      }
    } catch (e) {
      fail(e);
    }
  }

  async function reject(v: PendingView): Promise<void> {
    const what = `${v.payee} ${formatMoney(v.amount)} on ${displayDate(v.date)}`;
    if (!(await confirmState.askDelete(`Reject ${what}? It will not be entered, and the same entry sent again is skipped.`))) return;
    try {
      await call(commands.entriesReject([v.id]));
      error = null;
      await entriesState.load();
      statusState.show(`Rejected ${what}. Edit > Undo brings it back.`);
      await focusNext();
    } catch (e) {
      fail(e);
    }
  }

  /** The row's form takes the place of its buttons, and gives it back
   * to Edit when left. */
  async function edit(v: PendingView): Promise<void> {
    editing = v.id;
    form = {
      date: displayDate(v.date),
      payee: v.payee,
      amount: formatMoney(v.amount),
      account: shown(v.account),
      category: v.category ? shown(v.category) : "",
      memo: v.memo,
      splits: v.splits.map((s) => ({ category: shown(s.category), amount: formatMoney(s.amount), memo: s.memo })),
    };
    await tick();
    table?.querySelector<HTMLElement>("tr.edit input")?.focus();
  }

  async function cancelEdit(v: PendingView): Promise<void> {
    editing = null;
    await tick();
    table?.querySelector<HTMLElement>(`tr[data-entry="${v.id}"] .edit`)?.focus();
  }

  /** The book's first split line category (REG-050), while it can be
   * chosen here; else "". */
  function firstSplitCategory(): string {
    const id = bookSettings.value.first_split_category;
    const path = id === null ? "" : listsState.categoryPath(id);
    return entriesState.list.categories.includes(path) ? path : "";
  }

  /** Split: the category typed so far goes into the split, after the
   * first split line category when one is set (as REG-050). */
  async function startSplit(): Promise<void> {
    const lead = firstSplitCategory();
    const chosen = { ...emptyLine(), category: form.category };
    const led = lead !== "" && lead !== form.category.trim();
    form.splits = led ? [{ ...emptyLine(), category: lead }, chosen] : [chosen, emptyLine()];
    form.category = "";
    await tick();
    await splitLines?.start(led);
  }

  async function save(v: PendingView): Promise<void> {
    const date = parseDate(form.date, v.date);
    const amount = parseMoney(form.amount);
    if (date === null) return fail(`“${form.date}” is not a date.`);
    if (amount === null) return fail(`“${form.amount}” is not an amount.`);
    if (splitLines && !(await splitLines.settle())) return;
    const splits: SplitEdit[] = [];
    for (const [i, l] of form.splits.entries()) {
      if (isBlankLine(l)) continue;
      const a = parseMoney(l.amount);
      if (a === null) return fail(`Split line ${i + 1}: “${l.amount}” is not an amount.`);
      splits.push({ amount: a, category: l.category, memo: l.memo });
    }
    try {
      // Rust checks that the lines add up.
      await call(
        commands.entriesEdit(v.id, {
          date,
          payee: form.payee,
          amount,
          account: form.account,
          category: splits.length > 0 ? null : form.category,
          memo: form.memo,
          splits,
        }),
      );
      editing = null;
      error = null;
      await entriesState.load();
      await offerRule(v, form.payee);
      if (offer === null) await focusNext();
    } catch (e) {
      fail(e);
    }
  }

  /** After a download row's payee was changed, offer a rule (#110). */
  async function offerRule(v: PendingView, payee: string): Promise<void> {
    offer = null;
    if (v.bank_name === null || payee.trim() === v.payee.trim()) return;
    const o = await call(commands.payeeRuleOffer(v.bank_name, payee));
    if (o !== null) offer = { ...o, bank: v.bank_name };
  }

  async function saveRule(): Promise<void> {
    if (offer === null) return;
    try {
      await call(commands.payeeRuleSave(offer.rule, offer.kind, offer.pattern, offer.payee));
      statusState.show("Rule saved: later downloads use it.");
      offer = null;
      error = null;
      await focusNext();
    } catch (e) {
      fail(e);
    }
  }

  function skipRule(): void {
    offer = null;
    void focusNext();
  }

  const kinds: { value: RuleMatch; label: string }[] = [
    { value: "contains", label: "contains" },
    { value: "starts_with", label: "starts with" },
  ];
</script>

{#snippet name(n: NameCheck)}
  {#if n.resolved !== null}
    {n.resolved}
  {:else if n.given === ""}
    <span class="bad">⚠ No category yet</span>
  {:else}
    <span class="bad">⚠ {n.given}</span><span class="why">{n.error}</span>
  {/if}
{/snippet}

<div class="review">
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  {#if entriesState.error}<p class="err" role="alert">{entriesState.error}</p>{/if}
  {#if offer}
    <form class="offer" aria-label="Payee rule" onsubmit={(e) => { e.preventDefault(); void saveRule(); }}>
      <p>
        {offer.rule === null ? "Use this payee next time?" : "Change the rule for this name?"}
        The bank sent “{offer.bank}”.
      </p>
      <label>When the bank's name
        <select aria-label="Match" bind:value={offer.kind}>
          {#each kinds as k (k.value)}<option value={k.value}>{k.label}</option>{/each}
        </select>
      </label>
      <input aria-label="Text" bind:value={offer.pattern} />
      <label>use payee <PayeeBox label="Payee for the rule" bind:value={offer.payee} /></label>
      <button type="submit">Save rule</button>
      <button type="button" onclick={skipRule}>No</button>
    </form>
  {/if}
  {#if entries.length === 0}
    <p>No entries are waiting.</p>
  {:else}
    <table bind:this={table}>
      <thead>
        <tr>
          <th>Date</th><th>Payee</th><th class="num">Amount</th><th>Account</th><th>Category</th><th>Memo</th>
          <th>From</th><th></th>
        </tr>
      </thead>
      <tbody>
        {#each entries as v (v.id)}
          {#if heads.has(v.id)}
            <tr class="group"><th colspan="8" scope="colgroup">{shown(v.account)}</th></tr>
          {/if}
          {#if editing === v.id}
            <tr class="edit fields">
              <td><input aria-label="Date" bind:value={form.date} size="10" onblur={() => (form.date = completeDate(form.date, v.date))} /></td>
              <td><PayeeBox label="Payee" bind:value={form.payee} /></td>
              <td class="num">
                <input aria-label="Amount" class="num" bind:value={form.amount} size="9" />
              </td>
              <td><NameCombo label="Account" names={v.fitid === null ? entriesState.list.accounts : [...entriesState.list.accounts, ...entriesState.list.money_market]} bind:value={form.account} /></td>
              <td>
                {#if form.splits.length > 0}
                  Split ({form.splits.length})
                {:else}
                  <div class="line">
                    <NameCombo label="Category" names={choices(v)} paths bind:value={form.category} />
                    <button type="button" title="Give each part of the amount its own category" onclick={() => void startSplit()}>Split</button>
                  </div>
                {/if}
              </td>
              <td><input aria-label="Memo" bind:value={form.memo} /></td>
              <td>{v.sender}</td>
              <td class="acts">
                <button type="button" onclick={() => void save(v)}>Save</button>
                <button type="button" onclick={() => void cancelEdit(v)}>Cancel</button>
              </td>
            </tr>
            {#if form.splits.length > 0}
              <tr class="edit">
                <td colspan="8">
                  <SplitLines bind:this={splitLines} bind:lines={form.splits} total={form.amount} names={choices(v)} onerror={fail} />
                </td>
              </tr>
            {/if}
          {:else}
            <tr class:notready={!v.ready} data-entry={v.id}>
              <td>{displayDate(v.date)}</td>
              <td>
                {v.payee}{#if v.bank_name !== null && v.bank_name !== v.payee}<span class="why">Bank: {v.bank_name}</span>{/if}
                {#if v.check_num}<span class="why">Check {v.check_num}</span>{/if}
              </td>
              <td class="num">{formatMoney(v.amount)}{#if v.fitid !== null && v.amount.startsWith("-")}<span class="why">Money in</span>{/if}</td>
              <td>{@render name(v.account)}</td>
              <td>
                {#if v.category !== null}
                  {@render name(v.category)}
                {:else}
                  Split ({v.splits.length})
                  {#each v.splits as s, i (i)}
                    <div class="line">
                      <span class="num">{formatMoney(s.amount)}</span>
                      {@render name(s.category)}{#if s.memo}<span class="why">{s.memo}</span>{/if}
                    </div>
                  {/each}
                {/if}
              </td>
              <td>{v.memo}</td>
              <td>{v.sender}</td>
              <td class="acts">
                <button type="button" class="go" disabled={!v.ready} title={v.ready ? "" : "Fix what is marked ⚠ first (Edit)"}
                  onclick={() => void approve([v.id])}>Approve</button>
                {#if v.category === null}
                  <button type="button" disabled={!v.ready} title={v.ready ? "Approve, then edit it in the register" : "Fix what is marked ⚠ first (Edit)"}
                    onclick={() => void approveAndOpen(v)}>Approve and open</button>
                {/if}
                <button type="button" class="edit" onclick={() => edit(v)}>Edit</button>
                <button type="button" onclick={() => void reject(v)}>Reject</button>
              </td>
            </tr>
          {/if}
        {/each}
      </tbody>
    </table>
  {/if}
  <footer>
    {#if entries.length > 0}
      <button type="button" disabled={ready.length === 0} onclick={() => void approve(ready.map((v) => v.id))}>
        Approve all ready ({ready.length})
      </button>
      <button type="button" onclick={close}>Later</button>
    {:else}
      <!-- Nothing waits: nothing to put off. -->
      <button type="button" bind:this={closeButton} onclick={close}>Close</button>
    {/if}
  </footer>
</div>

<style>
  .review {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 0.2rem 0.5rem;
    vertical-align: top;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .line {
    display: flex;
    gap: 0.5rem;
  }
  .bad {
    font-weight: bold;
  }
  .why {
    display: block;
    opacity: 0.8;
    font-size: var(--fs-register);
  }
  /* Narrow enough that Save stays in sight. */
  .fields :global(input) {
    width: clamp(8rem, 11vw, 16rem);
    box-sizing: border-box;
  }
  .fields input[size] {
    width: 6.5rem;
  }
  .acts {
    white-space: nowrap;
  }
  .group th {
    padding-top: 0.6rem;
    border-bottom: 1px solid var(--line-soft);
  }
  .err {
    color: var(--bad);
  }
  .offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    padding: 0.5rem;
    margin-bottom: 0.75rem;
    border: 1px solid var(--line-soft);
  }
  .offer p {
    flex-basis: 100%;
    margin: 0;
  }
  footer {
    display: flex;
    gap: 0.5rem;
    justify-content: flex-start;
    margin-top: 0.75rem;
  }
</style>
