<script lang="ts">
  // Insights (INS-010 … INS-030): named tabs of cards, in the sheet's
  // title band. The cards (CARD-010 … CARD-090, `lib/insights/cards.ts`)
  // show net worth and its parts, this month's income and spending, net
  // worth over 1, 2, or 5 years, what is due, what needs attention, this
  // month against a budget, and the user's spending cards.
  // The ☰ on the tab shown acts on it: Customize <name> insight…, New
  // spending card…, Move left/right, Delete <name> insight…. The + after
  // the tabs makes a new one.
  // Every figure comes from Rust.
  import { onMount, type Snippet } from "svelte";
  import { call, commands } from "../lib/api";
  import ContextMenu from "../lib/components/ContextMenu.svelte";
  import GearButton from "../lib/components/GearButton.svelte";
  import MenuButton from "../lib/components/MenuButton.svelte";
  import InsightModal from "../lib/components/InsightModal.svelte";
  import BudgetCardModal from "../lib/components/insights/BudgetCardModal.svelte";
  import BudgetSummary from "../lib/components/budget/BudgetSummary.svelte";
  import CardFilterModal from "../lib/components/insights/CardFilterModal.svelte";
  import SpendingTable from "../lib/components/insights/SpendingTable.svelte";
  import ReportChart from "../lib/components/reports/ReportChart.svelte";
  import { cardsOf, spendingId, type CardId } from "../lib/insights/cards";
  import { displayDate } from "../lib/format/date";
  import { formatMoney, formatMoneyWhole } from "../lib/format/money";
  import { openAccount, openInsight, openInsights } from "../lib/shell/nav";
  import { attentionState } from "../lib/state/attention.svelte";
  import { budgetState } from "../lib/state/budget.svelte";
  import { confirmState } from "../lib/state/confirm.svelte";
  import { dialogState } from "../lib/state/dialogs.svelte";
  import { listsState } from "../lib/state/lists.svelte";
  import { reportState } from "../lib/state/reports.svelte";
  import { statusState } from "../lib/state/status.svelte";
  import { viewState } from "../lib/state/view.svelte";
  import { openPanel } from "../lib/shell/panels";
  import type { AccountId, Attention, BudgetCard, CardData, CardList, CategoryId, Chart, ExpenseCard, Insight, SpendingCard, SpendingCardId, SpendingColumn, SpendingRowsBy, TagId } from "../lib/types/bindings";

  import { bookSettings } from "../lib/state/booksettings.svelte";

  let data = $state<CardData | null>(null);
  let error = $state<string | null>(null);
  let menu = $state<{ x: number; y: number } | null>(null);
  /** The insight being customized, or "new" for Create: its tab shows
   * until Save makes it or Cancel drops it (INS-030). */
  let editing = $state<Insight | "new" | null>(null);

  const insights = $derived(listsState.insights);
  const selected = $derived(insights.find((i) => i.id === viewState.params.insight) ?? insights[0] ?? null);
  const at = $derived(selected === null ? -1 : insights.indexOf(selected));
  const creating = $derived(editing === "new");
  const cards = $derived(creating || selected === null ? [] : cardsOf(selected.cards, listsState.spendingCards));

  // The Net worth over time card's graph, loaded only while it is shown;
  // its years and fit are book settings (CARD-050).
  let trend = $state<Chart | null>(null);
  let trendError = $state<string | null>(null);
  let trendSeq = 0;
  const showsTrend = $derived(cards.some((c) => c.id === "net_worth_trend"));
  const trendYears = $derived(bookSettings.value.trend_years);
  const YEARS = [1, 2, 5];

  $effect(() => {
    if (!showsTrend) return;
    const [years, fit] = [trendYears, bookSettings.value.trend_fitted];
    const mine = ++trendSeq;
    call(commands.netWorthTrend(years, fit))
      .then((c) => {
        if (mine !== trendSeq) return;
        trend = c;
        trendError = null;
      })
      .catch((e) => {
        if (mine === trendSeq) trendError = e instanceof Error ? e.message : String(e);
      });
  });

  // The Needs attention card, loaded only while it is shown, and again
  // after a backup or a check (CARD-030).
  let attn = $state<Attention | null>(null);
  let attnError = $state<string | null>(null);
  let attnSeq = 0;
  let showChecks = $state(false);
  const showsAttention = $derived(cards.some((c) => c.id === "attention"));

  $effect(() => {
    if (!showsAttention) return;
    void attentionState.stamp;
    const mine = ++attnSeq;
    call(commands.attention())
      .then((a) => {
        if (mine !== attnSeq) return;
        attn = a;
        attnError = null;
      })
      .catch((e) => {
        if (mine === attnSeq) attnError = e instanceof Error ? e.message : String(e);
      });
  });

  // The Budget card, loaded only while it is shown, and again when the
  // budgets change; what it shows is a book setting, changed with its
  // list and its gear, Customize (CARD-090).
  let budgetCard = $state<BudgetCard | null>(null);
  let budgetLoaded = $state(false);
  let budgetError = $state<string | null>(null);
  let budgetSeq = 0;
  let customizingBudget = $state(false);
  const BUDGET_LISTS: Record<CardList, { caption: string; none: string }> = {
    over: { caption: "Most over budget", none: "No category is over budget." },
    near: { caption: "Closest to the limit", none: "No spending in the budgeted categories." },
    chosen: { caption: "Chosen categories", none: "None of the chosen categories is in this budget. Choose them with the card’s gear." },
  };
  const showsBudget = $derived(cards.some((c) => c.id === "budget"));

  $effect(() => {
    if (!showsBudget) return;
    void budgetState.list;
    void budgetState.version;
    const mine = ++budgetSeq;
    call(commands.budgetCard($state.snapshot(bookSettings.value.budget_card)))
      .then((b) => {
        if (mine !== budgetSeq) return;
        budgetCard = b;
        budgetLoaded = true;
        budgetError = null;
      })
      .catch((e) => {
        if (mine === budgetSeq) budgetError = e instanceof Error ? e.message : String(e);
      });
  });

  // Spending cards, each loaded only while it is shown, and again when the
  // cards are reloaded after a change (CARD-060). A card's gear
  // opens Customize (name, accounts, categories, tags, columns, and
  // Delete card…).
  let spent = $state<Record<SpendingCardId, ExpenseCard>>({});
  let spentError = $state<Record<SpendingCardId, string>>({});
  const spentSeq: Record<SpendingCardId, number> = {};
  let customizing = $state<SpendingCard | null>(null);
  /** New spending card… is open: nothing exists until OK. */
  let making = $state(false);
  const shownSpending = $derived(
    cards.flatMap((c) => listsState.spendingCards.filter((s) => s.id === c.spending)),
  );

  $effect(() => {
    for (const s of shownSpending) {
      const mine = (spentSeq[s.id] = (spentSeq[s.id] ?? 0) + 1);
      call(commands.spendingCardData(s.id))
        .then((c) => {
          if (mine !== spentSeq[s.id]) return;
          spent[s.id] = c;
          delete spentError[s.id];
        })
        .catch((e) => {
          if (mine === spentSeq[s.id]) spentError[s.id] = e instanceof Error ? e.message : String(e);
        });
    }
  });

  // Only these columns include scheduled transactions.
  const showsScheduled = (id: SpendingCardId) =>
    listsState.spendingCards.find((s) => s.id === id)?.columns.some((c) => c === "year" || c === "month" || c === "monthly_avg") ?? false;

  async function saveCard(name: string, accounts: AccountId[], categories: CategoryId[], tags: TagId[], columns: SpendingColumn[], rowsBy: SpendingRowsBy) {
    if (customizing === null) return;
    await call(commands.spendingCardUpdate(customizing.id, name, accounts, categories, tags, columns, rowsBy));
    await listsState.loadInsights();
    customizing = null;
  }

  async function makeCard(name: string, accounts: AccountId[], categories: CategoryId[], tags: TagId[], columns: SpendingColumn[], rowsBy: SpendingRowsBy) {
    if (selected === null) return;
    await call(commands.spendingCardCreate(name, accounts, categories, tags, columns, rowsBy, selected.id));
    await listsState.loadInsights();
    making = false;
  }

  /** From Customize, which stays open unless the card goes. */
  async function deleteCard(card: SpendingCard) {
    const on = insights.filter((i) => i.cards.includes(spendingId(card.id))).map((i) => `“${i.name}”`);
    const where = on.length === 0 ? "It is on no insight." : `It will be taken off ${on.length === 1 ? "the insight" : "the insights"} ${on.join(", ")}.`;
    if (!(await confirmState.askDelete(`Delete the spending card “${card.name}”? ${where}`))) return;
    await call(commands.spendingCardDelete(card.id));
    customizing = null;
    await listsState.loadInsights();
  }

  function showIntegrity() {
    dialogState.integrityReport = null;
    dialogState.integrity = true;
  }

  const heading = (id: string, label: string, d: CardData) =>
    id === "upcoming"
      ? `Due in the next ${d.upcoming_days} days`
      : id === "net_worth_trend"
        ? `Net worth, last ${trendYears === 1 ? "12 months" : `${trendYears} years`}`
        : label;

  function openMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = menu ? null : { x: r.left, y: r.bottom };
  }

  async function save(name: string, ids: string[]) {
    if (editing === "new") {
      const made = await call(commands.insightCreate(name, ids));
      await listsState.loadInsights();
      editing = null;
      openInsight(made.id);
    } else if (editing !== null) {
      await call(commands.insightUpdate(editing.id, name, ids));
      await listsState.loadInsights();
      editing = null;
    }
  }

  async function move(delta: -1 | 1) {
    if (selected === null) return;
    try {
      listsState.insights = await call(commands.insightMove(selected.id, delta));
    } catch (e) {
      statusState.show(e instanceof Error ? e.message : String(e), "alert");
    }
  }

  async function remove() {
    const target = selected;
    if (target === null) return;
    if (!(await confirmState.askDelete(`Delete the insight “${target.name}”? Its cards stay available to other insights.`))) return;
    try {
      await call(commands.insightDelete(target.id));
      await listsState.loadInsights();
      openInsights();
    } catch (e) {
      statusState.show(e instanceof Error ? e.message : String(e), "alert");
    }
  }

  const menuItems = $derived([
    { label: `Customize ${selected?.name} insight…`, action: () => (editing = selected), disabled: selected === null },
    { label: "New spending card…", action: () => (making = true), disabled: selected === null },
    { label: "Move left", action: () => void move(-1), disabled: at <= 0, divider: true },
    { label: "Move right", action: () => void move(1), disabled: at < 0 || at >= insights.length - 1 },
    { label: `Delete ${selected?.name} insight…`, action: () => void remove(), disabled: insights.length <= 1, divider: true },
  ]);

  onMount(async () => {
    try {
      // Days ahead for upcoming scheduled items (CARD-020).
      data = await call(commands.cardData(bookSettings.value.upcoming_days));
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  });

  function openReport(kind: "net_worth" | "income_expense") {
    void reportState.open(kind);
  }

  const payeeName = (id: number | null) => (id === null ? "" : (listsState.payee(id)?.name ?? ""));
  const accountName = (id: number) => listsState.account(id)?.name ?? `#${id}`;

  /** Each card's contents, by card ID (see `cards.ts`). */
  const bodies: Record<CardId, Snippet<[CardData]>> = {
    net_worth: netWorth,
    this_month: thisMonth,
    net_worth_trend: trendChart,
    upcoming,
    attention,
    budget: budgetBody,
  };
</script>

<section class="dash view-sheet" data-tour="insights" aria-labelledby="dash-title">
  <header class="view-title">
    <h1 id="dash-title">Insights</h1>
    <div class="tabs">
      <div class="list" role="tablist" aria-labelledby="dash-title">
        {#each insights as i (i.id)}
          {@const on = !creating && i.id === selected?.id}
          <span class="tab" role="presentation">
            <button type="button" role="tab" aria-selected={on} data-name={i.name} onclick={() => openInsight(i.id)}>{i.name}</button>
            {#if on}<span class="tab-menu"><MenuButton small label="{i.name} insight options" onclick={openMenu} /></span>{/if}
          </span>
        {/each}
        {#if creating}<button type="button" role="tab" aria-selected="true">New insight</button>{/if}
      </div>
      <button type="button" class="new" aria-label="Create new insight" title="Create new insight" onclick={() => (editing = "new")}>+</button>
    </div>
  </header>
  {#if menu}
    <ContextMenu x={menu.x} y={menu.y} onclose={() => (menu = null)} items={menuItems} />
  {/if}
  {#if editing === "new"}
    <InsightModal title="New insight" name="" cards={[]} onsave={save} onclose={() => (editing = null)} />
  {:else if editing !== null}
    <InsightModal title="Customize insight" name={editing.name} cards={editing.cards} onsave={save} onclose={() => (editing = null)} />
  {/if}
  {#if customizingBudget && budgetCard}
    <BudgetCardModal budget={budgetCard.budget} onclose={() => (customizingBudget = false)} />
  {/if}
  {#if making}
    <CardFilterModal
      title="New spending card"
      name=""
      accounts={null}
      categories={[]}
      tags={[]}
      columns={["year", "month", "monthly_avg"]}
      onsave={makeCard}
      onclose={() => (making = false)}
    />
  {/if}
  {#if customizing}
    {@const card = customizing}
    <CardFilterModal
      title="Customize spending card"
      name={customizing.name}
      accounts={customizing.accounts}
      categories={customizing.categories}
      tags={customizing.tags}
      columns={customizing.columns}
      rowsBy={customizing.rows_by}
      onsave={saveCard}
      ondelete={() => deleteCard(card)}
      onclose={() => (customizing = null)}
    />
  {/if}
  <div class="view-body">
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    {#if data}
      {@const d = data}
      <div class="cards">
        {#each cards as c (c.id)}
          <article class="card sheet" class:wide={c.wide} class:double={c.double} data-card={c.id} aria-labelledby={`card-${c.id}`}>
            <header>
              <h2>
                <span id={`card-${c.id}`}>{heading(c.id, c.label, d)}</span>{#if c.spending !== undefined && showsScheduled(c.spending)}<span class="note"
                    >{" "}– Includes past and scheduled transactions</span
                  >{/if}
              </h2>
              {#if c.id === "net_worth_trend"}{@render trendControls()}{/if}
              {#if c.id === "budget" && budgetCard}{@render budgetControls(budgetCard)}{/if}
              {#if c.spending !== undefined}
                {@const card = listsState.spendingCards.find((s) => s.id === c.spending)}
                {#if card}<GearButton label={`Customize ${card.name}`} onclick={() => (customizing = card)} />{/if}
              {/if}
            </header>
            <div class="body">
              {#if c.spending !== undefined}{@render spendingCard(c.spending)}{:else}{@render bodies[c.id as CardId](d)}{/if}
            </div>
          </article>
        {/each}
      </div>
      {#if cards.length === 0}<p class="sub">No cards on this insight. To add some, choose Customize from the ☰ on its tab.</p>{/if}
    {:else if !error}
      <p class="sub">Loading…</p>
    {/if}
  </div>
</section>

{#snippet netWorth(d: CardData)}
  <p class="big">{formatMoney(d.net_worth)}</p>
  <!-- Each group at December 31 of the last two years, and today. -->
  <table class="groups">
    <thead>
      <tr>
        <th>Group</th>
        {#each d.years as y, i (y)}<th class="num" title={i < d.years.length - 1 ? `December 31, ${y}` : "Today"}>{y}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each d.groups as g (g.group)}
        <tr><td>{g.label}</td>{#each g.balances as v, i (i)}<td class="num">{formatMoney(v)}</td>{/each}</tr>
      {/each}
    </tbody>
    <tfoot>
      <tr class="net"><td>Net worth</td>{#each d.net_worths as v, i (i)}<td class="num">{formatMoney(v)}</td>{/each}</tr>
    </tfoot>
  </table>
  <button type="button" class="link" onclick={() => openReport("net_worth")}>Net Worth report</button>
{/snippet}

{#snippet thisMonth(d: CardData)}
  <p class="sub">{displayDate(d.month_from)} to {displayDate(d.today)}</p>
  <table>
    <tbody>
      <tr><td>Income</td><td class="num">{formatMoney(d.income)}</td></tr>
      <tr><td>Spending</td><td class="num">{formatMoney(d.expenses)}</td></tr>
      <tr class="net"><td>Net</td><td class="num">{formatMoney(d.net)}</td></tr>
    </tbody>
  </table>
  <button type="button" class="link" onclick={() => openReport("income_expense")}>Income/Expense report</button>
{/snippet}

{#snippet trendControls()}
  <select
    aria-label="Years"
    value={trendYears}
    onchange={(e) => void bookSettings.update({ trend_years: Number(e.currentTarget.value) })}
  >
    {#each YEARS as y (y)}<option value={y}>{y === 1 ? "1 year" : `${y} years`}</option>{/each}
  </select>
  <label class="fit">
    <input
      type="checkbox"
      checked={bookSettings.value.trend_fitted}
      onchange={(e) => void bookSettings.update({ trend_fitted: e.currentTarget.checked })}
    /> Fit graph to data
  </label>
{/snippet}

{#snippet trendChart(_: CardData)}
  {#if trendError}
    <p class="err" role="alert">{trendError}</p>
  {:else if trend}
    <ReportChart chart={trend} height={200} />
  {:else}
    <p class="sub">Loading…</p>
  {/if}
{/snippet}

{#snippet budgetControls(b: BudgetCard)}
  <select
    aria-label="Budget"
    value={b.budget}
    onchange={(e) => void bookSettings.update({ budget_card: { ...bookSettings.value.budget_card, budget: Number(e.currentTarget.value) } })}
  >
    {#each budgetState.list as x (x.id)}<option value={x.id}>{x.name}</option>{/each}
  </select>
  <GearButton label="Customize budget card" onclick={() => (customizingBudget = true)} />
{/snippet}

{#snippet budgetBody(_: CardData)}
  {#if budgetError}
    <p class="err" role="alert">{budgetError}</p>
  {:else if budgetCard}
    {@const b = budgetCard}
    <!-- The link covers the card: a click anywhere opens the budget. -->
    <div class="budget-card">
      {#if !b.held}
        <p class="sub">This budget has no amounts.</p>
      {:else}
        {@const spent = b.percent === null ? "Nothing budgeted" : `${b.percent}% spent`}
        <BudgetSummary summary={b.summary} />
        {#if b.pace.kind === "coming"}
          <p>Starts {displayDate(b.pace.starts)}</p>
        {:else if b.pace.kind === "past"}
          <p>{spent}</p>
        {:else}
          <p>{spent}, day {b.pace.day} of {b.pace.days}</p>
        {/if}
        {@const list = bookSettings.value.budget_card.list}
        {#if b.rows.length}
          <table>
            <caption>{BUDGET_LISTS[list].caption}</caption>
            <tbody>
              {#each b.rows as r (r.category)}
                <tr>
                  <td>{r.prefix}{r.name}</td>
                  {#if list !== "over"}<td class="num">{r.percent === null ? "" : `${r.percent}%`}</td>{/if}
                  <td class="num">${formatMoneyWhole(r.amount)} {r.over ? "over" : "left"}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {:else}
          <p class="sub">{BUDGET_LISTS[list].none}</p>
        {/if}
      {/if}
      <button type="button" class="link cover" onclick={() => budgetState.open(b.budget, b.year)}>Open budget</button>
    </div>
  {:else if budgetLoaded}
    <p class="sub">No budgets. Create one with Budget ▸ Create Budget….</p>
  {:else}
    <p class="sub">Loading…</p>
  {/if}
{/snippet}

{#snippet upcoming(d: CardData)}
  {#if d.upcoming.length}
    <table>
      <tbody>
        {#each d.upcoming as o (`${o.schedule}-${o.nominal}`)}
          <tr>
            <td>{displayDate(o.date)}</td>
            <td>{#if o.overdue}<strong>Overdue</strong>{/if}</td>
            <td>{payeeName(o.payee)}</td>
            <td>{accountName(o.account)}</td>
            <td class="num">{formatMoney(o.amount)}{o.estimated ? " (est.)" : ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  {:else}
    <p class="sub">Nothing due.</p>
  {/if}
  <button type="button" class="link" onclick={() => openPanel("scheduled")}>Reminders</button>
{/snippet}

{#snippet attention(_: CardData)}
  {#if attnError}
    <p class="err" role="alert">{attnError}</p>
  {:else if attn}
    <!-- Only problems are listed, each with what to do; ⚠ and words, not
         color alone. -->
    {#if attn.notices.length === 0}
      <p class="verdict"><span aria-hidden="true">✓</span> As of {attn.as_of}: No problems found. {attn.checks.length} checks passed.</p>
    {:else}
      <p class="verdict">
        <span aria-hidden="true">⚠</span>
        As of {attn.as_of}:
        {attn.notices.length}
        {attn.notices.length === 1 ? "problem" : "problems"} found
      </p>
      <ul class="notices">
        {#each attn.notices as n, i (i)}
          <li data-notice={n.kind}>
            {n.message}{#if n.items.length}:
              {#each n.items as f, j (j)}{#if j > 0}{", "}{/if}{#if f.account !== null}<button type="button" class="link" onclick={() => openAccount(f.account!)}
                    >{f.message}</button
                  >{:else}{f.message}{/if}{/each}{#if n.more > 0}, and {n.more} more{/if}{/if}.
            {n.remedy}
            {#if n.kind === "integrity"}
              <button type="button" class="link" onclick={showIntegrity}>Show details</button>
            {:else if n.kind === "backup_folder"}
              <button type="button" class="link" onclick={() => (dialogState.settings = true)}>Settings</button>
            {:else if n.kind === "overdue"}
              <button type="button" class="link" onclick={() => openPanel("scheduled")}>Reminders</button>
            {/if}
          </li>
        {/each}
      </ul>
    {/if}
    <button type="button" class="link" aria-expanded={showChecks} onclick={() => (showChecks = !showChecks)}>
      {showChecks ? "Hide checks" : "Show checks"}
    </button>
    {#if showChecks}
      <ul class="checks">
        {#each attn.checks as c (c.kind)}
          <li data-check={c.kind}>
            <span aria-hidden="true">{c.ok ? "✓" : "⚠"}</span>
            <span>{c.label}: {c.ok ? "OK" : "Problem"}{c.detail ? ` (${c.detail})` : ""}</span>
          </li>
        {/each}
      </ul>
    {/if}
  {:else}
    <p class="sub">Loading…</p>
  {/if}
{/snippet}

{#snippet spendingCard(id: SpendingCardId)}
  {@const auto = spent[id]}
  {#if spentError[id]}
    <p class="err" role="alert">{spentError[id]}</p>
  {:else if auto}
    {#if auto.rows.length === 0 && auto.chosen === 0}
      <p class="sub">Choose accounts, and categories or tags, with the card’s gear.</p>
    {:else if auto.rows.length === 0}
      <p class="sub">No spending in the columns shown for what is chosen.</p>
    {:else}
      <SpendingTable card={auto} rows={bookSettings.value.spending_rows} />
    {/if}
  {:else}
    <p class="sub">Loading…</p>
  {/if}
{/snippet}

<style>
  .budget-card {
    position: relative;
    display: grid;
    gap: 0.5rem;
    justify-items: start;
  }
  .budget-card > :global(.summary),
  .budget-card table {
    width: 100%;
    box-sizing: border-box;
  }
  .budget-card p {
    margin: 0;
  }
  .budget-card caption {
    text-align: left;
    font-weight: 600;
  }
  .cover::after {
    content: "";
    position: absolute;
    inset: 0;
    cursor: pointer;
  }
  /* After a spending card's name: lighter, so the name stands out. */
  .note {
    font-weight: 400;
    opacity: 0.8;
  }
  /* The tabs share the title band with the heading. */
  section.view-sheet > header.view-title > h1 {
    flex: none;
  }
  .tabs {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    min-width: 0;
  }
  .tabs .list {
    display: contents;
  }
  .tab {
    position: relative;
    display: inline-flex;
  }
  /* Every tab keeps room for the ☰ and for its name in bold, so no name
     moves when another tab is shown. */
  .tab [role="tab"] {
    display: inline-grid;
    justify-items: start;
    padding-right: 1.9rem;
  }
  .tab [role="tab"]::after {
    content: attr(data-name);
    height: 0;
    overflow: hidden;
    visibility: hidden;
    font-weight: 700;
  }
  .tab-menu {
    position: absolute;
    right: 0.35rem;
    top: 50%;
    transform: translateY(-50%);
    display: inline-flex;
    color: var(--fg);
  }
  .new {
    font: inherit;
    font-weight: 700;
    color: inherit;
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 0.15rem 0.6rem;
    cursor: pointer;
  }
  .new:hover {
    border-color: var(--line-soft);
  }
  [role="tab"] {
    font: inherit;
    color: inherit;
    background: none;
    border: 1px solid transparent;
    border-radius: 4px;
    padding: 0.15rem 0.6rem;
    cursor: pointer;
  }
  [role="tab"]:hover {
    border-color: var(--line-soft);
  }
  /* The shown tab: the sheet's own background, an outline, and bold
     text, so it does not rest on color alone. */
  [role="tab"][aria-selected="true"] {
    background: var(--row-bg);
    color: var(--fg);
    border-color: var(--line);
    font-weight: 700;
  }
  /* Cards (base.css) inside the insight's sheet. */
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
    gap: 0.75rem;
    container-type: inline-size;
  }
  .card.wide {
    grid-column: 1 / -1;
  }
  /* Two columns only when the grid has two (16rem each plus the gap). */
  @container (min-width: 32.75rem) {
    .card.double {
      grid-column: span 2;
    }
  }
  .fit {
    display: inline-flex;
    gap: 0.3rem;
    align-items: center;
    white-space: nowrap;
  }
  .big {
    font-size: var(--fs-title);
    font-weight: 700;
    margin: 0 0 0.3rem;
    font-variant-numeric: tabular-nums;
  }
  table {
    border-collapse: collapse;
    width: 100%;
  }
  td {
    padding: 0.1rem 0.3rem;
  }
  /* The Net worth card's year columns, headed like a spending card's. */
  .groups th {
    padding: 0.1rem 0.3rem;
    font-weight: 400;
    text-align: left;
    border-bottom: 1px solid var(--line);
  }
  .groups th.num {
    text-align: right;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .net td {
    border-top: 1px solid var(--line);
    font-weight: 700;
  }
  .sub {
    opacity: 0.8;
    margin: 0 0 0.3rem;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    margin-top: 0.4rem;
    font: inherit;
    color: inherit;
    text-decoration: underline;
    cursor: pointer;
    text-align: left;
  }
  .verdict {
    margin: 0 0 0.3rem;
  }
  .notices {
    margin: 0 0 0.3rem;
    padding-left: 1.2em;
    display: grid;
    gap: 0.3rem;
  }
  .checks {
    list-style: none;
    margin: 0.3rem 0 0;
    padding: 0;
    display: grid;
    gap: 0.2rem;
  }
  .checks > li {
    display: grid;
    grid-template-columns: 1em 1fr;
    column-gap: 0.4rem;
  }
  .notices .link {
    margin: 0;
  }
  .err {
    color: var(--bad);
  }
</style>
