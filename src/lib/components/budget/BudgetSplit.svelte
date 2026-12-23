<script lang="ts">
  // Create Budget… (BUD-020): every category on the left, budgeted at its
  // average in every month, until a click moves it to the right, where
  // each month gets what it had. A click there moves it back. Amounts
  // and the largest-month order come from Rust.
  import { tick } from "svelte";
  import { formatMoneyWhole as dollars } from "../../format/money";
  import { monthShort } from "../../format/date";
  import { listsState } from "../../state/lists.svelte";
  import type { BudgetChoice, CategoryId } from "../../types/bindings";

  let { rows, moved = $bindable() }: { rows: BudgetChoice[]; moved: Record<CategoryId, boolean> } = $props();

  let byName = $state(true);

  /** Moved by hand, else where the last budget had it. */
  const isSpike = (r: BudgetChoice) => moved[r.category] ?? r.spike;
  const month = (n: number) => monthShort(`2000-${String(n).padStart(2, "0")}-01`).slice(0, 3);
  const path = (r: BudgetChoice) => listsState.categoryPath(r.category);

  const sides = $derived(
    [
      { spike: false, title: "Averaged: the same every month", all: "Move all ›" },
      { spike: true, title: "Spikes: month by month", all: "‹ Move all" },
    ].map((side) => {
      const mine = rows.filter((r) => isSpike(r) === side.spike);
      // As they come, the largest month is first.
      if (byName) mine.sort((a, b) => path(a).localeCompare(path(b)));
      const of = (income: boolean) => mine.filter((r) => (listsState.categoryById.get(r.category)?.kind === "income") === income);
      return {
        ...side,
        count: mine.length,
        groups: [
          { heading: "Expenses", rows: of(false) },
          { heading: "Income", rows: of(true) },
        ].filter((g) => g.rows.length),
      };
    }),
  );

  /** Move one; the keyboard stays in the list, on the row after it. */
  async function move(e: MouseEvent, r: BudgetChoice) {
    const list = (e.currentTarget as HTMLElement).closest(".list");
    const at = [...(list?.querySelectorAll("button") ?? [])].indexOf(e.currentTarget as HTMLButtonElement);
    moved = { ...moved, [r.category]: !isSpike(r) };
    await tick();
    const left = [...(list?.querySelectorAll("button") ?? [])];
    left[Math.min(at, left.length - 1)]?.focus({ preventScroll: true });
  }
  const moveAll = (spike: boolean) => (moved = Object.fromEntries(rows.map((r) => [r.category, spike])));
</script>

<div class="sides">
  {#each sides as side (side.spike)}
    <section aria-label={side.title}>
      <div class="top">
        <strong>{side.title} ({side.count})</strong>
        <button type="button" disabled={!side.count} onclick={() => moveAll(!side.spike)}>{side.all}</button>
      </div>
      <div class="list">
        <div class="line cols" aria-hidden="true">
          <span>Category</span><span class="num">Average</span><span class="num">Largest month</span>
        </div>
        {#each side.groups as g (g.heading)}
          <div class="head">{g.heading}</div>
          <ul>
            {#each g.rows as r (r.category)}
              <li>
                <button
                  type="button"
                  class="line"
                  title={`${path(r)}: ${side.spike ? "budget its average every month" : "budget it month by month"}`}
                  onclick={(e) => void move(e, r)}
                >
                  <span class="name">{path(r)}</span>
                  <span class="num">{dollars(r.average)}</span>
                  <span class="num">{dollars(r.largest)} <span class="mon">{month(r.largest_month)}</span></span>
                </button>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="none">{side.spike ? "None. Click a category on the left to move it here." : "None."}</p>
        {/each}
      </div>
    </section>
  {/each}
</div>
<label class="sort">
  Sort by
  <select bind:value={byName}>
    <option value={true}>Name</option>
    <option value={false}>Largest month</option>
  </select>
</label>

<style>
  .sides {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 0.75rem;
  }
  section {
    min-width: 0;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 0.5rem;
    margin-bottom: 0.3rem;
  }
  .list {
    border: 1px solid var(--line);
    border-radius: 4px;
    height: min(22rem, 42vh);
    overflow-y: scroll;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .line {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 4rem 7.5rem;
    gap: 0.5rem;
    padding: 0.15rem 0.5rem;
    width: 100%;
    box-sizing: border-box;
  }
  .cols {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--popup-bg);
    border-bottom: 1px solid var(--line);
    font-weight: 700;
  }
  button.line {
    border: none;
    border-radius: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  button.line:hover {
    background: var(--hover-bg);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .mon {
    display: inline-block;
    width: 2.2em;
    opacity: 0.8;
  }
  .head {
    font-weight: 700;
    padding: 0.3rem 0.5rem 0.1rem;
  }
  .none {
    margin: 0;
    padding: 0.5rem;
    opacity: 0.8;
  }
  .sort {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
  }
</style>
