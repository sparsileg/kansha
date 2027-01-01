<script lang="ts">
  import { tick } from "svelte";
  import { call, commands } from "../api";
  import { SPLIT, type TargetValue } from "../register/draft";
  import { completeSegment, matchTargets, newCategoryPath, type TargetOption } from "../register/match";
  import { isDeleting } from "../register/tabfills";
  import { confirmState } from "../state/confirm.svelte";
  import { listsState } from "../state/lists.svelte";
  import type { AccountId } from "../types/bindings";

  /**
   * Category / transfer / split picker as a type-ahead box (REG-030).
   * Typing filters categories and accounts together; Up/Down move; Tab or
   * Enter (while the list is open) take the highlighted one; Esc closes
   * the list. With the list closed, Enter belongs to the form (save).
   * An emptied box stays empty.
   *
   * When one category name fits the path level being typed, the rest of
   * it is filled in and selected ("Car:B" → "Car:BlueWagon"): typing
   * goes on over it, ":" keeps it and starts the next level, Backspace
   * or Delete removes it.
   *
   * With `newKind` set, text that names no category or account can be
   * created (after a confirmation): "Fuel", or "Charity:Fast Offering"
   * for a subcategory. A new top-level category gets `newKind`; a new
   * subcategory takes its parent's kind. After a deletion the create row
   * is the highlighted one, so Tab keeps the text typed (#178).
   */
  let {
    value = $bindable(),
    excludeAccount,
    allowSplit = false,
    allowInvestment = false,
    onchange,
    label = "Category",
    placeholder = "",
    newKind,
  }: {
    value: TargetValue;
    excludeAccount?: AccountId;
    allowSplit?: boolean;
    /** Also list investment accounts (a schedule's transfer into one). */
    allowInvestment?: boolean;
    onchange?: () => void;
    label?: string;
    /** Hint text while empty. */
    placeholder?: string;
    newKind?: "income" | "expense";
  } = $props();

  const options = $derived.by((): TargetOption[] => {
    const out: TargetOption[] = [];
    if (allowSplit) out.push({ value: SPLIT, label: "--Split--" });
    // "equity" is the built-in Opening Balance.
    for (const kind of ["income", "expense", "equity"]) {
      for (const c of listsState.categories) {
        if (c.kind !== kind) continue;
        if (c.hidden && value !== `c:${c.id}`) continue;
        out.push({ value: `c:${c.id}`, label: listsState.categoryPath(c.id) });
      }
    }
    for (const a of listsState.accounts) {
      if (a.id === excludeAccount || (a.investment !== null && !allowInvestment)) continue;
      if (a.status !== "open" && value !== `a:${a.id}`) continue;
      out.push({ value: `a:${a.id}`, label: `[${a.name}]` });
    }
    return out;
  });

  const labelOf = (v: TargetValue) =>
    options.find((o) => o.value === v)?.label ?? "";

  let text = $state("");
  /** What the user typed, without a filled-in completion; the list filters on it. */
  let query = $state("");
  let open = $state(false);
  let active = $state(0);
  let typing = $state(false);
  /** A row was moved to with the arrows since the last typing. */
  let moved = false;
  let input: HTMLInputElement;
  let pos = $state({ left: 0, top: 0, width: 0, up: false });
  const listId = `tc-${Math.random().toString(36).slice(2)}`;

  const matches = $derived(matchTargets(options, typing ? query : ""));
  /** The path a "Create" row would make, while typing text that is new. */
  const toCreate = $derived(newKind && typing ? newCategoryPath(options, text) : null);
  const rowCount = $derived(matches.length + (toCreate ? 1 : 0));
  const onCreateRow = $derived(toCreate !== null && active === matches.length);
  let creating = $state(false);
  let createError = $state<string | null>(null);

  // Show the chosen label unless the user is typing.
  $effect(() => {
    if (!typing) text = labelOf(value);
  });

  function place() {
    const r = input.getBoundingClientRect();
    const up = window.innerHeight - r.bottom < 240 && r.top > 240;
    pos = { left: r.left, top: up ? r.top : r.bottom, width: Math.max(r.width, 220), up };
  }

  function show() {
    place();
    open = true;
  }

  function choose(o: TargetOption | undefined) {
    typing = false;
    moved = false;
    open = false;
    if (!o) {
      text = labelOf(value);
      return;
    }
    text = o.label;
    if (o.value !== value) {
      value = o.value;
      void tick().then(() => onchange?.());
    }
  }

  function oninput(e: Event) {
    typing = true;
    moved = false;
    active = 0;
    createError = null;
    query = text;
    // Deleting removes a completion; it does not bring it back.
    const deleting = isDeleting(e);
    const done = deleting ? null : completeSegment(options, text);
    if (done) {
      text = done.text;
      const at = matches.findIndex((m) => m.value === done.value);
      if (at >= 0) active = at;
      const from = query.length;
      void tick().then(() => input?.setSelectionRange(from, done.text.length));
    }
    if (deleting && toCreate) active = matches.length;
    if (text.trim() === "") {
      // An emptied box clears the choice.
      if (value !== "") {
        value = "";
        void tick().then(() => onchange?.());
      }
    }
    show();
  }

  /** Confirm, create the category (and any missing parents), and pick it. */
  async function createCategory() {
    const path = toCreate;
    if (path === null || !newKind || creating) return;
    creating = true;
    open = false;
    createError = null;
    try {
      const ok = await confirmState.ask(`Create new ${newKind} category "${path}"?`);
      if (ok) {
        const made = await call(commands.categoryCreatePath(path, newKind));
        await listsState.loadCategories();
        typing = false;
        value = `c:${made.id}`;
        text = labelOf(value);
        void tick().then(() => onchange?.());
      } else {
        typing = false;
        text = labelOf(value);
      }
    } catch (e) {
      createError = e instanceof Error ? e.message : String(e);
      open = true;
    } finally {
      creating = false;
      input?.focus();
    }
  }

  /** The highlighted row, or none in an emptied box: nothing was typed
   * or moved to, so nothing is chosen. */
  function highlighted(): TargetOption | undefined {
    return typing && query.trim() === "" && !moved ? undefined : matches[active];
  }

  /** Enter or Tab on the highlighted row. */
  function commit() {
    if (onCreateRow) void createCategory();
    else choose(highlighted());
  }

  function onkeydown(e: KeyboardEvent) {
    const filled = typing && text !== query && input.selectionStart === query.length && input.selectionEnd === text.length;
    if (e.key === ":" && filled) {
      // ":" keeps the filled-in name and goes on to the next level.
      input.setSelectionRange(text.length, text.length);
    } else if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (!open) {
        show();
        return;
      }
      const n = rowCount;
      moved = true;
      if (n > 0) active = (active + (e.key === "ArrowDown" ? 1 : n - 1)) % n;
      document.getElementById(`${listId}-${active}`)?.scrollIntoView?.({ block: "nearest" });
    } else if (e.key === "Enter" && open) {
      e.preventDefault();
      e.stopPropagation();
      commit();
    } else if (e.key === "Escape" && open) {
      e.preventDefault();
      e.stopPropagation();
      choose(undefined);
    } else if (e.key === "Tab" && open && typing) {
      // Creating asks first, so keep the focus here until it is answered.
      if (onCreateRow) e.preventDefault();
      commit();
    }
  }

  function onblur() {
    if (creating) return;
    if (open && typing && !onCreateRow) choose(highlighted());
    else choose(undefined);
  }
