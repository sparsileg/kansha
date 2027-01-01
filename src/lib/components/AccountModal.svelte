<script lang="ts">
  import { untrack } from "svelte";
  import { call, commands, withConfirmation } from "../api";
  import { completeDate, datePattern, displayDate, parseDate } from "../format/date";
  import { parseMoney } from "../format/money";
  import { parseScaled } from "../format/quantity";
  import { LOT_METHODS } from "../invest/form";
  import { GROUP_LABEL, GROUP_ORDER } from "../state/groups";
  import { confirmState } from "../state/confirm.svelte";
  import { dialogState } from "../state/dialogs.svelte";
  import { listsState } from "../state/lists.svelte";
  import { registerState } from "../state/register.svelte";
  import { everythingChanged } from "../state/refresh";
  import { viewState } from "../state/view.svelte";
  import type {
    Account,
    AccountFields,
    AccountType,
    AssetSubtype,
    CashMode,
    MmfMode,
    TaxTreatment,
  } from "../types/bindings";
  import Modal from "./Modal.svelte";

  let { account }: { account: Account | null } = $props();

  const TYPES: [AccountType, string][] = [
    ["checking", "Checking"],
    ["savings", "Savings"],
    ["money_market", "Money market"],
    ["cash", "Cash"],
    ["credit_card", "Credit card"],
    ["brokerage", "Brokerage"],
    ["traditional_ira", "Traditional IRA"],
    ["roth_ira", "Roth IRA"],
    ["hsa", "HSA"],
    ["retirement_401k", "401(k)/403(b)"],
    ["donor_advised_fund", "Donor Advised Fund (DAF)"],
    ["education_529", "529 education savings"],
    ["other_asset", "Other asset"],
    ["other_liability", "Other liability"],
    ["loan", "Loan/Mortgage"],
  ];
  const TAX: [TaxTreatment, string][] = [
    ["taxable", "Taxable"],
    ["tax_deferred", "Tax-deferred"],
    ["tax_exempt", "Tax-exempt"],
  ];

  // Fields are seeded once from the prop; the modal is remounted per open.
  const initial = untrack(() => account);
  let f = $state<AccountFields | null>(
    initial ? structuredClone($state.snapshot(initial)) : null,
  );
  let openingDate = $state(displayDate(initial?.opening_date ?? ""));
  let interest = $state(initial?.interest_rate ?? "");
  let limit = $state(initial?.credit_limit ?? "");
  let revealed = $state(false);
  let masked = $state("");
  let error = $state<string | null>(null);
  let busy = $state(false);

  const isNew = initial === null;
  // An existing account's type is fixed, except between these two (ACCT-010).
  const SWITCHABLE: AccountType[] = ["checking", "savings"];
  const switchable = initial !== null && SWITCHABLE.includes(initial.account_type);
  const types = switchable ? TYPES.filter(([v]) => SWITCHABLE.includes(v)) : TYPES;
  const today = $derived(listsState.today);

  $effect(() => {
    if (isNew && f === null) void pickType("checking");
  });

  $effect(() => {
    const n = f?.account_number ?? "";
    void commands.accountNumberMasked(n).then((m) => (masked = m));
  });

  async function pickType(t: AccountType) {
    const d = await call(commands.accountDefaults(f?.name ?? "", t));
    // Keep what the user already typed; take the type's structure.
    f = f ? { ...d, ...keepTyped(f) } : d;
  }

  function keepTyped(x: AccountFields) {
    return {
      name: x.name,
      description: x.description,
      institution: x.institution,
      account_number: x.account_number,
      contact_phone: x.contact_phone,
      home_url: x.home_url,
      notes: x.notes,
      sort_order: x.sort_order,
    };
  }

  const rateType = $derived(
    f?.account_type === "checking" ||
      f?.account_type === "savings" ||
      f?.account_type === "money_market",
  );

  /** The fields as typed; `null` with a message when one is wrong. */
  function typed(): AccountFields | null {
    if (!f) return null;
    error = null;
    let od: string | null = null;
    if (openingDate.trim()) {
      od = parseDate(openingDate, today);
      if (od === null) {
        error = "Enter a valid opening date.";
        return null;
      }
    }
    let rate: string | null = null;
    if (rateType && interest.trim()) {
      rate = parseScaled(interest);
      if (rate === null) {
        error = "Enter the interest rate as a percent, like 4.25.";
        return null;
      }
    }
    let credit: string | null = null;
    if (f.account_type === "credit_card" && limit.trim()) {
      credit = parseMoney(limit);
      if (credit === null) {
        error = "Enter the credit limit as an amount, like 5,000.";
        return null;
      }
    }
    return {
      ...$state.snapshot(f),
      opening_date: od,
      interest_rate: rate,
      credit_limit: credit,
    };
  }
  /** What was stored when the dialog opened, to see what was changed. */
  const stored = initial ? JSON.stringify(untrack(typed)) : "";

  async function save(e: Event) {
    e.preventDefault();
    const fields = typed();
    if (busy || !fields) return;
    busy = true;
    try {
      const saved = account
        ? await call(commands.accountUpdate(account.id, fields))
        : await call(commands.accountCreate(fields));
      await listsState.loadAll();
      dialogState.closeAccount();
      if (isNew) {
        viewState.navigate("account", { account: saved.id });
        await registerState.open(saved.id);
        // A new loan goes on to its terms (LOAN-015).
        if (saved.account_type === "loan") dialogState.loan = saved.id;
      } else if (registerState.accountId === saved.id) {
        await registerState.refresh();
      }
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }

  async function run(action: () => Promise<unknown>) {
    if (busy) return;
    error = null;
    busy = true;
    try {
      await action();
      await everythingChanged();
      dialogState.closeAccount();
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }

  /** Other changes made here are saved first, then the account closes.
   * The question names its balance and the schedules that end with it
   * (ACCT-210). */
  async function closeAccount() {
    const fields = typed();
    if (!fields) return;
    await run(async () => {
      if (JSON.stringify(fields) !== stored) await call(commands.accountUpdate(account!.id, fields));
      await withConfirmation((c) => commands.accountClose(account!.id, today, c), confirmState.ask);
    });
  }
  const reopen = () => run(() => call(commands.accountReopen(account!.id)));
  async function remove() {
    if (!(await confirmState.askDelete(`Delete account "${account!.name}"?`))) return;
    await run(async () => {
      await call(commands.accountDelete(account!.id));
      // A loan's reminder went with it (LOAN-090): everything is read
      // again after this.
      if (registerState.accountId === account!.id) {
        registerState.close();
        viewState.navigate("insights");
      }
    });
  }
</script>

<Modal help="accounts/add-an-account"
  title={isNew ? "New account" : `Edit account: ${account?.name}`}
  onclose={() => dialogState.closeAccount()}
>
  {#if f}
    <form onsubmit={save}>
      <label>Name <input bind:value={f.name} required /></label>
      <label>
        Type
        <select
          value={f.account_type}
          disabled={!isNew && !switchable}
          onchange={(e) => {
            const t = e.currentTarget.value as AccountType;
            // Everything else about an existing account stays as it is.
            if (isNew) void pickType(t);
            else f!.account_type = t;
          }}
        >
          {#each types as [v, label] (v)}<option value={v}>{label}</option>{/each}
        </select>
      </label>
      <label>
        Group
        <select bind:value={f.group}>
          {#each GROUP_ORDER as g (g)}<option value={g}>{GROUP_LABEL[g]}</option>{/each}
        </select>
      </label>
      <label>
        Tax treatment
        <select bind:value={f.tax_treatment}>
          {#each TAX as [v, label] (v)}<option value={v}>{label}</option>{/each}
        </select>
      </label>
      <label>
        Tax line, transfers out
        <select
          value={f.tax_line_out ?? ""}
          onchange={(e) => (f!.tax_line_out = e.currentTarget.value ? Number(e.currentTarget.value) : null)}
        >
          <option value="">(none)</option>
          {#each listsState.taxLines as t (t.id)}<option value={t.id}>{t.form}: {t.line}</option>{/each}
        </select>
      </label>
      <label>
        Tax line, transfers in
        <select
          value={f.tax_line_in ?? ""}
          onchange={(e) => (f!.tax_line_in = e.currentTarget.value ? Number(e.currentTarget.value) : null)}
        >
          <option value="">(none)</option>
          {#each listsState.taxLines as t (t.id)}<option value={t.id}>{t.form}: {t.line}</option>{/each}
        </select>
      </label>
      <label>Opening date <input bind:value={openingDate} placeholder={datePattern()} onblur={() => (openingDate = completeDate(openingDate, today))} /></label>
      <label>Institution <input bind:value={f.institution} /></label>
      <label>
        Account number
        <span class="inline">
          {#if revealed}
            <input bind:value={f.account_number} />
          {:else}
            <input value={masked} readonly aria-label="Masked account number" />
          {/if}
          <button type="button" onclick={() => (revealed = !revealed)}>
            {revealed ? "Hide" : "Reveal"}
          </button>
        </span>
      </label>
      <label>Phone <input bind:value={f.contact_phone} /></label>
      <label>Web address <input bind:value={f.home_url} /></label>
      <label>Description <input bind:value={f.description} /></label>

      {#if rateType}
        <label>Interest rate (%) <input bind:value={interest} inputmode="decimal" /></label>
      {/if}
      {#if f.account_type === "credit_card"}
        <label>Credit limit <input bind:value={limit} inputmode="decimal" /></label>
      {/if}

      {#if f.investment}
        <fieldset>
          <legend>Investment settings</legend>
          <label>Subtype <input value={f.investment.subtype ?? ""} oninput={(e) => (f!.investment!.subtype = e.currentTarget.value || null)} /></label>
          <label>
            Cash
            <select bind:value={f.investment.cash_mode}>
              {#each ["internal", "linked"] as CashMode[] as m (m)}<option value={m}>{m}</option>{/each}
            </select>
          </label>
          {#if f.investment.cash_mode === "linked"}
            <label>
              Linked cash account
              <select
                value={f.investment.linked_cash_account ?? ""}
                onchange={(e) => (f!.investment!.linked_cash_account = e.currentTarget.value ? Number(e.currentTarget.value) : null)}
              >
                <option value="">—</option>
                {#each listsState.accounts.filter((a) => a.group === "banking" && a.id !== account?.id) as a (a.id)}
                  <option value={a.id}>{a.name}</option>
                {/each}
              </select>
            </label>
          {/if}
          <label>
            Money market funds
            <select bind:value={f.investment.mmf_mode}>
              {#each ["cash", "security"] as MmfMode[] as m (m)}<option value={m}>{m}</option>{/each}
            </select>
          </label>
          <label>
            Default lot method
            <select bind:value={f.investment.default_lot_method}>
              {#each LOT_METHODS as [m, label] (m)}<option value={m}>{label}</option>{/each}
            </select>
          </label>
        </fieldset>
      {/if}

      {#if f.other_asset}
        <fieldset>
          <legend>Other asset</legend>
          <label>
            Kind
            <select bind:value={f.other_asset.subtype}>
              {#each ["house", "vehicle", "other"] as AssetSubtype[] as m (m)}<option value={m}>{m}</option>{/each}
            </select>
          </label>
          <label>
            Linked liability
            <select
              value={f.other_asset.linked_liability ?? ""}
              onchange={(e) => (f!.other_asset!.linked_liability = e.currentTarget.value ? Number(e.currentTarget.value) : null)}
            >
              <option value="">—</option>
              {#each listsState.accounts.filter((a) => a.group === "liabilities" || a.group === "credit") as a (a.id)}
                <option value={a.id}>{a.name}</option>
              {/each}
            </select>
          </label>
        </fieldset>
      {/if}

      <label>Sort order <input type="number" bind:value={f.sort_order} /></label>
      <label class="check"><input type="checkbox" bind:checked={f.show_in_list} /> Show in account list</label>
      <label>Notes <textarea rows="2" bind:value={f.notes}></textarea></label>

      {#if error}<p class="err" role="alert">{error}</p>{/if}

      <div class="row">
        {#if account}
          {#if account.status === "open"}
            <button type="button" disabled={busy} onclick={() => void closeAccount()}>Close account</button>
          {:else}
            <button type="button" disabled={busy} onclick={reopen}>Reopen</button>
          {/if}
          <button type="button" disabled={busy} onclick={remove}>Delete</button>
          <button type="button" onclick={() => (dialogState.history = { entity: "account", id: account!.id })}>History…</button>
        {/if}
        <span class="spacer"></span>
        <button type="submit" disabled={busy}>Save</button>
        <button type="button" onclick={() => dialogState.closeAccount()}>Cancel</button>
      </div>
    </form>
  {/if}
</Modal>

<style>
  form {
    display: grid;
    gap: 0.5rem;
  }
  /* minmax(0, …) and min-width: 0 let a long choice (a tax line) shrink
     its control instead of widening the dialog past its edge. */
  label {
    display: grid;
    grid-template-columns: 9rem minmax(0, 1fr);
    align-items: center;
    gap: 0.5rem;
  }
  label > input,
  label > select,
  label > textarea {
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
  }
  label.check {
    display: block;
  }
  label.check > input {
    width: auto;
  }
  .inline {
    display: flex;
    gap: 0.25rem;
  }
  .inline {
    min-width: 0;
  }
  .inline input {
    flex: 1;
    min-width: 0;
  }
  fieldset {
    display: grid;
    gap: 0.5rem;
    min-width: 0;
  }
  .row {
    display: flex;
    gap: 0.5rem;
  }
  .spacer {
    flex: 1;
  }
  .err {
    color: var(--bad);
    margin: 0;
  }
</style>
