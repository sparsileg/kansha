<script lang="ts">
  import { completeDate, datePattern, displayDate } from "../format/date";
  import { onDestroy, untrack } from "svelte";
  import { call, commands } from "../api";
  import { amountLabels } from "../register/columns";
  import { entryDrafts } from "../register/entrydrafts";
  import {
    PRESETS,
    WEEKDAYS,
    buildFields,
    byScheduleUse,
    canAverage,
    draftFromFields,
    emptyLine,
    newScheduleDraft,
    type ScheduleDraft,
  } from "../schedule/form";
  import { tabFills } from "../register/tabfills";
  import { confirmState } from "../state/confirm.svelte";
  import { dialogState } from "../state/dialogs.svelte";
  import { listsState } from "../state/lists.svelte";
  import { scheduleState } from "../state/schedule.svelte";
  import { statusState } from "../state/status.svelte";
  import type { Account, ScheduleFields, ScheduleId } from "../types/bindings";
  import Modal from "./Modal.svelte";
  import TagPicker, { tagsSettled } from "./TagPicker.svelte";
  import TargetCombo from "./TargetCombo.svelte";

  let {
    id,
    fields,
    start,
  }: { id: ScheduleId | null; fields: ScheduleFields | null; start: string | null } = $props();

  const init = untrack(() => ({ id, fields, start }));
  let d = $state<ScheduleDraft>(
    init.fields
      ? draftFromFields(
          structuredClone($state.snapshot(init.fields)),
          init.fields.payee === null ? "" : (listsState.payee(init.fields.payee)?.name ?? ""),
        )
      : newScheduleDraft(null, init.start ?? listsState.today),
  );
  let error = $state<string | null>(null);
  let busy = $state(false);

  const editing = init.id !== null;
  const nextDue = init.id === null ? null : (scheduleState.row(init.id)?.due_date ?? null);
  const payeeNames = () => listsState.payees.filter((p) => !p.hidden).map((p) => p.name);
  const payeeListId = `sched-payees-${Math.random().toString(36).slice(2)}`;
  /** One line: its memo is the transaction memo, as in the register. */
  const single = $derived(d.lines.length === 1);
  /** The amount comes from past payments (REC-065), so it is not typed. */
  const averaging = $derived(d.amountKind === "average");
  /** A typed estimate is kept only where it was (REC-060, 0.7.43). */
  const typedEstimate = init.fields?.amount_type === "estimated" && init.fields.average_of == null;
  /** Already averaging: its amount is the current average. */
  const wasAveraging = init.fields?.average_of != null;
  const mainAccount = $derived(d.account === "" ? undefined : Number(d.account));
  /** The type list's names for the main account's two directions. */
  const labels = $derived(amountLabels(mainAccount === undefined ? undefined : listsState.account(mainAccount)));
  /** What an averaged amount averages, named for the type: "payments", "charges", … */
  const past = $derived(d.direction === "deposit" ? labels.ins : labels.outs);
  /** Investment accounts take cash in or out, never a split, and not with linked cash (INV-300). */
  const schedulable = (a: Account) => a.investment === null || a.investment.cash_mode !== "linked";
  /** Accounts most used by existing schedules first. */
  const accountChoices = $derived(
    byScheduleUse(
      listsState.accounts.filter((a) => schedulable(a) && (a.status === "open" || String(a.id) === d.account)),
      scheduleState.rows,
    ),
  );
  const mainIsInvestment = $derived(
    mainAccount !== undefined && listsState.account(mainAccount)?.investment != null,
  );
  /** A transfer line into an investment account ("a:<id>"). */
  const toInvestment = (target: string) =>
    target.startsWith("a:") && listsState.account(Number(target.slice(2)))?.investment != null;
  const monthly = $derived(["monthly", "quarterly", "twice_yearly"].includes(d.preset));
  const usesEvery = $derived(
    ["daily", "weekly", "monthly", "last_day", "nth_weekday", "yearly"].includes(d.preset),
  );
  const everyUnit = $derived(
    { daily: "days", weekly: "weeks", yearly: "years" }[d.preset as string] ?? "months",
  );

  /** Something typed here is not saved. */
  const opened = JSON.stringify(untrack(() => $state.snapshot(d)));
  const changed = () => JSON.stringify($state.snapshot(d)) !== opened;
  onDestroy(entryDrafts.watch(() => (changed() ? "a schedule" : null)));

  /** Esc or ×: asks first when something would be lost. */
  async function leave() {
    if (changed() && !(await confirmState.askDelete("Close without saving this schedule?"))) return;
    dialogState.schedule = undefined;
  }

  async function save() {
    if (busy) return;
    // A tag typed in New tag… and left by clicking Save is still being
    // made (#67).
    busy = true;
    try {
      await tagsSettled();
    } finally {
      busy = false;
    }
    const built = buildFields(d, listsState.today, past);
    if (!built.ok) {
      error = built.error;
      return;
    }
    busy = true;
    error = null;
    try {
      if (init.id === null) await call(commands.scheduleCreate(built.fields, built.payeeName));
      else await call(commands.scheduleUpdate(init.id, built.fields, built.payeeName));
      // Stored: the dialog goes first, so no second Save stores it again.
      dialogState.schedule = undefined;
      const note = built.payeeName ? await listsState.refreshPayees() : null;
      await scheduleState.changed();
      if (note !== null) statusState.show(note);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (init.id === null) return;
    const ok = await confirmState.askDelete(
      "Delete this schedule? Transactions it already entered stay.",
    );
    if (!ok) return;
    try {
      await call(commands.scheduleDelete(init.id));
      await scheduleState.changed();
      dialogState.schedule = undefined;
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }
</script>

<Modal help="scheduled/make-a-schedule"
  title={editing ? "Edit scheduled transaction" : "New scheduled transaction"}
  wide
  onclose={() => void leave()}
>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void save();
    }}
  >
    <div class="grid">
      <label>
        Account
        <select bind:value={d.account}>
          <option value="">(choose)</option>
          {#each accountChoices as a (a.id)}
            <option value={String(a.id)}>{a.name}</option>
          {/each}
        </select>
      </label>
      <label>
        Payee
        <input list={payeeListId} autocomplete="off" bind:value={d.payee} use:tabFills={{ names: payeeNames, take: (n) => (d.payee = n) }} placeholder="Choose or type a new payee" />
        <datalist id={payeeListId}>
          {#each listsState.payees.filter((p) => !p.hidden) as p (p.id)}<option value={p.name}></option>{/each}
        </datalist>
      </label>
      <label>
        Memo
        <input bind:value={d.memo} />
      </label>
      <label>
        Transaction type
        <select bind:value={d.direction}>
          <option value="payment">{labels.out}</option>
          <option value="deposit">{labels.in}</option>
        </select>
      </label>
    </div>

    <fieldset>
      <legend>Amount and category</legend>
      <div class="kind">
        <label>
          Amount
          <select bind:value={d.amountKind}>
            <option value="fixed">Fixed</option>
            <option value="average" disabled={!canAverage(d)}>Average of past {past}</option>
            {#if typedEstimate}<option value="estimate">Estimate (confirm each time)</option>{/if}
          </select>
        </label>
        {#if averaging}
          <span class="average">
            of the last
            <input class="count" inputmode="numeric" aria-label={`${past[0].toUpperCase()}${past.slice(1)} to average`} bind:value={d.averageOf} />
            {past}; 0.00 until the first
          </span>
        {/if}
      </div>
      <div class="line head" class:one={single} aria-hidden="true">
        <span>Amount</span><span>Category or transfer</span>{#if !single}<span>Memo</span>{/if}<span>Tag</span><span></span>
      </div>
      {#each d.lines as line, i (i)}
        <div class="line" class:one={single}>
          <input
            class="amt"
            aria-label={`Line ${i + 1} amount`}
            inputmode="decimal"
           
            value={averaging && !wasAveraging ? "" : line.amount}
            placeholder={averaging ? "Average" : undefined}
            readonly={averaging}
            title={averaging ? `The average of past ${past}, set on save` : undefined}
            oninput={(e) => (line.amount = e.currentTarget.value)}
          />
          <TargetCombo bind:value={line.target} excludeAccount={mainAccount} allowInvestment={!mainIsInvestment && single} newKind={d.direction === "deposit" ? "income" : "expense"} label={`Line ${i + 1} category`} />
          {#if !single}<input aria-label={`Line ${i + 1} memo`} bind:value={line.memo} />{/if}
          <!-- A cash in or out on an investment account has no tags. -->
          {#if !mainIsInvestment && !toInvestment(line.target)}<TagPicker bind:value={line.tag} label={`Line ${i + 1} tag`} />{:else}<span></span>{/if}
          <span class="end">
            {#if d.lines.length > 1}
              <button type="button" aria-label={`Remove line ${i + 1}`} onclick={() => d.lines.splice(i, 1)}>×</button>
            {/if}
            {#if i === d.lines.length - 1 && !mainIsInvestment}
              <button type="button" class="split" aria-label="Split" disabled={averaging} title={averaging ? "An average has a single category" : "Split into another category"} onclick={() => d.lines.push(emptyLine())}>
                <svg viewBox="0 0 16 16" width="14" height="14" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"><path d="M8 14V8M8 8L3 2M8 8l5-6M3 2v3M3 2h3M13 2v3M13 2h-3" /></svg>
                Split
              </button>
            {/if}
          </span>
        </div>
      {/each}
      <p class="note">The scheduled amount is the sum of the lines. A line going the other way from the transaction type (a paycheck deduction) takes a leading -.</p>
    </fieldset>

    <fieldset>
      <legend>Scheduling</legend>
      <div class="grid">
        <label>
          Frequency
          <select bind:value={d.preset}>
            {#each PRESETS as [v, label] (v)}<option value={v}>{label}</option>{/each}
          </select>
        </label>
        {#if usesEvery}
          <label>
            Every ({everyUnit})
            <input inputmode="numeric" bind:value={d.every} />
          </label>
        {/if}
        {#if monthly || d.preset === "twice_monthly"}
          <label>
            Day of month
            <input inputmode="numeric" bind:value={d.day1} />
          </label>
        {/if}
        {#if d.preset === "twice_monthly"}
          <label>
            and day
            <input inputmode="numeric" bind:value={d.day2} />
          </label>
        {/if}
        {#if d.preset === "nth_weekday"}
          <label>
            Week
            <select bind:value={d.weekOfMonth}>
              <option value="1">First</option>
              <option value="2">Second</option>
              <option value="3">Third</option>
              <option value="4">Fourth</option>
              <option value="-1">Last</option>
            </select>
          </label>
          <label>
            Weekday
            <select bind:value={d.weekday}>
              {#each WEEKDAYS as w, i (w)}<option value={String(i + 1)}>{w}</option>{/each}
            </select>
          </label>
        {/if}
        <label>
          <!-- An existing schedule's series starts where it did; a later
               date here moves the next due date to it or after. -->
          {editing ? "Started" : "First due on or after"}
          <input bind:value={d.start} placeholder={datePattern()} onblur={() => (d.start = completeDate(d.start, listsState.today))} />
        </label>
        {#if nextDue}<span class="next">Next due {displayDate(nextDue)}</span>{/if}
      </div>
      <!-- A weekend rule (REC-050) is no longer offered; one already
           set is kept. -->
      <div class="row">
        <label>
          End
          <select bind:value={d.endKind}>
            <option value="never">Never</option>
            <option value="on_date">On a date</option>
            <option value="after_count">After a number of occurrences</option>
          </select>
        </label>
        {#if d.endKind === "on_date"}
          <label>End date <input bind:value={d.endDate} placeholder={datePattern()} onblur={() => (d.endDate = completeDate(d.endDate, listsState.today))} /></label>
        {:else if d.endKind === "after_count"}
          <label># left <input inputmode="numeric" bind:value={d.count} /></label>
        {/if}
        <label>
          Remind days before due
          <input inputmode="numeric" bind:value={d.remindDays} />
        </label>
        <label>
          Mode
          <select bind:value={d.mode}>
            <option value="remind">Remind me</option>
            <option value="auto" disabled={averaging}>Enter automatically (flag for review)</option>
          </select>
        </label>
      </div>
    </fieldset>

    {#if editing}
      <p class="note">Changes apply to this and all future occurrences. Entered ones stay as they are.</p>
    {/if}
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <div class="buttons">
      {#if editing}<button type="button" onclick={remove}>Delete…</button>{/if}
      <span class="spacer"></span>
      <button type="submit" disabled={busy}>Save</button>
      <button type="button" onclick={() => (dialogState.schedule = undefined)}>Cancel</button>
    </div>
  </form>
</Modal>

<style>
  form {
    display: grid;
    gap: 0.75rem;
  }
  fieldset {
    border: 1px solid var(--line-soft);
    border-radius: 4px;
    display: grid;
    gap: 0.5rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(11rem, 1fr));
    gap: 0.5rem;
  }
  /* End, Remind, and Mode on one line. */
  .row {
    display: flex;
    gap: 0.5rem;
    align-items: end;
  }
  .row > label {
    flex: 1 1 0;
    min-width: 0;
  }
  .row select,
  .row input {
    width: 100%;
    min-width: 0;
  }
  label {
    display: grid;
    gap: 0.15rem;
    font-size: var(--fs-register);
  }
  .kind {
    display: flex;
    gap: 0.4rem;
    align-items: end;
  }
  .average {
    display: flex;
    gap: 0.4rem;
    align-items: center;
    font-size: var(--fs-register);
    padding-bottom: 0.2rem;
  }
  .average .count {
    width: 3rem;
    text-align: right;
  }
  .line {
    display: grid;
    grid-template-columns: 7rem minmax(10rem, 1.4fr) minmax(6rem, 1fr) 7rem 6.5rem;
    gap: 0.4rem;
    align-items: center;
  }
  .line.one {
    grid-template-columns: 7rem minmax(10rem, 1.4fr) 7rem 6.5rem;
  }
  .line.head {
    font-size: var(--fs-header);
    opacity: 0.7;
  }
  .amt {
    text-align: right;
    min-width: 0;
  }
  .end {
    display: flex;
    gap: 0.25rem;
    justify-content: flex-end;
  }
  .split {
    display: inline-flex;
    gap: 0.25rem;
    align-items: center;
  }
  .buttons {
    display: flex;
    gap: 0.5rem;
  }
  .spacer {
    flex: 1;
  }
  .note {
    opacity: 0.7;
    margin: 0;
  }
  .err {
    color: var(--bad);
    margin: 0;
  }
</style>
