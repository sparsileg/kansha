<script lang="ts">
  // Tools > Payees: renaming rules for bank and card download rows (#110). The
  // first rule, oldest first, whose text the bank's name contains (or
  // starts with), case ignored, gives the row's payee as it arrives for
  // review. Rows already waiting are not changed; the category stays
  // blank. Rules are offered in Review Entries after a payee edit, and
  // added, changed and deleted here.
  import { onMount, tick } from "svelte";
  import { call, commands } from "../api";
  import { confirmState } from "../state/confirm.svelte";
  import { listsState } from "../state/lists.svelte";
  import type { PayeeRule, RuleMatch } from "../types/bindings";

  let rules = $state<PayeeRule[]>([]);
  /** The rule being edited (`null` id: a new one), as typed. */
  let draft = $state<{ id: number | null; kind: RuleMatch; pattern: string; payee: string } | null>(null);
  let error = $state<string | null>(null);

  const kinds: { value: RuleMatch; label: string }[] = [
    { value: "contains", label: "contains" },
    { value: "starts_with", label: "starts with" },
  ];

  onMount(() => void load());

  async function load() {
    try {
      rules = await call(commands.payeeRules());
    } catch (err) {
      fail(err);
    }
  }

  function fail(err: unknown) {
    error = err instanceof Error ? err.message : String(err);
  }

  function payeeName(r: PayeeRule): string {
    return listsState.payee(r.payee)?.name ?? "";
  }

  function kindLabel(k: RuleMatch): string {
    return kinds.find((x) => x.value === k)?.label ?? k;
  }

  let root: HTMLElement;

  /** The form comes up with the focus on its text; put away, the focus
   * goes to Add rule. */
  async function focusIn(selector: string): Promise<void> {
    await tick();
    root.querySelector<HTMLElement>(selector)?.focus();
  }

  function cancel() {
    draft = null;
    void focusIn(".add");
  }

  function edit(r: PayeeRule | null) {
    void focusIn("form input");
    error = null;
    draft = r
      ? { id: r.id, kind: r.kind, pattern: r.pattern, payee: payeeName(r) }
      : { id: null, kind: "contains", pattern: "", payee: "" };
  }

  async function save(e: Event) {
    e.preventDefault();
    if (draft === null) return;
    try {
      await call(commands.payeeRuleSave(draft.id, draft.kind, draft.pattern, draft.payee));
      cancel();
      error = null;
      await listsState.loadPayees();
      await load();
    } catch (err) {
      fail(err);
    }
  }

  async function remove(r: PayeeRule) {
    if (!(await confirmState.askDelete(`Delete the rule for "${r.pattern}"? Rows it renamed keep their payee.`))) return;
    try {
      await call(commands.payeeRuleDelete(r.id));
      if (draft?.id === r.id) draft = null;
      await listsState.loadPayees();
      await load();
    } catch (err) {
      fail(err);
    }
  }
</script>

<section class="rules" aria-label="Payee rules" bind:this={root}>
  <h3>Payee rules for bank and card downloads</h3>
  <p class="note">
    A download's row gets the payee of the first rule that matches the bank's name, case ignored. The category
    stays blank. Rows already in review are not changed.
  </p>
  {#if rules.length === 0}
    <p class="note">No rules yet. Change a payee in Review Entries and Kansha offers one.</p>
  {:else}
    <table>
      <thead><tr><th>When the bank's name</th><th>Text</th><th>Payee</th><th></th></tr></thead>
      <tbody>
        {#each rules as r (r.id)}
          <tr>
            <td>{kindLabel(r.kind)}</td>
            <td>{r.pattern}</td>
            <td>{payeeName(r)}</td>
            <td class="acts">
              <button type="button" onclick={() => edit(r)}>Edit</button>
              <button type="button" onclick={() => void remove(r)}>Delete</button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  {/if}
  {#if draft}
    <form onsubmit={save}>
      <label>When the bank's name
        <select aria-label="Match" bind:value={draft.kind}>
          {#each kinds as k (k.value)}<option value={k.value}>{k.label}</option>{/each}
        </select>
      </label>
      <input aria-label="Text" bind:value={draft.pattern} required />
      <label>use payee <input aria-label="Payee for the rule" bind:value={draft.payee} required /></label>
      <button type="submit">Save rule</button>
      <button type="button" onclick={cancel}>Cancel</button>
    </form>
  {:else}
    <button type="button" class="add" onclick={() => edit(null)}>Add rule</button>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
</section>

<style>
  .rules {
    margin-top: 1rem;
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 0.2rem 0.5rem;
  }
  .acts {
    white-space: nowrap;
  }
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.5rem;
  }
  .note {
    opacity: 0.8;
  }
  .err {
    color: var(--bad);
  }
</style>
