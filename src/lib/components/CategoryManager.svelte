<script lang="ts">
  import "./manager.css";
  import { call, commands } from "../api";
  import { bookSettings } from "../state/booksettings.svelte";
  import { confirmState } from "../state/confirm.svelte";
  import { hiddenLast } from "../manage/order";
  import { UsageCounts } from "../manage/usage.svelte";
  import { listsState } from "../state/lists.svelte";
  import { registerState } from "../state/register.svelte";
  import type { Category, CategoryFields } from "../types/bindings";

  const blank = (): CategoryFields => ({
    parent: null,
    kind: "expense",
    name: "",
    tax_related: false,
    tax_line: null,
    hidden: false,
  });

  let selected = $state<Category | null>(null);
  let f = $state<CategoryFields>(blank());
  let mergeInto = $state("");
  let error = $state<string | null>(null);

  const locked = $derived(selected?.system != null);
  /** The Used column (#80), recounted whenever the categories change. */
  const usage = new UsageCounts(() => call(commands.categoryUsage()), () => listsState.categories);
  /** Parents of some category: not deletable even when used 0 times. */
  const parentIds = $derived(new Set(listsState.categories.map((c) => c.parent).filter((p) => p !== null)));
  /** Used 0 times and deletable: not built-in, no subcategories. */
  const unusedRow = (c: Category) => usage.loaded && usage.used(c.id) === 0 && c.system == null && !parentIds.has(c.id);

  function pick(c: Category | null) {
    selected = c;
    f = c
      ? {
          parent: c.parent,
          kind: c.kind,
          name: c.name,
          tax_related: c.tax_related,
          tax_line: c.tax_line,
          hidden: c.hidden,
        }
      : blank();
    mergeInto = "";
    error = null;
  }

  /** One change at a time: a merge backs up first, and the window stays
   * usable meanwhile. */
  let busy = $state(false);

  async function run(fn: () => Promise<Category | void>) {
    if (busy) return;
    error = null;
    busy = true;
    try {
      const r = await fn();
      await listsState.loadAll();
      if (registerState.accountId !== null) await registerState.refresh();
      pick(r ? (listsState.category(r.id) ?? null) : null);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  const save = (e: Event) => {
    e.preventDefault();
    const fields = $state.snapshot(f);
    return run(() =>
      selected
        ? call(commands.categoryUpdate(selected.id, fields))
        : call(commands.categoryCreate(fields)),
    );
  };

  async function remove() {
    if (!selected || !(await confirmState.askDelete(`Delete category "${listsState.categoryPath(selected.id)}"?`))) return;
    const id = selected.id;
    await run(async () => {
      await call(commands.categoryDelete(id));
      // The Budget card's chosen categories follow (CARD-090).
      await bookSettings.load();
    });
  }

  async function merge() {
    if (!selected || !mergeInto) return;
    const target = Number(mergeInto);
    const from = listsState.categoryPath(selected.id);
    const to = listsState.categoryPath(target);
    if (!(await confirmState.askDelete(`Merge "${from}" into "${to}"? "${from}" is removed.`))) return;
    const id = selected.id;
    await run(async () => {
      await call(commands.categoryMerge(id, target));
      await bookSettings.load();
    });
  }

  const parents = $derived(
    listsState.categories.filter((c) => c.kind === f.kind && c.id !== selected?.id),
  );
  const mergeTargets = $derived(
    listsState.categories.filter((c) => selected && c.kind === selected.kind && c.id !== selected.id),
  );
</script>

<div class="mgr">
  <div>
    <div class="list">
      <table>
        <thead><tr><th>Category</th><th>Kind</th><th>Flags</th><th class="num">Used</th></tr></thead>
        <tbody>
          {#each hiddenLast(listsState.categories, (c) => listsState.categoryPath(c.id)) as c (c.id)}
            {@const unused = unusedRow(c)}
            <tr class:sel={selected?.id === c.id} class:dim={c.hidden} class:unused title={unused ? "Not used: can be deleted" : undefined} onclick={() => pick(c)}>
              <td>{listsState.categoryPath(c.id)}{c.system ? " (built-in)" : ""}</td>
              <td>{c.kind}</td>
              <td>{[c.tax_related && "tax", c.tax_line !== null && listsState.taxLineLabel(c.tax_line), c.hidden && "hidden"].filter(Boolean).join(", ")}</td>
              <td class="num">{usage.loaded ? usage.used(c.id) : ""}{#if unused}{" "}<span class="unused-mark">unused</span>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
  <form onsubmit={save}>
    <h3>{selected ? "Edit category" : "New category"}</h3>
    {#if locked}<p class="note">Built-in category: only its tax settings and Hidden can change.</p>{/if}
    <label>Name <input bind:value={f.name} required disabled={locked} /></label>
    <label>
      Kind
      <select bind:value={f.kind} disabled={locked || selected !== null}>
        <option value="income">Income</option>
        <option value="expense">Expense</option>
      </select>
    </label>
    <label>
      Parent
      <select
        value={f.parent ?? ""}
        disabled={locked}
        onchange={(e) => (f.parent = e.currentTarget.value ? Number(e.currentTarget.value) : null)}
      >
        <option value="">(top level)</option>
        {#each parents as p (p.id)}<option value={p.id}>{listsState.categoryPath(p.id)}</option>{/each}
      </select>
    </label>
    <label class="check"><input type="checkbox" bind:checked={f.tax_related} /> Tax-related</label>
    <label>
      Tax line
      <select
        value={f.tax_line ?? ""}
        onchange={(e) => (f.tax_line = e.currentTarget.value ? Number(e.currentTarget.value) : null)}
      >
        <option value="">(none)</option>
        {#each listsState.taxLines as t (t.id)}<option value={t.id}>{t.form}: {t.line}</option>{/each}
      </select>
    </label>
    <label class="check"><input type="checkbox" bind:checked={f.hidden} /> Hidden</label>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="row">
      <button type="submit" disabled={busy}>Save</button>
      <button type="button" onclick={() => pick(null)}>New</button>
      {#if selected && !locked}<button type="button" disabled={busy} onclick={remove}>Delete</button>{/if}
    </div>
    {#if selected && !locked}
      <label>
        Merge into
        <select bind:value={mergeInto}>
          <option value="">—</option>
          {#each mergeTargets as c (c.id)}<option value={String(c.id)}>{listsState.categoryPath(c.id)}</option>{/each}
        </select>
      </label>
      <div class="row"><button type="button" disabled={!mergeInto || busy} onclick={merge}>Merge</button>{#if busy}<span role="status">Working…</span>{/if}</div>
      <p class="note">Delete works only for an unused category; hide it otherwise.</p>
    {/if}
  </form>
</div>

