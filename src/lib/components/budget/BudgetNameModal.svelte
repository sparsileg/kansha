<script lang="ts">
  // A budget's name (BUD-020, BUD-040): Create Budget…, Copy this
  // budget…, Edit budget name…. A refused name keeps the dialog open
  // with the reason. Create also asks the budget's year and where its
  // amounts come from: the average, a year's actuals, or those with the
  // steady categories averaged.
  import { call, commands } from "../../api";
  import { budgetState } from "../../state/budget.svelte";
  import { listsState } from "../../state/lists.svelte";
  import type { BlendSplit, BudgetStart, CategoryId } from "../../types/bindings";
  import Modal from "../Modal.svelte";

  const naming = budgetState.naming!;
  const TITLES = { create: "Create budget", copy: "Copy this budget", rename: "Edit budget name" };

  let name = $state(naming.name);
  let error = $state<string | null>(null);
  let saving = $state(false);

  // ---- Create Budget… (BUD-020) ----
  const thisYear = Number(listsState.today.slice(0, 4));
  let year = $state(thisYear);
  let start = $state<BudgetStart["kind"]>("average");
  /** The years with actuals, latest first. */
  let years = $state<number[]>([]);
  /** The year picked by hand; until then, the latest before the
   * budget's own. */
  let picked = $state<number | null>(null);
  const source = $derived(picked ?? years.find((y) => y < year) ?? years[0] ?? null);
  const copying = $derived(start !== "average" && source !== null);
  const from = $derived<BudgetStart>(
    start === "average" || source === null ? { kind: "average" } : { kind: start, year: source },
  );

  /** The categories a blend of the year averages, and those it keeps. */
  let split = $state<BlendSplit | null>(null);
  $effect(() => {
    split = null;
    if (from.kind !== "blend") return;
    let stale = false;
    call(commands.budgetBlend(from.year)).then(
      (s) => {
        if (!stale) split = s;
      },
      (err) => {
        if (!stale) error = err instanceof Error ? err.message : String(err);
      },
    );
    return () => (stale = true);
  });
  const names = (ids: CategoryId[]) => ids.map((c) => listsState.categoryPath(c)).sort((a, b) => a.localeCompare(b));

  $effect(() => {
    if (naming.mode !== "create") return;
    call(commands.budgetActualYears()).then(
      (list) => (years = list),
      (err) => (error = err instanceof Error ? err.message : String(err)),
    );
  });

  const close = () => (budgetState.naming = null);

  async function save(e: Event) {
    e.preventDefault();
    if (!name.trim() || saving) return;
    saving = true;
    error = null;
    try {
      if (naming.mode === "rename" && naming.id !== null) {
        await call(commands.budgetRename(naming.id, name));
        await budgetState.refresh();
      } else {
        const made =
          naming.mode === "copy" && naming.id !== null
            ? await call(commands.budgetCopy(naming.id, name))
            : await call(commands.budgetCreate(name, year, from));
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

<Modal help="budgets/create-a-budget" title={TITLES[naming.mode]} onclose={close}>
  <form onsubmit={save}>
    <label class="name">
      <span>Name</span>
      <input type="text" bind:value={name} maxlength="60" />
    </label>
    {#if naming.mode === "create"}
      <label class="name">
        <span>Budget for</span>
        <select bind:value={year}>
          {#each [thisYear, thisYear + 1, thisYear + 2] as y (y)}<option value={y}>{y}</option>{/each}
        </select>
      </label>
      <fieldset>
        <legend>Start from</legend>
        <label class="pick">
          <input type="radio" name="start" value="average" bind:group={start} />
          Average of the last 12 months
        </label>
        <label class="pick">
          <input type="radio" name="start" value="actuals" bind:group={start} disabled={!years.length} />
          A year's actuals
        </label>
        <label class="pick">
          <input type="radio" name="start" value="blend" bind:group={start} disabled={!years.length} />
          A year's actuals, steady categories averaged
        </label>
        <label class="pick year">
          <span>Year to copy</span>
          <select disabled={!copying} value={source} onchange={(e) => (picked = Number(e.currentTarget.value))}>
            {#each years as y (y)}<option value={y}>{y}</option>{/each}
          </select>
        </label>
      </fieldset>
      <p class="note">
        {#if !copying}
          Every month's budget is the category's average over the last 12 whole months.
        {:else if start === "blend"}
          A category that runs about the same from month to month gets its {source} average in every month. One with
          spikes or gaps keeps what {source} had in each month.
          {#if source === thisYear}{source} isn't over: averages use its finished months, and the other categories'
            unfinished months copy only what is entered so far.{/if}
        {:else}
          Each month's budget is what {source} had in that month, with the categories used in {source}.
          {#if source === thisYear}{source} isn't over: its unfinished months copy only what is entered so far.{/if}
        {/if}
      </p>
      {#if split}
        {#each [{ label: "Averaged", ids: split.averaged }, { label: "Kept month by month", ids: split.kept }] as part (part.label)}
          <details>
            <summary>{part.label}: {part.ids.length}</summary>
            <ul>
              {#each names(part.ids) as n (n)}<li>{n}</li>{/each}
            </ul>
          </details>
        {/each}
      {/if}
    {/if}
    {#if error}<p class="err" role="alert">⚠ {error}</p>{/if}
    <div class="buttons">
      <span class="grow"></span>
      <button type="button" onclick={close}>Cancel</button>
      <button type="submit" disabled={!name.trim() || saving}>OK</button>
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
  fieldset {
    border: 1px solid var(--line);
    border-radius: 4px;
    display: grid;
    gap: 0.4rem;
    margin: 0;
  }
  .pick {
    display: flex;
    gap: 0.4rem;
    align-items: center;
  }
  .year {
    margin-left: 1.6rem;
  }
  details ul {
    margin: 0.2rem 0 0;
    max-height: 9rem;
    overflow-y: auto;
  }
  .note {
    margin: 0;
    max-width: 30rem;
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
