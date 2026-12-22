<script lang="ts">
  import { tick } from "svelte";
  import { call, commands } from "../../api";
  import { listsState } from "../../state/lists.svelte";
  import type { Payee } from "../../types/bindings";

  /**
   * A payee box for the review list (CLI-040), completing names as the
   * register's Payee box does (PAY-020): the first match fills in with the
   * part not typed selected, and the others are listed. A new name stays
   * as typed.
   */
  let { value = $bindable(), label }: { value: string; label: string } = $props();

  let suggestions = $state<Payee[]>([]);
  const listId = `payee-box-${Math.random().toString(36).slice(2)}`;

  async function oninput(e: Event) {
    const typed = value;
    const text = typed.trim();
    const input = e.currentTarget as HTMLInputElement;
    // Deleting removes a completion; it does not bring it back.
    const inserting = (e as InputEvent).inputType?.startsWith("insert") ?? false;
    if (!text) {
      suggestions = [];
      return;
    }
    let found: Payee[];
    try {
      found = await call(commands.payeeSearch(text, 10));
    } catch {
      found = []; // completion is a help; the name can still be typed
    }
    if (value !== typed) return; // typed on meanwhile: a later answer comes
    suggestions = found;
    if (!inserting || typed !== typed.trimStart()) return;
    const hit = found.find((p) => p.name.toLowerCase().startsWith(typed.toLowerCase()));
    if (!hit || hit.name.length <= typed.length) return;
    value = hit.name;
    await tick();
    if (document.activeElement === input) input.setSelectionRange(typed.length, hit.name.length);
  }

  /** A visible payee whose name is the text typed, ignoring case. */
  function exact(): Payee | undefined {
    const name = value.trim().toLowerCase();
    return listsState.payees.find((p) => !p.hidden && p.name.toLowerCase() === name);
  }

  function onchange() {
    const p = exact();
    if (p) value = p.name;
  }

  /** Tab or Enter takes an exact match, else the only payee whose name
   * starts with the text. */
  function onkeydown(e: KeyboardEvent) {
    if ((e.key !== "Tab" && e.key !== "Enter") || e.shiftKey) return;
    const t = value.trim().toLowerCase();
    if (!t) return;
    const hits = listsState.payees.filter((p) => !p.hidden && p.name.toLowerCase().startsWith(t));
    const p = exact() ?? (hits.length === 1 ? hits[0] : undefined);
    if (p) value = p.name;
  }
</script>

<input aria-label={label} list={listId} autocomplete="off" spellcheck="false" bind:value {oninput} {onchange} {onkeydown} />
<datalist id={listId}>{#each suggestions as p (p.id)}<option value={p.name}></option>{/each}</datalist>