</script>

<input
  bind:this={input}
  class="combo"
  role="combobox"
  aria-label={label}
  {placeholder}
  aria-expanded={open}
  aria-controls={listId}
  aria-autocomplete="list"
  autocomplete="off"
  spellcheck="false"
  bind:value={text}
  {oninput}
  {onkeydown}
  {onblur}
  onfocus={(e) => e.currentTarget.select()}
/>

{#if open}
  <ul
    id={listId}
    class="list"
    role="listbox"
    style="left: {pos.left}px; width: {pos.width}px; {pos.up ? `bottom: ${window.innerHeight - pos.top}px` : `top: ${pos.top}px`}"
  >
    {#each matches as m, i (m.value)}
      <!-- mousedown, not click: click would arrive after the input blurred. -->
      <li
        id="{listId}-{i}"
        role="option"
        aria-selected={i === active}
        class:active={i === active}
        onmousedown={(e) => {
          e.preventDefault();
          choose(m);
        }}
      >
        {m.label}
      </li>
    {/each}
    {#if toCreate}
      <li
        id="{listId}-{matches.length}"
        role="option"
        aria-selected={onCreateRow}
        class="create"
        class:active={onCreateRow}
        onmousedown={(e) => {
          e.preventDefault();
          void createCategory();
        }}
      >
        + Create new {newKind} category “{toCreate}”
      </li>
    {:else if matches.length === 0}
      <li class="none" role="option" aria-selected="false" aria-disabled="true">No match</li>
    {/if}
    {#if createError}
      <li class="none" role="alert">Could not create it: {createError}</li>
    {/if}
  </ul>
{/if}

<style>
  .combo {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
    font: inherit;
  }
  .list {
    position: fixed;
    z-index: 70;
    margin: 0;
    padding: 0.15rem;
    list-style: none;
    max-height: 15rem;
    overflow-y: auto;
    background: var(--opt-bg);
    color: var(--opt-fg);
    border: 1px solid var(--popup-border);
    border-radius: 4px;
    box-shadow: var(--shadow-popup);
  }
  li {
    padding: 0.2rem 0.5rem;
    cursor: pointer;
    white-space: nowrap;
  }
  li.active {
    background: var(--sel-bg);
    color: var(--sel-fg);
  }
  li.create {
    border-top: 1px solid var(--line);
    font-weight: 600;
  }
  li.none {
    opacity: 0.6;
    cursor: default;
  }
</style>
