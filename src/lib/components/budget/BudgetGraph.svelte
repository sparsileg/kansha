<script lang="ts">
  // A budget's Graph View (BUD-060): one bar per row for the period
  // chosen. Every figure comes from Rust (`budget_graph`), in whole
  // dollars; this file only lays them out.
  import type { Snippet } from "svelte";
  import { call, commands } from "../../api";
  import { budgetState, type BudgetWin } from "../../state/budget.svelte";
  import { statusState } from "../../state/status.svelte";
  import { isZeroMoney, parseMoney, formatMoneyWhole } from "../../format/money";
  import type { GraphAt, GraphPeriod, GraphRow, GraphView, Standing } from "../../types/bindings";
  import BudgetBar from "./BudgetBar.svelte";
  import BudgetSummary from "./BudgetSummary.svelte";

  let {
    w,
    ensureYear,
    drill,
    viewPick,
    menu,
  }: {
    w: BudgetWin;
    /** Whether `year` is held, after asking to create it (BUD-050). */
    ensureYear: (year: number, held: number[], to?: { at: GraphAt | null }) => Promise<boolean>;
    drill: (r: GraphRow, from: string, to: string) => void;
    viewPick: Snippet;
    menu: Snippet;
  } = $props();

  const PERIODS: [GraphPeriod, string][] = [
    ["monthly", "Monthly"],
    ["quarterly", "Quarterly"],
    ["yearly", "Yearly"],
    ["quarter_to_date", "Quarter to date"],
    ["year_to_date", "Year to date"],
    ["last_3_months", "Last 3 months"],
    ["last_6_months", "Last 6 months"],
  ];

  const STANDING: Record<Standing, string> = {
    left: "left",
    over: "over",
    under: "under",
    to_come: "to come",
    more: "more than budgeted",
    less: "less than budgeted",
  };
  const KEY = { actual: "Actual", left: "Budget left", over: "Over budget", end: "End of budget" };

  let view = $state<GraphView | null>(null);
  let error = $state<string | null>(null);
  let collapsed = $state<Record<string, boolean>>({});

  async function load() {
    try {
      view = await call(commands.budgetGraph(w.budget, w.period, w.at));
      error = null;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }
  $effect(() => {
    void w.period;
    void w.at;
    void budgetState.version;
    void load();
  });

  /** A new period starts on the current one. */
  function pick(p: GraphPeriod) {
    w.at = null;
    w.period = p;
  }
  async function go(at: GraphAt | null) {
    if (!at || !view) return;
    if (await ensureYear(at.year, view.budget.years, { at })) w.at = at;
  }
  /** The other budget of the year this one lacks, else null. */
  const other = $derived(view && view.missing_year !== null ? budgetState.neighbor(w.budget, view.missing_year) : null);
  async function addMissing(year: number) {
    if (view && (await ensureYear(year, view.budget.years, { at: view.at }))) await load();
  }

  // ---- The period's budget (hover makes it an edit box) ----
  let focused = $state<string | null>(null);
  let typed = $state("");

  function onfocus(key: string, r: GraphRow) {
    focused = key;
    typed = r.entered.replace(/\.00$/, "");
  }
  async function commit(key: string, r: GraphRow) {
    if (focused !== key || r.category === null || !view) return;
    focused = null;
    const amount = typed.trim() === "" ? "0.00" : parseMoney(typed);
    if (amount === null) {
      statusState.show(`“${typed}” is not an amount.`, "alert");
      return;
    }
    if (amount === r.entered) return;
    try {
      await call(commands.budgetSetPeriod(w.budget, r.category, w.period, view.at, amount));
      await load();
    } catch (e) {
      statusState.show(e instanceof Error ? e.message : String(e), "alert");
    }
  }
  function onkey(e: KeyboardEvent) {
    const el = e.currentTarget as HTMLInputElement;
    if (e.key === "Enter") el.blur();
    else if (e.key === "Escape") {
      focused = null;
      el.blur();
    }
  }

  /** Spent past the budget; more income than budgeted is not. */
  const isOver = (r: GraphRow) => r.standing === "over" || r.standing === "under";

  interface Shown {
    row: GraphRow;
    kind: "group" | "row" | "other" | "child" | "total";
    key: string;
  }
  const rows = $derived.by<Shown[]>(() => {
    if (!view) return [];
    const out: Shown[] = [];
    for (const g of view.groups) {
      out.push({ row: g.total, kind: "group", key: g.kind });
      if (collapsed[g.kind]) continue;
      for (const r of g.rows) out.push({ row: r, kind: "row", key: `c${r.category}` });
      if (g.other) {
        const k = `other-${g.kind}`;
        out.push({ row: g.other, kind: "other", key: k });
        // Everything Else starts closed; ▸ lists its categories.
        if (collapsed[k] === false) {
          for (const c of g.other.children) out.push({ row: c, kind: "child", key: `x${c.category}` });
        }
      }
    }
    out.push({ row: view.total, kind: "total", key: "total" });
    return out;
  });
</script>

<div class="controls">
  {@render viewPick()}
  <label
    >Period
    <select value={w.period} onchange={(e) => pick(e.currentTarget.value as GraphPeriod)}>
      {#each PERIODS as [v, label] (v)}<option value={v}>{label}</option>{/each}
    </select>
  </label>
  {#if view?.at}
    <span class="nav">
      <button type="button" aria-label="Previous period" disabled={!view.prev} onclick={() => void go(view!.prev)}>◀</button>
      <strong data-widest={view.period === "monthly" ? "September 0000" : null}>{view.title}</strong>
      <button type="button" aria-label="Next period" disabled={!view.next} onclick={() => void go(view!.next)}>▶</button>
    </span>
  {/if}
  {@render menu()}
</div>

{#if error}<p class="err" role="alert">⚠ {error}</p>{/if}
{#if view}
  {#if view.missing_year !== null}
    <p class="note">
      ⚠ No budget for {view.missing_year}: budgets are 0.
      <button type="button" onclick={() => void addMissing(view!.missing_year!)}
        >{other ? `Open “${other.name}”` : `Create ${view.missing_year}…`}</button
      >
    </p>
  {/if}

  <BudgetSummary summary={view.summary} />

  <ul class="key" aria-label="Key to the bars">
    {#each Object.entries(KEY) as [k, label] (k)}<li><i class={k}></i>{label}</li>{/each}
  </ul>
  <div class="graph-wrap">
    <table class="graph">
      <thead>
        <tr>
          <th class="label">Category</th>
          <th class="num actual">Actual</th>
          <th class="barcol" aria-label="Actual against budget"></th>
          <th class="num standing">Balance</th>
          <th class="num">Budget</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as s (s.key)}
          {@const r = s.row}
          <tr class={s.kind}>
            <th scope="row" class="label">
              {#if s.kind === "group"}
                <button type="button" class="fold" aria-expanded={!collapsed[s.key]} onclick={() => (collapsed[s.key] = !collapsed[s.key])}>
                  {collapsed[s.key] ? "▶" : "▼"}
                </button>
                {r.name.toUpperCase()}
              {:else if s.kind === "other"}
                <button
                  type="button"
                  class="fold"
                  aria-expanded={collapsed[s.key] === false}
                  onclick={() => (collapsed[s.key] = collapsed[s.key] === false)}
                >
                  {collapsed[s.key] === false ? "▼" : "▶"}
                </button>
                {r.name}
              {:else if s.kind === "total"}
                Total (Income − Expenses)
              {:else}
                <span class="path">{r.prefix}</span><b>{r.name}</b>
              {/if}
            </th>
            <td class="num">
              {#if s.kind === "row" || s.kind === "other" || s.kind === "child"}
                <button type="button" class="fig" title="Show the transactions" onclick={() => drill(r, view!.from, view!.to)}
                  >{formatMoneyWhole(r.figures.actual)}</button>
              {:else}
                {formatMoneyWhole(r.figures.actual)}
              {/if}
            </td>
            <td class="barcol">{#if r.bar}<BudgetBar bar={r.bar} extra={!isOver(r)} none={isZeroMoney(r.entered)} />{/if}</td>
            <td class="num">
              {#if isOver(r)}
                <span class="bad">⚠ {formatMoneyWhole(r.amount)} {STANDING[r.standing]}</span>
              {:else}
                {formatMoneyWhole(r.amount)} {STANDING[r.standing]}
              {/if}
            </td>
            <td class="num">
              {#if s.kind === "row" && view.editable}
                <input
                  class="cell"
                  inputmode="decimal"
                  aria-label="{r.prefix}{r.name} budget for the period"
                  value={focused === s.key ? typed : formatMoneyWhole(r.figures.budget)}
                  oninput={(e) => (typed = e.currentTarget.value)}
                  onfocus={() => onfocus(s.key, r)}
                  onblur={() => void commit(s.key, r)}
                  onkeydown={onkey}
                />
              {:else if s.kind !== "other" && s.kind !== "child"}
                {formatMoneyWhole(r.figures.budget)}
              {/if}
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

<style>
  .controls {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.25rem;
    align-items: center;
  }
  .controls label,
  .nav {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
  }
  /* As wide as the longest month, so ▶ stays put from month to month. */
  .nav strong {
    display: inline-grid;
    text-align: center;
    font-variant-numeric: tabular-nums;
  }
  .nav strong::after {
    content: attr(data-widest);
    height: 0;
    overflow: hidden;
    visibility: hidden;
  }
  .err,
  .bad {
    color: var(--bad);
    font-weight: 700;
  }
  .err,
  .note {
    margin: 0;
  }
  .key {
    display: flex;
    flex-wrap: wrap;
    gap: 0.2rem 1.25rem;
    margin: 0;
    padding: 0;
    list-style: none;
    font-size: var(--fs-register);
  }
  .key li {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
  }
  /* The parts as BudgetBar draws them. */
  .key i {
    box-sizing: border-box;
    width: 2em;
    height: 1.1em;
  }
  .key .actual {
    background: var(--good);
  }
  .key .left {
    border: 1px solid var(--good);
    background: color-mix(in srgb, var(--good) 18%, var(--bg));
  }
  .key .over {
    border: 1px solid var(--bad);
    background: repeating-linear-gradient(135deg, var(--bad) 0 4px, var(--bg) 4px 8px);
  }
  .key .end {
    width: 3px;
    background: var(--fg);
  }
  .graph-wrap {
    flex: 1;
    min-height: 0;
    overflow: auto;
    /* A month with fewer rows keeps the scrollbar's room. */
    scrollbar-gutter: stable;
    container-type: inline-size;
  }
  /* Fixed widths, so the columns stay put from period to period
     whatever the amounts; the bar takes the rest. */
  .graph {
    table-layout: fixed;
    width: 100%;
    min-width: 58em;
    border-collapse: collapse;
    font-size: var(--fs-register);
  }
  .graph th,
  .graph td {
    padding: 0.15rem 0.45rem;
    white-space: nowrap;
  }
  thead th {
    position: sticky;
    top: 0;
    background: var(--bg);
    border-bottom: 1px solid var(--line);
    z-index: 2;
  }
  tbody tr:nth-child(even) {
    background: var(--row-alt);
  }
  /* The row under the mouse, as in the Annual View. */
  tbody tr:hover > * {
    background-image: linear-gradient(var(--hover-bg), var(--hover-bg));
    box-shadow:
      inset 0 1px var(--fg),
      inset 0 -1px var(--fg);
  }
  tbody .label {
    font-weight: normal;
  }
  .graph .label {
    width: max(17em, 24cqw);
    text-align: left;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .num {
    width: 8em;
    text-align: right;
  }
  .num.actual {
    width: 6em;
  }
  .num.standing {
    width: 15em;
  }
  .group th,
  .group td,
  .total th,
  .total td {
    font-weight: 700;
  }
  tbody tr.group:not(:first-child) th,
  tbody tr.group:not(:first-child) td {
    border-top: 1px solid var(--line);
  }
  .total th,
  .total td {
    border-top: 2px solid var(--line);
  }
  .row .label,
  .other .label {
    padding-left: 1.6rem;
  }
  .child .label {
    padding-left: 3rem;
  }
  .path {
    opacity: 0.85;
  }
  .fold,
  .fig {
    border: none;
    background: none;
    padding: 0 0.2rem;
    cursor: pointer;
    font: inherit;
    color: inherit;
  }
  .fig {
    padding: 0;
    text-decoration: underline dotted;
  }
  .fig:hover {
    text-decoration: underline;
  }
  .cell {
    width: 6em;
    text-align: right;
    font: inherit;
    color: inherit;
    border: 1px solid transparent;
    background: transparent;
    padding: 0 0.15rem;
  }
  .cell:hover,
  .cell:focus {
    border-color: var(--line);
    background: var(--bg);
  }
</style>
