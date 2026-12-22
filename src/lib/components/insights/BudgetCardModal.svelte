<script lang="ts">
  // Customize the Budget card (CARD-090): the months it counts, which
  // categories it lists, and how many. "Ones I choose" lists every
  // checked one, so How many goes. Nothing changes until OK.
  import { bookSettings } from "../../state/booksettings.svelte";
  import { budgetState } from "../../state/budget.svelte";
  import { listsState } from "../../state/lists.svelte";
  import type { BudgetId, CardList, CardPeriod, CategoryId } from "../../types/bindings";
  import Modal from "../Modal.svelte";

  let { budget, onclose }: { /** The budget the card shows. */ budget: BudgetId; onclose: () => void } = $props();

  const now = bookSettings.value.budget_card;
  let period = $state<CardPeriod>(now.period);
  let list = $state<CardList>(now.list);
  let rows = $state(now.rows);
  let chosen = $state<CategoryId[]>([...now.categories]);
  let error = $state<string | null>(null);
  let saving = $state(false);

  /** The budget's expense categories, the ones the card can list. */
  const items = $derived.by(() => {
    const on = budgetState.list.find((b) => b.id === budget)?.categories ?? [];
    return listsState.categories
      .filter((c) => c.kind === "expense" && on.includes(c.id))
      .map((c) => ({ id: c.id, label: listsState.categoryPath(c.id) }))
      .sort((a, b) => a.label.localeCompare(b.label));
  });
  const missing = $derived(list === "chosen" && !items.some((i) => chosen.includes(i.id)));

  // One chosen for another budget stays chosen.
  const others = () => chosen.filter((c) => !items.some((i) => i.id === c));

  function set(c: CategoryId, on: boolean) {
    chosen = on ? [...chosen, c] : chosen.filter((x) => x !== c);
  }

  async function save(e: Event) {
    e.preventDefault();
    if (saving || missing) return;
    saving = true;
    error = await bookSettings.update({
      budget_card: { ...bookSettings.value.budget_card, period, list, rows, categories: [...chosen] },
    });
    saving = false;
    if (error === null) onclose();
  }
</script>

<Modal help="insights/budget-card" title="Customize budget card" {onclose}>
  <form onsubmit={save}>
    <label class="row">
      <span>Period</span>
      <select bind:value={period}>
        <option value="month">This month</option>
        <option value="year_to_date">Year to date</option>
      </select>
    </label>
    <label class="row">
      <span>Categories listed</span>
      <select bind:value={list}>
        <option value="over">Most over budget</option>
        <option value="near">Closest to the limit</option>
        <option value="chosen">Ones I choose</option>
      </select>
    </label>
    {#if list === "chosen"}
      <div class="filter">
        <ul class="list" aria-label="Categories">
          {#each items as item (item.id)}
            <li>
              <label class="check">
                <input type="checkbox" checked={chosen.includes(item.id)} onchange={(e) => set(item.id, e.currentTarget.checked)} />
                {item.label}
              </label>
            </li>
          {:else}
            <li>This budget has no expense categories.</li>
          {/each}
        </ul>
        <div class="side">
          <button type="button" onclick={() => (chosen = [...others(), ...items.map((i) => i.id)])}>Select all</button>
          <button type="button" onclick={() => (chosen = others())}>Clear all</button>
        </div>
      </div>
      {#if missing}<p class="err" role="alert">Check at least one category.</p>{/if}
    {:else}
      <label class="row">
        <span>How many</span>
        <select bind:value={rows}>
          {#each [3, 5, 10] as n (n)}<option value={n}>{n}</option>{/each}
        </select>
      </label>
    {/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="buttons">
      <button type="button" onclick={onclose}>Cancel</button>
      <button type="submit" disabled={saving || missing}>OK</button>
    </div>
  </form>
</Modal>

<style>
  form {
    display: grid;
    gap: 0.6rem;
  }
  .row {
    display: grid;
    grid-template-columns: 9rem 1fr;
    gap: 0.5rem;
    align-items: center;
  }
  .filter {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 1rem;
    align-items: start;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0.25rem;
    border: 1px solid var(--line);
    border-radius: 4px;
    height: 16rem;
    min-width: min(20rem, 80vw);
    overflow: auto;
  }
  .check {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
  }
  .side {
    display: grid;
    gap: 0.4rem;
  }
  .err {
    color: var(--bad);
    margin: 0;
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
    justify-content: flex-end;
  }
</style>
