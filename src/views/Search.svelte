<script lang="ts">
  // What the search window shows (UI-070): the matches, read again each
  // time the window comes back and whenever the book changes.
  import { tick } from "svelte";
  import { call, commands } from "../lib/api";
  import { displayDate } from "../lib/format/date";
  import AccountBalance from "../lib/components/AccountBalance.svelte";
  import { listsState } from "../lib/state/lists.svelte";
  import { registerState } from "../lib/state/register.svelte";
  import { searchState } from "../lib/state/search.svelte";
  import { viewState } from "../lib/state/view.svelte";
  import type { SearchHit, SearchLine, SearchPage } from "../lib/types/bindings";

  const LIMIT = 200;

  const q = $derived(searchState.text);
  const scope = $derived(searchState.account);
  let page = $state<SearchPage | null>(null);
  let error = $state<string | null>(null);
  let list = $state<HTMLElement>();
  let seq = 0;

  $effect(() => {
    const text = q;
    const account = scope;
    void searchState.version;
    const mine = ++seq;
    call(commands.searchTransactions({ text, account, limit: LIMIT })).then(
      async (p) => {
        if (mine !== seq) return;
        page = p;
        error = null;
        await tick();
        if (list) list.scrollTop = searchState.scroll;
      },
      (e) => {
        if (mine === seq) error = e instanceof Error ? e.message : String(e);
      },
    );
  });

  /** Show the match in its account: the register opens scrolled to it,
   * selected (as the other side of a transfer does). */
  async function jump(h: SearchHit) {
    viewState.navigate("account", { account: h.account });
    await registerState.goToTransaction(h.account, h.txn_id);
  }

  /** A matching split line: the transaction opens in its edit, the
   * split lines showing and this one marked (#82). */
  async function openLine(h: SearchHit, l: SearchLine) {
    viewState.navigate("account", { account: h.account });
    await registerState.goToTransaction(h.account, h.txn_id);
    registerState.editSplit = false;
    registerState.editLine = l.index;
    registerState.editing = h.txn_id;
  }
</script>

<section>
  <header>
    <span>
      “{q}” in {scope === null ? "all accounts" : (listsState.account(scope)?.name ?? "one account")}
    </span>
    {#if scope !== null}
      <button type="button" onclick={() => searchState.open(q)}>Search all accounts</button>
    {/if}
  </header>
  {#if error}<p class="err">{error}</p>{/if}
  {#if page === null}
    {#if !error}<p>Searching…</p>{/if}
  {:else if page.rows.length === 0}
    <p>No matches for “{q}”.</p>
  {:else}
    <p class="count">
      {page.total} {page.total === 1 ? "match" : "matches"}{page.total > page.rows.length ? `; showing the newest ${page.rows.length}. Narrow the search to see the rest.` : "."}
    </p>
    <div class="list" bind:this={list} onscroll={() => (searchState.scroll = list?.scrollTop ?? 0)}>
      <div class="row head" aria-hidden="true">
        <span>Date</span><span>Payee</span><span>Account</span><span>Category</span><span>Memo</span><span class="r">Amount</span>
      </div>
      {#each page.rows as h (`${h.txn_id}-${h.account}`)}
        {@const acct = listsState.account(h.account)?.name ?? ""}
        <button type="button" class="row" onclick={() => void jump(h)} title="Show in {acct}">
          <span>{displayDate(h.date)}</span>
          <span class="t">{h.payee_name || "(no payee)"}{h.status === "void" ? " (void)" : ""}</span>
          <span class="t">{acct}</span>
          <span class="t">{h.category}</span>
          <span class="t">{h.memo}</span>
          <span class="r"><AccountBalance amount={h.amount} /></span>
        </button>
        {#each h.lines as l (l.index)}
          <button type="button" class="row line" onclick={() => void openLine(h, l)} title="Open the split in {acct}">
            <span></span>
            <span class="t hint">Split line {l.index + 1}</span>
            <span></span>
            <span class="t">{l.category}</span>
            <span class="t">{l.memo}</span>
            <span class="r"><AccountBalance amount={l.amount} /></span>
          </button>
        {/each}
      {/each}
    </div>
  {/if}
</section>

<style>
  /* The list scrolls, not the window: its name and count stay. */
  section {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: baseline;
  }
  .count {
    opacity: 0.85;
    margin: 0.4rem 0;
  }
  .list {
    overflow: auto;
    min-height: 0;
  }
  .row {
    display: grid;
    grid-template-columns: 6.5rem 1.2fr 1fr 1.2fr 1.4fr 7rem;
    gap: 0.5rem;
    width: 100%;
    text-align: left;
    padding: 0.2rem 0.4rem;
    font-size: var(--fs-register);
    background: none;
    border: 0;
    border-bottom: 1px solid var(--line-soft);
    color: inherit;
    font-family: inherit;
    cursor: pointer;
  }
  button.row:hover,
  button.row:focus-visible {
    background: var(--hover-bg);
  }
  /* A split line under its transaction: indented, no rule between. */
  .line {
    padding-left: 1.5rem;
  }
  .hint {
    font-style: italic;
    opacity: 0.85;
  }
  .head {
    font-weight: 600;
    cursor: default;
    opacity: 0.8;
  }
  .t {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .r {
    text-align: right;
  }
  .err {
    color: var(--bad);
  }
</style>
