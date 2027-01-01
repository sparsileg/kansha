<script lang="ts">
  // File > Import > Bank or Card (OFX/QFX)… (MIG-207): choose or drop a
  // checking, savings, money market, or card download, check which account each
  // statement goes to and what happens to each row: matched to an entry
  // typed by hand, which becomes cleared (#107), or added to Review entries with no category
  // yet. A row still waiting in Review entries from an earlier download
  // is not added again but may match now; a row approved, rejected, or
  // matched before is skipped; an entry in review that repeats such a row
  // is listed and removed (#118). Every match and count comes
  // from Rust; this only shows them and collects the choices.
  import AllImports from "./AllImports.svelte";
  import FileDrop from "./FileDrop.svelte";
  import { dropped } from "./dropped";
  import { confirmRollback, rollbackDone } from "./rollback";
  import Modal from "../Modal.svelte";
  import { call, commands } from "../../api";
  import { displayDate, displayDatesIn } from "../../format/date";
  import { formatCount, formatMoney } from "../../format/money";
  import { openReconcile } from "../../shell/nav";
  import { entriesState } from "../../state/entries.svelte";
  import { reconcileState } from "../../state/reconcile.svelte";
  import { everythingChanged } from "../../state/refresh";
  import type {
    BankMatch,
    BankOptions,
    BankPreview,
    BankResult,
    BankRowPreview,
    BankStatementPreview,
    ImportBatch,
    MatchEntry,
    ReconcileOffer,
    StatementAccount,
  } from "../../types/bindings";

  let { onclose }: { onclose: () => void } = $props();

  let options = $state<BankOptions>({ accounts: {}, rows: {} });
  let preview = $state<BankPreview | null>(null);
  let result = $state<BankResult | null>(null);
  /** The accounts of the preview imported, to name in the result. */
  let accounts = $state<StatementAccount[]>([]);
  let batches = $state<ImportBatch[] | null>(null);
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  let rolledBack = $state<string | null>(null);

  const FOUND: Record<BankMatch, string> = {
    chosen: "Chosen",
    remembered: "Chosen before",
    number: "Account number ends the same",
    several: "Several end the same: choose one",
    none: "No account ends the same: choose one",
    skipped: "Left out",
  };

  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

  async function work<T>(label: string, f: () => Promise<T>): Promise<T | undefined> {
    busy = label;
    error = null;
    try {
      return await f();
    } catch (e) {
      error = message(e);
      return undefined;
    } finally {
      busy = null;
    }
  }

  async function choose() {
    const path = await commands.pickBankFile(null);
    if (path) await openPath(path);
  }

  /** Another file: the answers given for the last one do not apply. */
  function opened(p: BankPreview) {
    options = { accounts: {}, rows: {} };
    preview = p;
  }

  async function openPath(path: string) {
    result = null;
    await work("Reading…", async () => {
      opened(await call(commands.bankOpen(path)));
    });
  }

  async function drop(files: File[]) {
    if (!files[0]) return;
    result = null;
    const file = await dropped(files[0]);
    await work("Reading…", async () => {
      opened(await call(commands.bankOpenDropped(file)));
    });
  }

  async function setAccount(s: BankStatementPreview, v: string) {
    options.accounts[s.key] = v === "" ? null : Number(v);
    await work("Checking…", async () => {
      preview = await call(commands.bankPreview(options));
    });
  }

  // The match window: checked again at once; kept for the book once
  // imported. A number out of range is put back.
  async function setDays(input: HTMLInputElement) {
    const d = Number(input.value);
    if (!preview || !Number.isInteger(d) || d < 0 || d > 30) {
      if (preview) input.value = String(preview.days);
      return;
    }
    if (d === preview.days) return;
    options.days = d;
    await work("Checking…", async () => {
      preview = await call(commands.bankPreview(options));
    });
  }

  // A row's fate: "review", "t:<id>" to match that transaction, or
  // "u:<id>" to match it and change its amount to the bank's (#107).
  const fateValue = (r: BankRowPreview) =>
    r.fate === "matched" && r.txn ? `${r.update ? "u" : "t"}:${r.txn.txn}` : r.fate === "deleted" ? "skip" : "review";
  // A near match whose amount may change: not split, not reconciled.
  const updatable = (t: MatchEntry) => !t.split && !t.reconciled;

  async function setFate(s: BankStatementPreview, r: BankRowPreview, v: string) {
    options.rows ??= {};
    options.rows[s.key] ??= {};
    const mine = options.rows[s.key];
    const id = Number(v.slice(2));
    // "skip": a row imported before, its transaction since deleted, is
    // left out again (#116).
    if (v === "skip") delete mine[r.fitid];
    else mine[r.fitid] = v === "review" ? "review" : v.startsWith("u:") ? { update: id } : { match: id };
    await work("Checking…", async () => {
      preview = await call(commands.bankPreview(options));
    });
  }

  const describe = (t: MatchEntry) => `${displayDate(t.date)} ${t.check_num ? `check ${t.check_num} ` : ""}${t.payee || "(no payee)"} ${formatMoney(t.amount)}`;
  // Rows to look at before importing: a match picked among several, or
  // a near match not taken. Choosing for the row clears the flag.
  const check = (r: BankRowPreview) =>
    !r.chosen && ((r.fate === "matched" && r.several) || (r.fate === "review" && r.near.length > 0));
  const open = (s: BankStatementPreview) => s.lines.filter((r) => r.fate !== "seen");

  async function run() {
    const r = await work("Importing…", () => call(commands.bankRun(options)));
    if (!r) return;
    accounts = preview?.accounts ?? [];
    result = r;
    preview = null;
    await everythingChanged();
  }

  const accountName = (id: number) => accounts.find((a) => a.id === id)?.name ?? "the account";

  // Reconcile from the file (#107): the start form shows its balance and
  // date to take or leave; a session in progress is shown as it is.
  async function reconcile(o: ReconcileOffer) {
    reconcileState.offer = o;
    onclose();
    await openReconcile(o.account);
  }

  function openReview() {
    entriesState.open();
    onclose();
  }

  function cancel() {
    if (preview) void call(commands.bankCancel());
    onclose();
  }

  const range = (a: string | null, b: string | null) => (a && b ? `${displayDate(a)} – ${displayDate(b)}` : "");
  const where = (line: number | null) => (line !== null ? `line ${line}: ` : "");

  // --- All imports (MIG-080) ------------------------------------------

  async function showBatches() {
    result = null;
    await work("Loading…", async () => {
      batches = await call(commands.importBatches());
    });
  }

  async function rollBack(b: ImportBatch) {
    const check = await work("Checking…", () => call(commands.importRollbackCheck(b.id)));
    if (!check || !(await confirmRollback(b, check))) return;
    const r = await work("Rolling back…", () => call(commands.importRollback(b.id)));
    if (!r) return;
    batches = await call(commands.importBatches());
    rolledBack = rollbackDone(r);
    await everythingChanged();
  }
