<script lang="ts">
  import "./manager.css";
  import { call, commands } from "../api";
  import { confirmState } from "../state/confirm.svelte";
  import { hiddenLast } from "../manage/order";
  import { UsageCounts } from "../manage/usage.svelte";
  import { listsState } from "../state/lists.svelte";
  import { registerState } from "../state/register.svelte";
  import type { Tag, TagFields } from "../types/bindings";

  let selected = $state<Tag | null>(null);
  let f = $state<TagFields>({ name: "", hidden: false });
  let mergeInto = $state("");
  let error = $state<string | null>(null);
  /** The Used column (#80), recounted whenever the tags change. */
  const usage = new UsageCounts(() => call(commands.tagUsage()), () => listsState.tags);

  function pick(t: Tag | null) {
    selected = t;
    f = t ? { name: t.name, hidden: t.hidden } : { name: "", hidden: false };
    mergeInto = "";
    error = null;
  }

  /** One change at a time: a merge backs up first, and the window stays
   * usable meanwhile. */
  let busy = $state(false);

  async function run(fn: () => Promise<Tag | void>) {
    if (busy) return;
    error = null;
    busy = true;
    try {
      const r = await fn();
      await listsState.loadAll();
      if (registerState.accountId !== null) await registerState.refresh();
      pick(r ? (listsState.tag(r.id) ?? null) : null);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  const save = (e: Event) => {
    e.preventDefault();
    return run(() =>
      selected
        ? call(commands.tagUpdate(selected.id, $state.snapshot(f)))
        : call(commands.tagCreate($state.snapshot(f))),
    );
  };
  async function remove() {
    if (!selected || !(await confirmState.askDelete(`Delete tag "${selected.name}"?`))) return;
    const id = selected.id;
    await run(async () => {
      await call(commands.tagDelete(id));
    });
  }
  async function merge() {
    if (!selected || !mergeInto) return;
    const target = listsState.tag(Number(mergeInto));
    if (!target || !(await confirmState.askDelete(`Merge "${selected.name}" into "${target.name}"? "${selected.name}" is removed.`))) return;
    const id = selected.id;
    await run(async () => {
      await call(commands.tagMerge(id, target.id));
    });
  }
</script>

<div class="mgr">
  <div class="list">
    <table class="fit">
      <thead><tr><th>Tag</th><th class="num">Used</th><th>Hidden</th></tr></thead>
      <tbody>
        {#each hiddenLast(listsState.tags, (t) => t.name) as t (t.id)}
          {@const unused = usage.loaded && usage.used(t.id) === 0}
          <tr class:sel={selected?.id === t.id} class:dim={t.hidden} class:unused title={unused ? "Not used: can be deleted" : undefined} onclick={() => pick(t)}>
            <td>{t.name}</td><td class="num">{usage.loaded ? usage.used(t.id) : ""}{#if unused}{" "}<span class="unused-mark">unused</span>{/if}</td><td>{t.hidden ? "yes" : ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  <form onsubmit={save}>
    <h3>{selected ? "Edit tag" : "New tag"}</h3>
    <label>Name <input bind:value={f.name} required /></label>
    <label class="check"><input type="checkbox" bind:checked={f.hidden} /> Hidden</label>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="row">
      <button type="submit" disabled={busy}>Save</button>
      <button type="button" onclick={() => pick(null)}>New</button>
      {#if selected}<button type="button" disabled={busy} onclick={remove}>Delete</button>{/if}
    </div>
    {#if selected}
      <label>
        Merge into
        <select bind:value={mergeInto}>
          <option value="">—</option>
          {#each listsState.tags.filter((t) => t.id !== selected?.id) as t (t.id)}<option value={String(t.id)}>{t.name}</option>{/each}
        </select>
      </label>
      <div class="row"><button type="button" disabled={!mergeInto || busy} onclick={merge}>Merge</button>{#if busy}<span role="status">Working…</span>{/if}</div>
      <p class="note">Delete works only for an unused tag; hide it otherwise.</p>
    {/if}
  </form>
</div>
