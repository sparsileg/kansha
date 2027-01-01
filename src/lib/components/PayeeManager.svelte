<script lang="ts">
  import "./manager.css";
  import { call, commands } from "../api";
  import { hiddenLast } from "../manage/order";
  import { UsageCounts } from "../manage/usage.svelte";
  import { confirmState } from "../state/confirm.svelte";
  import { listsState } from "../state/lists.svelte";
  import { registerState } from "../state/register.svelte";
  import type { Payee } from "../types/bindings";

  let selected = $state<Payee | null>(null);
  let name = $state("");
  let hidden = $state(false);
  let mergeInto = $state("");
  let showAll = $state(false);
  let error = $state<string | null>(null);
  /** The Used column (#80), recounted whenever the payees change. */
  const usage = new UsageCounts(() => call(commands.payeeUsage()), () => listsState.payees);

  /** Every payee (PAY-025); hidden ones on request, last. */
  const shown = $derived(
    hiddenLast(
      listsState.payees.filter((p) => showAll || !p.hidden || p.id === selected?.id),
      (p) => p.name,
    ),
  );

  function pick(p: Payee | null) {
    selected = p;
    name = p?.name ?? "";
    hidden = p?.hidden ?? false;
    mergeInto = "";
    error = null;
  }

  async function reload() {
    await listsState.loadPayees();
    if (registerState.accountId !== null) await registerState.refresh();
  }

  /** One change at a time: a merge backs up first, and the window stays
   * usable meanwhile. */
  let busy = $state(false);

  async function run(fn: () => Promise<Payee | null>) {
    if (busy) return;
    error = null;
    busy = true;
    try {
      const p = await fn();
      await reload();
      pick(p ? (listsState.payee(p.id) ?? null) : null);
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }

  async function save(e: Event) {
    e.preventDefault();
    error = null;
    if (!selected) {
      error = "Payees are created by entering a transaction; select one to edit.";
      return;
    }
    // Stored defaults (no longer used) travel unchanged.
    const fields = {
      name,
      default_category: selected.default_category,
      default_tag: selected.default_tag,
      default_memo: selected.default_memo,
      default_amount: selected.default_amount,
      hidden,
    };
    const id = selected.id;
    await run(() => call(commands.payeeUpdate(id, fields)));
  }

  async function remove() {
    if (!selected || !(await confirmState.askDelete(`Delete payee "${selected.name}"?`))) return;
    const id = selected.id;
    await run(async () => {
      await call(commands.payeeDelete(id));
      return null;
    });
  }

  async function merge() {
    if (!selected || !mergeInto) return;
    const id = selected.id;
    const target = listsState.payee(Number(mergeInto));
    if (!target || !(await confirmState.askDelete(`Merge "${selected.name}" into "${target.name}"? "${selected.name}" is removed.`))) return;
    await run(async () => {
      await call(commands.payeeMerge(id, target.id));
      return null;
    });
  }
</script>

<div class="mgr">
  <div>
    <label class="check"><input type="checkbox" bind:checked={showAll} /> Show hidden payees</label>
    <div class="list">
      <table class="fit">
        <thead><tr><th>Payee</th><th class="num">Used</th></tr></thead>
        <tbody>
          {#each shown as p (p.id)}
            {@const unused = usage.loaded && usage.used(p.id) === 0}
            <tr class:sel={selected?.id === p.id} class:dim={p.hidden} class:unused title={unused ? "Not used: can be deleted" : undefined} onclick={() => pick(p)}>
              <td>{p.name}</td>
              <td class="num">{usage.loaded ? usage.used(p.id) : ""}{#if unused}{" "}<span class="unused-mark">unused</span>{/if}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
  <form onsubmit={save}>
    <h3>{selected ? "Edit payee" : "Select a payee"}</h3>
    {#if selected}
      <label>Name <input bind:value={name} required /></label>
      <label class="check"><input type="checkbox" bind:checked={hidden} /> Hidden</label>
      {#if error}<p class="err" role="alert">{error}</p>{/if}
      <div class="row">
        <button type="submit" disabled={busy}>Save</button>
        <button type="button" disabled={busy} onclick={remove}>Delete</button>
      </div>
      <label>
        Merge into
        <select bind:value={mergeInto}>
          <option value="">—</option>
          {#each listsState.payees.filter((p) => p.id !== selected?.id) as p (p.id)}<option value={String(p.id)}>{p.name}</option>{/each}
        </select>
      </label>
      <div class="row"><button type="button" disabled={!mergeInto || busy} onclick={merge}>Merge</button>{#if busy}<span role="status">Working…</span>{/if}</div>
      <p class="note">Delete works only for an unused payee; hide it otherwise.</p>
    {:else}
      <p class="note">Payees are created when you enter a transaction. A hidden payee is not suggested in the register.</p>
    {/if}
  </form>
</div>