</script>

{#snippet experimental()}
  <p class="bad">
    <strong>⚠ Importing bank downloads is experimental.</strong> Checking, savings, and money market files are not very well tested yet. Check the
    result against your bank's website; All imports… can roll an import back.
  </p>
{/snippet}

<Modal help="register/bank-and-card-downloads" title={batches ? "All imports" : "Import a bank or card download"} fit onclose={cancel}>
  {#if batches}
    <AllImports {batches} busy={busy !== null} {rolledBack} onrollback={(b) => void rollBack(b)} onback={() => (batches = null)} />
  {:else if result}
    {#if result.batch === null}
      <p role="status">
        Nothing new: {formatCount(result.in_review)} rows already wait in Review entries; {formatCount(result.skipped)} were approved, rejected,
        or matched before.{#if result.restored > 0}{" "}{formatCount(result.restored)} of them had lost their cleared mark and are cleared again.{/if}
      </p>
    {:else}
      <p role="status">
        ✓ {formatCount(result.matched)} rows matched to entries you typed, now cleared; {formatCount(result.added)} rows added to Review entries{result.in_review
          ? `; ${formatCount(result.in_review)} already there, left as they were`
          : ""}{result.updated ? `; ${formatCount(result.updated)} entries changed to the bank's amount` : ""}{result.skipped ? `; ${formatCount(result.skipped)} decided before, skipped` : ""}{result.removed ? `; ${formatCount(result.removed)} repeats removed from Review entries` : ""}{result.restored ? `; ${formatCount(result.restored)} matched before, cleared again` : ""}.{#if result.added > 0}{" "}Give each a category there, then approve it.{/if}
      </p>
    {/if}
    {#each result.reconcile as o (o.account)}
      <p class="offer">
        The download gives {accountName(o.account)}'s balance as {formatMoney(o.statement_balance)} on {displayDate(o.statement_date)}.
        <button type="button" onclick={() => void reconcile(o)}>Reconcile {accountName(o.account)}…</button>
        {#if o.in_review > 0}
          <br /><small class="bad"
            >⚠ {formatCount(o.in_review)} of its rows wait in Review entries: the difference may not reach zero until you approve or reject them.</small
          >
        {/if}
        <br /><small>That is the balance on the day of the download. Reconcile asks for your statement's own date and balance.</small>
      </p>
    {/each}
    <div class="buttons">
      {#if result.added + result.in_review > 0}<button type="button" onclick={openReview}>Open Review entries</button>{/if}
      <button type="button" onclick={() => (result = null)}>Import another</button>
      <button type="button" onclick={onclose}>Close</button>
    </div>
  {:else if !preview}
    <p>
      Choose a download from your bank's or card's website (OFX or QFX). Each statement goes to the checking, savings, money market, or credit card account
      whose number ends in the same digits. A row that matches an entry you typed (same amount, dates close enough: 10 days unless you change it) marks that entry cleared; the rest go to
      <strong>Review entries</strong> with no category, for you to fill in and approve. A row still in Review entries from an earlier download is not added twice, and may match now; a row
      approved, rejected, or matched before is skipped.
    </p>
    {@render experimental()}
    <FileDrop label="Drop a bank or card download here" disabled={busy !== null} onchoose={() => void choose()} ondropfiles={(f) => void drop(f)} ondroppaths={(p) => void openPath(p[0])} />
    {#if busy}<p role="status">{busy}</p>{/if}
    <p class="row">
      <button type="button" onclick={showBatches} disabled={busy !== null}>All imports…</button>
    </p>
  {:else}
    <p>
      <strong>{preview.file_name}</strong>: {formatCount(preview.matched)} matched, {formatCount(preview.new)} to review{preview.near
        ? ` (${formatCount(preview.near)} with a near match)`
        : ""}, {formatCount(preview.in_review)} already in review, {formatCount(preview.seen)} decided before{preview.repeats
        ? `, ${formatCount(preview.repeats)} repeats to remove from Review entries`
        : ""}.
    </p>
    {#if preview.statements.some((s) => !s.card)}{@render experimental()}{/if}
    {#if preview.statements.some((s) => s.lines.some(check))}
      <p class="bad">
        ⚠ {formatCount(preview.statements.reduce((n, s) => n + s.lines.filter(check).length, 0))} rows to check, shaded below: pick the
        right entry, or leave the choice as it is.
      </p>
    {/if}
    <p class="window">
      <label
        >Match entries up to <input
          type="number"
          min="0"
          max="30"
          value={preview.days}
          disabled={busy !== null}
          onchange={(e) => void setDays(e.currentTarget)}
        /> days from the bank's date</label
      >
      <small>A wider window catches late posting (hotels, rentals); a narrower one is safer with repeat charges of one amount.</small>
    </p>
    {#if preview.statements.some((s) => s.lines.length > 0)}
      <p class="legend">
        <span class="key review">Goes to Review entries</span> <span class="key check">To check</span> Unshaded rows match an entry.
      </p>
    {/if}
    {#if preview.imported_before}
      <p role="alert"><strong>⚠ This file was imported before ({preview.imported_before}).</strong> Rows still waiting in Review entries are checked for matches again, never added twice; rows approved, rejected, or matched are skipped.</p>
    {/if}
    <table>
      <thead>
        <tr>
          <th>Account ending</th><th>Type</th><th>Import into</th><th>Dates</th><th class="num">Rows</th><th class="num">Matched</th>
          <th class="num">To review</th><th class="num">Already in review</th><th class="num">Decided before</th><th class="num">Statement balance</th>
        </tr>
      </thead>
      <tbody>
        {#each preview.statements as s (s.key)}
          <tr class:off={s.account === null}>
            <td>…{s.last4}</td>
            <td>{s.card ? "credit card" : s.acct_type.toLowerCase()}</td>
            <td>
              <select aria-label={`Import account ending ${s.last4} into`} value={s.account ?? ""} disabled={busy !== null} onchange={(e) => void setAccount(s, e.currentTarget.value)}>
                <option value="">{s.account === null && s.found !== "skipped" ? "Choose…" : "Leave out"}</option>
                {#each preview.accounts.filter((a) => a.card === s.card) as a (a.id)}<option value={a.id}>{a.name}{a.last4 ? ` (…${a.last4})` : ""}</option>{/each}
              </select>
              <br /><small class:bad={s.found === "several" || s.found === "none"}>{FOUND[s.found]}</small>
            </td>
            <td>{range(s.first_date, s.last_date)}</td>
            <td class="num">{s.rows}</td>
            <td class="num">{s.matched}</td>
            <td class="num">{s.new}</td>
            <td class="num">{s.in_review}</td>
            <td class="num">{s.seen}</td>
            <td class="num">{s.balance !== null ? formatMoney(s.balance) : ""}{#if s.balance_date}<br /><small>{displayDate(s.balance_date)}</small>{/if}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#each preview.statements.filter((s) => open(s).length > 0) as s (s.key)}
      <h3>Rows of …{s.last4}</h3>
      <div class="rows">
        <table>
          <thead>
            <tr><th>Date</th><th>Bank row</th><th class="num">Amount</th><th>What happens</th></tr>
          </thead>
          <tbody>
            {#each open(s) as r (r.fitid)}
              <tr class:check={check(r)} class:review={!check(r) && r.fate === "review"}>
                <td>{displayDate(r.date)}</td>
                <td>{r.name}{#if r.check_num}<br /><small>Check {r.check_num}</small>{/if}</td>
                <td class="num">{formatMoney(r.amount)}</td>
                <td>
                  {#if r.deleted}
                    <select
                      aria-label={`What happens to ${r.name} of ${displayDate(r.date)}`}
                      value={fateValue(r)}
                      disabled={busy !== null}
                      onchange={(e) => void setFate(s, r, e.currentTarget.value)}
                    >
                      <option value="skip">Skip</option>
                      <option value="review">Add to Review entries again</option>
                    </select>
                    <br /><small>Imported before, since deleted</small>
                  {:else if r.candidates.length || r.near.length}
                    <select
                      aria-label={`What happens to ${r.name} of ${displayDate(r.date)}`}
                      value={fateValue(r)}
                      disabled={busy !== null}
                      onchange={(e) => void setFate(s, r, e.currentTarget.value)}
                    >
                      {#each r.candidates as t (t.txn)}<option value={`t:${t.txn}`}>Match {describe(t)}</option>{/each}
                      {#each r.near as t (t.txn)}
                        <option value={`t:${t.txn}`}>Match {describe(t)} (amount differs)</option>
                        {#if updatable(t)}<option value={`u:${t.txn}`}>Match {describe(t)}, change it to {formatMoney(r.amount)}</option>{/if}
                      {/each}
                      <option value="review">{r.fate === "in_review" || r.in_review_before ? "Leave in Review entries" : "Add to Review entries"}</option>
                    </select>
                    {#if r.fate === "matched" && r.several && !r.chosen}<br /><small class="bad">⚠ Several entries could match: check this one</small>{/if}
                    {#if r.fate === "review" && r.near.length && !r.chosen}<br /><small class="bad">⚠ Near match: same day and payee, another amount</small>{/if}
                    {#if r.update}<br /><small>The entry's amount changes to the bank's; rolling back puts it back.</small>{/if}
                    {#if r.near.some((t) => !updatable(t))}<br /><small>A split or reconciled entry keeps its amount: change it in the register.</small>{/if}
                  {:else if r.fate === "in_review"}
                    Already in Review entries
                  {:else}
                    Add to Review entries
                  {/if}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/each}
    {#each preview.statements.filter((s) => s.repeats.length > 0) as s (s.key)}
      <h3>Repeats in Review entries: …{s.last4}</h3>
      <p class="note">
        These entries wait in Review entries, but an earlier download already brought the same charge (same date, amount and name).
        Importing removes them; your register does not change.
      </p>
      <div class="rows">
        <table aria-label={`Repeats in Review entries for …${s.last4}`}>
          <tbody>
            {#each s.repeats as r, i (i)}
              <tr><td>{displayDate(r.date)}</td><td>{r.payee}</td><td class="num">{formatMoney(r.amount)}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/each}
    {#each preview.statements.filter((s) => s.unmatched.length > 0) as s (s.key)}
      <h3>Not in the download: …{s.last4}</h3>
      <p class="note">
        Entries in the account dated {range(s.first_date, s.last_date)}, not cleared, that no bank row matches: not posted yet, or
        mistyped. Check them against the bank's site.
      </p>
      <div class="rows">
        <table aria-label={`Entries not in the download for …${s.last4}`}>
          <tbody>
            {#each s.unmatched as t (t.txn)}
              <tr><td>{displayDate(t.date)}</td><td>{t.payee || "(no payee)"}</td><td class="num">{formatMoney(t.amount)}</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/each}
    {#if preview.problems.length}
      <p class="bad">⚠ {preview.problems.length === 1 ? "This part of the file is" : `These ${preview.problems.length} parts of the file are`} left out:</p>
      <ul class="notes">
        {#each preview.problems as n, i (i)}<li>{where(n.line)}{displayDatesIn(n.message)}</li>{/each}
      </ul>
    {/if}
    <p class="note">
      A match marks the entry you typed cleared and changes nothing else, unless you chose to change it to the bank's amount. Rows for review arrive with no category; approving one makes it a
      cleared transaction in the account's register.
    </p>
    <div class="buttons">
      {#if busy}<span>{busy}</span>{/if}
      <button type="button" onclick={() => void run()} disabled={busy !== null || !preview.ready}>
        Import: {formatCount(preview.matched)} matched, {formatCount(preview.new)} to Review entries{preview.repeats
          ? `, ${formatCount(preview.repeats)} repeats removed`
          : ""}
      </button>
      <button type="button" onclick={cancel}>Cancel</button>
    </div>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
</Modal>

<style>
  table {
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 0.1rem 0.5rem;
    vertical-align: top;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  /* Prose wraps to the width the table sets, never widens the dialog. */
  p,
  .notes {
    contain: inline-size;
  }
  h3 {
    font-size: var(--fs-ui);
    margin: 0.75rem 0 0.25rem;
  }
  .rows {
    max-height: 18rem;
    overflow-y: auto;
  }
  .off td {
    opacity: 0.6;
  }
  .notes {
    font-size: var(--fs-small);
  }
  tr.check td {
    background: color-mix(in srgb, var(--bad) 14%, transparent);
  }
  .window small {
    display: block;
  }
  input[type="number"] {
    width: 4em;
  }
  .key {
    padding: 0 0.4rem;
  }
  .key.review {
    background: color-mix(in srgb, var(--good) 14%, transparent);
    box-shadow: inset 3px 0 0 var(--good);
    font-weight: bold;
  }
  .key.check {
    background: color-mix(in srgb, var(--bad) 14%, transparent);
    box-shadow: inset 3px 0 0 var(--bad);
  }
  tr.review td {
    background: color-mix(in srgb, var(--good) 14%, transparent);
    font-weight: bold;
  }
  tr.review td:first-child {
    box-shadow: inset 3px 0 0 var(--good);
  }
  tr.check td:first-child {
    box-shadow: inset 3px 0 0 var(--bad);
  }
  .bad,
  .err {
    color: var(--bad);
  }
  .note {
    opacity: 0.8;
  }
  .offer button {
    margin-left: 0.5rem;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.75rem;
    flex-wrap: wrap;
  }
</style>
