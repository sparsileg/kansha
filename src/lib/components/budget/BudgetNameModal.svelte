<script lang="ts">
  // A budget's name (BUD-020, BUD-040): Create Budget…, Copy this
  // budget…, Edit budget name…, and a separate budget for a new year
  // (BUD-050). A refused name keeps the dialog open
  // with the reason. Create also asks the budget's year, the 12 months
  // its amounts come from, and which categories are budgeted month by
  // month instead of averaged.
  import { call, commands } from "../../api";
  import { budgetState } from "../../state/budget.svelte";
  import { listsState } from "../../state/lists.svelte";
  import { monthLabel } from "../../format/date";
  import type { BudgetChoices, BudgetSource, CategoryId } from "../../types/bindings";
  import Modal from "../Modal.svelte";
  import BudgetSplit from "./BudgetSplit.svelte";

  const naming = budgetState.naming!;
  const to = naming.to;
  const TITLES = {
    create: "Create budget",
    copy: "Copy this budget",
    rename: "Edit budget name",
    year: `Create budget for ${to?.year}`,
  };

  let name = $state(naming.name);
  let error = $state<string | null>(null);
  let saving = $state(false);

  // ---- Create Budget… (BUD-020) ----
  const thisYear = Number(listsState.today.slice(0, 4));
  const offered = [thisYear, thisYear + 1, thisYear + 2];
  let year = $state(thisYear);
  /** The one offered year the name holds, if any. */
  const yearIn = (text: string) => {
    const numbers = text.split(/\D+/);
    const found = offered.filter((y) => numbers.includes(String(y)));
    return found.length === 1 ? found[0] : null;
  };
  let named: number | null = null;
  /** A budget named "2027" is for 2027, unless picked otherwise after. */
  function followName() {
    const y = yearIn(name);
    if (y !== null && y !== named) year = y;
    named = y;
  }
  /** The years to take amounts from, latest first. */
  let years = $state<number[]>([]);
  /** One of them; null is the last 12 whole months. */
  let from = $state<number | null>(null);
  const source = $derived<BudgetSource>(from === null ? { kind: "recent" } : { kind: "year", year: from });

  let choices = $state<BudgetChoices | null>(null);
  /** Categories moved by hand, kept when the months change. */
  let moved = $state<Record<CategoryId, boolean>>({});
  const spikes = $derived(
    (choices?.rows ?? []).filter((r) => moved[r.category] ?? r.spike).map((r) => r.category),
  );
  const fail = (err: unknown) => (error = err instanceof Error ? err.message : String(err));

  $effect(() => {
    if (naming.mode !== "create") return;
    call(commands.budgetSourceYears()).then((list) => (years = list), fail);
  });
  $effect(() => {
    if (naming.mode !== "create") return;
    let stale = false;
    choices = null;
    call(commands.budgetChoices(source)).then(
      (c) => {
        if (!stale) choices = c;
      },
      (err) => {
        if (!stale) fail(err);
      },
    );
    return () => (stale = true);
  });

  /** Create waits for its categories: OK budgets what is shown. */
  const ready = $derived(name.trim() !== "" && (naming.mode !== "create" || choices !== null));

  const close = () => (budgetState.naming = null);

  async function save(e: Event) {
    e.preventDefault();
    if (!ready || saving) return;
    saving = true;
    error = null;
    try {
      if (naming.mode === "rename" && naming.id !== null) {
        await call(commands.budgetRename(naming.id, name));
        await budgetState.refresh();
      } else if (naming.mode === "year" && naming.id !== null && to) {
        const made = await call(commands.budgetCopyToYear(naming.id, name, to.from, to.year));
        await budgetState.refresh();
        budgetState.goOn(to.win, made.id, to.year, to.at);
      } else {
        const made =
          naming.mode === "copy" && naming.id !== null
            ? await call(commands.budgetCopy(naming.id, name))
            : await call(commands.budgetCreate(name, year, source, [...spikes]));
        await budgetState.refresh();
        budgetState.open(made.id, year);
      }
      close();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      saving = false;
    }
  }
</script>

<Modal help={to ? "budgets/another-year" : "budgets/create-a-budget"} title={TITLES[naming.mode]} wide={naming.mode === "create"} onclose={close}>
  <form onsubmit={save}>
    <label class="name">
      <span>Name</span>
      <input type="text" bind:value={name} oninput={followName} maxlength="60" />
    </label>
    {#if to}
      <p class="note">It starts with the categories and {to.from} amounts of “{budgetState.name(naming.id!)}”, which stays as it is.</p>
    {/if}
    {#if naming.mode === "create"}
      <div class="picks">
        <label>
          Budget for
          <select bind:value={year}>
            {#each offered as y (y)}<option value={y}>{y}</option>{/each}
          </select>
        </label>
        <label>
          Amounts from
          <select bind:value={from}>
            <option value={null}>Last 12 whole months</option>
            {#each years as y (y)}<option value={y}>{y}</option>{/each}
          </select>
        </label>
      </div>
      <p class="note">
        A category on the left gets its monthly average in every month. Click one with quarterly or yearly bills to move
        it to the right: each month then gets what it had in that month.
      </p>
      {#if choices}
        <p class="note">
          Averages are of {monthLabel(choices.from)} to {monthLabel(choices.to)}.
          {#if from === thisYear}{from} isn't over: on the right, its unfinished months get only what is entered so far.{/if}
        </p>
        <BudgetSplit rows={choices.rows} bind:moved />
      {/if}
    {/if}
    {#if error}<p class="err" role="alert">⚠ {error}</p>{/if}
    <div class="buttons">
      <span class="grow"></span>
      <button type="button" onclick={close}>Cancel</button>
      <button type="submit" disabled={!ready || saving}>OK</button>
    </div>
  </form>
</Modal>

<style>
  form {
    display: grid;
    gap: 0.6rem;
    min-width: min(24rem, 90vw);
  }
  .name {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }
  .name input {
    flex: 1;
  }
  .picks {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.5rem;
  }
  .picks label {
    display: inline-flex;
    gap: 0.5rem;
    align-items: center;
  }
  .note {
    margin: 0;
    opacity: 0.85;
  }
  .err {
    color: var(--bad);
    font-weight: 700;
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
