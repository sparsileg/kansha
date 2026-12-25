<script lang="ts">
  // File > Export > Investment Transactions (CSV)… (INV-080, #65): pick an
  // investment account (the register's, if it is one) and a date range
  // (the reports' choices, Year to date first), then Rust writes every
  // transaction in it to the Downloads folder and the status line says
  // where. With `all`, File > Export > All Transactions (CSV)… (RPT-055,
  // #130): every account of the book, All dates first.
  import { untrack } from "svelte";
  import Modal from "../Modal.svelte";
  import DatePicker from "./DatePicker.svelte";
  import { call, commands } from "../../api";
  import { displayDate } from "../../format/date";
  import { rangeGroups } from "../../reports/meta";
  import { groupAccounts } from "../../state/groups";
  import { listsState } from "../../state/lists.svelte";
  import { registerState } from "../../state/register.svelte";
  import { statusState } from "../../state/status.svelte";
  import type { DatePreset, DateRange, ResolvedRange } from "../../types/bindings";

  let { onclose, all = false }: { onclose: () => void; all?: boolean } = $props();

  // As the account list has them, closed ones after the open.
  const listed = $derived(groupAccounts(listsState.accounts, true).flatMap((g) => g.accounts).filter((a) => a.investment));
  const accounts = $derived([...listed.filter((a) => a.status === "open"), ...listed.filter((a) => a.status !== "open")]);
  let chosen = $state(untrack(() => (accounts.find((a) => a.id === registerState.accountId) ?? accounts[0])?.id));

  let range = $state<DateRange>({ preset: untrack(() => all) ? "all_dates" : "year_to_date", from: null, to: null });
  let resolved = $state<ResolvedRange | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  const ready = $derived(all || chosen !== undefined);
  const today = $derived(listsState.today);

  // The preset's dates, shown beside it.
  $effect(() => {
    const r = $state.snapshot(range);
    call(commands.reportRange(r)).then(
      (x) => ((resolved = x), (error = null)),
      (e) => (error = e instanceof Error ? e.message : String(e)),
    );
  });

  function setPreset(value: string) {
    const preset = value as DatePreset;
    // Custom starts from the dates the last choice showed.
    range =
      preset === "custom"
        ? { preset, from: resolved?.from ?? null, to: resolved?.to ?? null }
        : { preset, from: null, to: null };
  }

  async function exportCsv(e: SubmitEvent) {
    e.preventDefault();
    if (busy || !ready) return;
    busy = true;
    error = null;
    try {
      const dates = $state.snapshot(range);
      const path = await call(
        all || chosen === undefined ? commands.transactionsExportCsv(dates) : commands.invExportCsv(chosen, dates),
      );
      statusState.show(`Saved to ${path}`);
      onclose();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }
</script>

<Modal
  help={all ? "backups/take-your-data-out" : "investments/export-to-check-against-your-broker"}
  title={all ? "Export all transactions" : "Export investment transactions"}
  {onclose}
>
  <form onsubmit={exportCsv}>
    {#if all}
      <p>Every account's transactions in one file, closed accounts and void transactions too.</p>
    {:else if accounts.length === 0}
      <p class="note">This book has no investment accounts.</p>
    {:else}
      <label>
        Account
        <select bind:value={chosen}>
          {#each accounts as a (a.id)}<option value={a.id}>{a.name}{a.status === "closed" ? " (closed)" : ""}</option>{/each}
        </select>
      </label>
    {/if}
    <label>
      Date range
      <select value={range.preset} onchange={(e) => setPreset(e.currentTarget.value)}>
        {#each rangeGroups(range.preset) as group, i (i)}
          {#each group as [v, label] (v)}<option value={v}>{label}</option>{/each}
        {/each}
      </select>
    </label>
    {#if range.preset === "custom"}
      <p class="dates">
        From <DatePicker label="From" value={range.from ?? ""} {today} onchange={(d) => (range.from = d)} />
        To <DatePicker label="To" value={range.to ?? today} {today} onchange={(d) => (range.to = d)} />
      </p>
    {:else if resolved}
      <p class="dates">
        {resolved.from ? `From ${displayDate(resolved.from)}` : "From the first transaction"} &nbsp; To
        {all && range.preset === "all_dates" ? "the last one, dated ahead or not" : displayDate(resolved.to)}
      </p>
    {/if}
    <p class="note">Every transaction in the range, oldest first, to the Downloads folder.</p>
    {#if all}
      <p>The file is not encrypted: anyone who opens it can read it. Delete it when you are done with it.</p>
    {/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="buttons">
      <span class="grow"></span>
      <button type="button" onclick={onclose}>Cancel</button>
      <button type="submit" disabled={busy || !ready}>{busy ? "Exporting…" : "Export"}</button>
    </div>
  </form>
</Modal>

<style>
  form {
    display: flex;
    flex-direction: column;
    gap: 0.6rem;
  }
  form > p {
    margin: 0;
  }
  .dates {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    margin: 0;
  }
  .note {
    margin: 0;
    opacity: 0.75;
  }
  .err {
    color: var(--bad);
    margin: 0;
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
  }
  .grow {
    flex: 1;
  }
</style>
