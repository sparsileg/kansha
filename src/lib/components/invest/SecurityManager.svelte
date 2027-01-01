<script lang="ts">
  // Securities and their prices (SEC-010 … SEC-040, PRC-010 … PRC-030).
  import "../manager.css";
  import CsvImportModal from "./CsvImportModal.svelte";
  import TrueUpModal from "./TrueUpModal.svelte";
  import { call, commands } from "../../api";
  import { completeDate, dateExample, datePattern, displayDate, parseDate } from "../../format/date";
  import { formatPrice, parsePrice, parseScaled } from "../../format/quantity";
  import { LOT_METHODS } from "../../invest/form";
  import { ASSET_CLASSES as CLASSES, SECURITY_TYPES as TYPES, classText } from "../../invest/securityTypes";
  import { confirmState } from "../../state/confirm.svelte";
  import { dialogState } from "../../state/dialogs.svelte";
  import { investState } from "../../state/invest.svelte";
  import { hiddenLast } from "../../manage/order";
  import { listsState } from "../../state/lists.svelte";
  import type {
    LotMethod,
    PricePoint,
    Security,
    SecurityFields,
    SecurityType,
  } from "../../types/bindings";

  /** `null` = a new security. */
  let selected = $state<Security | null | undefined>(undefined);
  let f = $state<SecurityFields | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let prices = $state<PricePoint[]>([]);
  let priceDate = $state("");
  let priceValue = $state("");
  let priceError = $state<string | null>(null);
  let seeding = $state(false);
  let truingUp = $state(false);

  $effect(() => {
    void investState.loadSecurities();
  });

  const shown = $derived(
    hiddenLast(investState.securities, (s) => s.name),
  );

  async function loadPrices(s: Security | null | undefined) {
    prices = s ? await call(commands.priceList(s.id)).catch(() => []) : [];
  }

  function pick(s: Security | null) {
    selected = s;
    error = null;
    priceError = null;
    priceDate = displayDate(listsState.today);
    priceValue = "";
    f = s
      ? {
          name: s.name,
          ticker: s.ticker,
          security_type: s.security_type,
          asset_class: s.asset_class,
          class_mix: s.class_mix.map((c) => ({ ...c })),
          cusip: s.cusip,
          default_lot_method: s.default_lot_method,
          hidden: s.hidden,
          notes: s.notes,
        }
      : null;
    void loadPrices(s);
  }

  async function startNew() {
    pick(null);
    f = await commands.securityDefaults("", "stock");
  }

  async function changeType(t: SecurityType) {
    if (!f) return;
    // A new security takes the type's usual asset class.
    if (selected === null) {
      const d = await commands.securityDefaults(f.name, t);
      f.asset_class = d.asset_class;
    }
    f.security_type = t;
  }

  /** Split across classes (SEC-050): starts with the class it has and
   *  the next one, percents for the owner to fill in. */
  function toggleMix(on: boolean) {
    if (!f) return;
    if (!on) {
      f.class_mix = [];
      return;
    }
    const other = CLASSES.find(([c]) => c !== f!.asset_class)![0];
    f.class_mix = [
      { asset_class: f.asset_class, percent: "" },
      { asset_class: other, percent: "" },
    ];
  }

  function addMixRow() {
    if (!f) return;
    const unused = CLASSES.find(([c]) => !f!.class_mix.some((m) => m.asset_class === c));
    if (unused) f.class_mix.push({ asset_class: unused[0], percent: "" });
  }

  async function save(e: Event) {
    e.preventDefault();
    // A second click while the first is being stored would make another.
    if (!f || busy) return;
    error = null;
    const fields = $state.snapshot(f) as SecurityFields;
    for (const [i, m] of fields.class_mix.entries()) {
      const percent = parseScaled(m.percent);
      if (percent === null) {
        error = `Class ${i + 1}: enter a percent, like 60.`;
        return;
      }
      m.percent = percent;
    }
    busy = true;
    try {
      const s = selected
        ? await call(commands.securityUpdate(selected.id, fields))
        : await call(commands.securityCreate(fields));
      await investState.loadSecurities();
      pick(investState.securityById.get(s.id) ?? s);
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!selected || !(await confirmState.askDelete(`Delete security "${selected.name}" and its prices?`))) return;
    try {
      await call(commands.securityDelete(selected.id));
      await investState.loadSecurities();
      selected = undefined;
      f = null;
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  async function addPrice(e: Event) {
    e.preventDefault();
    if (!selected) return;
    priceError = null;
    const d = parseDate(priceDate, listsState.today);
    const p = parsePrice(priceValue);
    if (d === null) {
      priceError = `Enter the date, like ${dateExample()}.`;
      return;
    }
    if (p === null) {
      priceError = "Enter the price, like 41.25.";
      return;
    }
    try {
      await call(commands.priceSet(selected.id, d, p));
      priceValue = "";
      await loadPrices(selected);
    } catch (err) {
      priceError = err instanceof Error ? err.message : String(err);
    }
  }

  async function removePrice(p: PricePoint) {
    if (!selected) return;
    try {
      await call(commands.priceDelete(p.security, p.date));
      await loadPrices(selected);
    } catch (err) {
      priceError = err instanceof Error ? err.message : String(err);
    }
  }
</script>

<div class="mgr">
  <div>
    <div class="row">
      <button type="button" onclick={startNew}>New security</button>
      <button type="button" onclick={() => (dialogState.priceImport = true)}>Import prices…</button>
      <button type="button" onclick={() => (seeding = true)}>Seed lots…</button>
      <button type="button" onclick={() => (truingUp = true)}>True up lots…</button>
    </div>
    <div class="list">
      <table>
        <thead><tr><th>Ticker</th><th>Name</th><th>Type</th><th>Class</th></tr></thead>
        <tbody>
          {#each shown as s (s.id)}
            <tr class:sel={selected?.id === s.id} class:dim={s.hidden} onclick={() => pick(s)}>
              <td>{s.ticker ?? ""}</td>
              <td>{s.name}{s.hidden ? " (hidden)" : ""}</td>
              <td>{TYPES.find((t) => t[0] === s.security_type)?.[1]}</td>
              <td>{classText(s)}</td>
            </tr>
          {:else}
            <tr><td colspan="4">No securities yet.</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>
  <div>
    {#if f}
      <form onsubmit={save}>
        <h3>{selected ? "Edit security" : "New security"}</h3>
        <label>Name <input bind:value={f.name} required /></label>
        <label>Ticker <input value={f.ticker ?? ""} oninput={(e) => (f!.ticker = e.currentTarget.value || null)} /></label>
        <label>
          Type
          <select value={f.security_type} onchange={(e) => void changeType(e.currentTarget.value as SecurityType)}>
            {#each TYPES as [v, l] (v)}<option value={v}>{l}</option>{/each}
          </select>
        </label>
        {#if f.class_mix.length === 0}
          <label>
            Asset class
            <select bind:value={f.asset_class}>
              {#each CLASSES as [v, l] (v)}<option value={v}>{l}</option>{/each}
            </select>
          </label>
        {/if}
        <label class="check">
          <input type="checkbox" checked={f.class_mix.length > 0} onchange={(e) => toggleMix(e.currentTarget.checked)} />
          Split across classes
        </label>
        {#if f.class_mix.length > 0}
          <fieldset class="mix">
            <legend>Class mix (percents total 100)</legend>
            {#each f.class_mix as m, i (i)}
              <div class="row">
                <select bind:value={m.asset_class} aria-label={`Class ${i + 1}`}>
                  {#each CLASSES as [v, l] (v)}<option value={v}>{l}</option>{/each}
                </select>
                <input bind:value={m.percent} inputmode="decimal" size="6" aria-label={`Percent ${i + 1}`} />%
                {#if f.class_mix.length > 2}
                  <button type="button" aria-label={`Remove class ${i + 1}`} onclick={() => f!.class_mix.splice(i, 1)}>×</button>
                {/if}
              </div>
            {/each}
            {#if f.class_mix.length < CLASSES.length}
              <button type="button" onclick={addMixRow}>Add class</button>
            {/if}
          </fieldset>
        {/if}
        <label>CUSIP (optional) <input value={f.cusip ?? ""} oninput={(e) => (f!.cusip = e.currentTarget.value || null)} /></label>
        <label>
          Lot selection
          <select value={f.default_lot_method ?? ""} onchange={(e) => (f!.default_lot_method = e.currentTarget.value ? (e.currentTarget.value as LotMethod) : null)}>
            <option value="">The account's default</option>
            {#each LOT_METHODS as [m, label] (m)}<option value={m}>{label}</option>{/each}
          </select>
        </label>
        <label>Notes <input bind:value={f.notes} /></label>
        <label class="check"><input type="checkbox" bind:checked={f.hidden} /> Hidden</label>
        {#if error}<p class="err" role="alert">{error}</p>{/if}
        <div class="row">
          <button type="submit" disabled={busy}>Save</button>
          {#if selected}<button type="button" onclick={remove}>Delete</button>{/if}
        </div>
        <p class="note">Delete works only for a security no transaction uses; hide it otherwise.</p>
      </form>
    {:else}
      <p class="note">Select a security, or add one.</p>
    {/if}
    {#if selected}
      <form onsubmit={addPrice}>
        <h3>Prices</h3>
        <div class="row">
          <label>Date <input bind:value={priceDate} placeholder={datePattern()} size="10" onblur={() => (priceDate = completeDate(priceDate, listsState.today))} /></label>
          <label>Price <input bind:value={priceValue} inputmode="decimal" size="10" /></label>
          <button type="submit">Add</button>
        </div>
        {#if priceError}<p class="err" role="alert">{priceError}</p>{/if}
      </form>
      <div class="list prices">
        <table>
          <tbody>
            {#each prices as p (p.date)}
              <tr>
                <td>{displayDate(p.date)}</td>
                <td class="num">{formatPrice(p.price)}</td>
                <td>{p.source}</td>
                <td><button type="button" aria-label={`Delete price of ${displayDate(p.date)}`} onclick={() => removePrice(p)}>×</button></td>
              </tr>
            {:else}
              <tr><td>No prices yet.</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
</div>

{#if seeding}<CsvImportModal onclose={() => (seeding = false)} />{/if}
{#if truingUp}<TrueUpModal onclose={() => (truingUp = false)} />{/if}

<style>
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .prices {
    max-height: 40vh;
  }
  .row {
    align-items: end;
  }
  .mix {
    display: flex;
    flex-direction: column;
    gap: 0.3rem;
    align-items: start;
  }
  .mix .row {
    align-items: center;
  }
</style>
