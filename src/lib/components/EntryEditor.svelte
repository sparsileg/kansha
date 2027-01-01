<script lang="ts">
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { DECLINED, call, commands, withConfirmation } from "../api";
  import { completeDate, displayDate, parseDate, reformatDate } from "../format/date";
  import { followDateFormat } from "../format/followdate.svelte";
  import {
    formatMoney,
    isAmountSum,
    isForeignAmount,
    isZeroMoney,
    notAnAmount,
    parseMoney,
  } from "../format/money";
  import { amountLabels } from "../register/columns";
  import { RETIREMENT_TO_DAF } from "../invest/form";
  import {
    SPLIT,
    buildEntry,
    dateFieldKey,
    draftFromEntry,
    emptySplit,
    isBlank,
    withNote,
    newDraft,
    setAmountField,
    setSplitTag,
    splitCleared,
    splitFromLine,
    splitParts,
    splitTagValue,
    type Draft,
  } from "../register/draft";
  import { type KeptDraft, entryDrafts } from "../register/entrydrafts";
  import { isDeleting } from "../register/tabfills";
  import { bookSettings } from "../state/booksettings.svelte";
  import { confirmState } from "../state/confirm.svelte";
  import { dateFormatState } from "../state/dateformat.svelte";
  import { listsState } from "../state/lists.svelte";
  import { transactionChanged } from "../state/refresh";
  import { registerState } from "../state/register.svelte";
  import { scheduleState } from "../state/schedule.svelte";
  import { statusState } from "../state/status.svelte";
  import type { AccountId, Entry, OccurrenceView, Payee } from "../types/bindings";
  import { SPLIT_ICON } from "../shell/icons";
  import TagPicker, { tagsSettled } from "./TagPicker.svelte";
  import TargetCombo from "./TargetCombo.svelte";
  import { entryDing } from "../sound";

  /** `null` = the new-entry row; otherwise edit this transaction in place. */
  let {
    txn = null,
    account,
    split = false,
    line = null,
    ondone,
  }: {
    txn?: number | null;
    account: AccountId;
    /** Edit with the split lines open (context menu Split, REG-080). */
    split?: boolean;
    /** The split line a search matched, marked (#82). */
    line?: number | null;
    ondone?: (saved: boolean) => void;
  } = $props();
  const labels = $derived(amountLabels(listsState.accountById.get(account)));

  let d = $state<Draft>(newDraft(listsState.today));
  let error = $state<string | null>(null);
  let busy = $state(false);
  let status = $state<string | null>(null);
  let suggestions = $state<Payee[]>([]);
  let remainder = $state<string | null>(null);
  /** The split line `prefill` filled, and what it holds, while the user
   * has not changed it: it follows the other lines and the total (#74). */
  let auto = $state<{ line: number; value: string } | null>(null);
  let refillSeq = 0;
  let dateInput: HTMLInputElement;
  let seq = 0;
  let formEl: HTMLFormElement | undefined;
  /** The draft as loaded, to tell an untouched edit from a changed one. */
  let original = "";
  /** The memo a scheduled transaction put in this new entry, if any: a
   * currency note replaces it rather than following it. */
  let recalledMemo = "";
  /** A new entry as filled in for the user, before any change ("" when
   * nothing was): left so, it is not something typed. */
  let filledIn = "";
  /** The split line a search matched, marked until the edit closes. */
  let found = $state<number | null>(null);

  const listId = `payees-${Math.random().toString(36).slice(2)}`;
  const isSplit = $derived(d.category === SPLIT);
  /** `n` in Num fills the next check number, in checking only (#111). */
  const isChecking = $derived(listsState.accountById.get(account)?.account_type === "checking");
  /** Kind for a category typed here that does not exist yet. */
  const newKind = $derived(d.deposit.trim() ? "income" : "expense");
  /** The scheduled occurrence this new entry will record as entered. */
  let occ = $state<{ schedule: number; due: string } | null>(null);

  // Typing not saved yet (REG-030): kept when this row goes away (another
  // account, view, or filter) and put back when it is drawn again.

  const asText = () => JSON.stringify($state.snapshot(d));

  /** This row holds something typed that is not saved. */
  function changed(): boolean {
    if (txn !== null) return original !== "" && asText() !== original;
    return !isBlank(d) && asText() !== filledIn;
  }

  function current(): KeptDraft {
    return $state.snapshot({ draft: d, original, occ, recalledMemo, auto, format: dateFormatState.value }) as KeptDraft;
  }

  // Past midnight, a new row nothing was typed in moves on with the date;
  // a date chosen in it stays.
  let offeredDay = untrack(() => listsState.today);
  $effect(() => {
    const now = listsState.today;
    untrack(() => {
      if (txn === null && isBlank(d) && d.date === displayDate(offeredDay)) d.date = displayDate(now);
      offeredDay = now;
    });
  });

  const BACK = "What you typed and had not saved is back.";

  function restore(k: KeptDraft) {
    d = { ...k.draft, date: reformatDate(k.draft.date, k.format, dateFormatState.value, listsState.today) };
    occ = k.occ;
    recalledMemo = k.recalledMemo;
    auto = k.auto;
  }

  const row = untrack(() => ({ account, txn }));
  /** Saved or cancelled: nothing to keep. */
  let finished = false;
  let gone = false;
  const detach = entryDrafts.attach(row.account, row.txn, () => (!finished && changed() ? current() : null));
  // While a save runs, the save decides (see `save`).
  onDestroy(() => {
    gone = true;
    detach(!busy);
  });

  if (row.txn === null) {
    const kept = entryDrafts.take(row.account, null);
    if (kept) {
      restore(kept);
      status = BACK;
    }
  }

  // Settings opens over the register: a date typed keeps its day (SET-030).
  followDateFormat((fix) => {
    d.date = fix(d.date);
    const again = (text: string) => {
      if (text === "") return "";
      const was = JSON.parse(text) as Draft;
      return JSON.stringify({ ...was, date: fix(was.date) });
    };
    original = again(original);
    filledIn = again(filledIn);
  });

  /** Something else is to go in this row. True when nothing typed is
   * lost by it, or the user says to go on. */
  async function mayReplace(by: string): Promise<boolean> {
    if (!changed()) return true;
    if (await confirmState.askDelete(`The entry row holds an entry you have not saved. Replace it with ${by}?`)) return true;
    status = "Your entry is still here, not saved.";
    return false;
  }

  // A scheduled occurrence sent here to be entered: take it as the draft
  // and put the cursor on the amount (REC-110).
  $effect(() => {
    const p = registerState.prefill;
    if (txn !== null || !p || p.entry.account !== account) return;
    registerState.prefill = null;
    untrack(async () => {
      if (await mayReplace("the scheduled transaction")) await applyPrefill(p);
    });
  });

  // New from Reconcile (RCN-080): Date empty for the statement's date,
  // and cleared, so the entry comes back checked.
  $effect(() => {
    const n = registerState.newEntry;
    if (txn !== null || !n || n.account !== account) return;
    registerState.newEntry = null;
    untrack(async () => {
      if (await mayReplace("a new one for Reconcile")) await startFromReconcile();
    });
  });

  async function startFromReconcile() {
    d = { ...newDraft(listsState.today), date: "", cleared: "cleared" };
    auto = null;
    occ = null;
    offered = null;
    filledIn = asText();
    error = null;
    status = "From Reconcile: enter the statement's date; it saves cleared.";
    await tick();
    formEl?.scrollIntoView?.({ block: "nearest" });
    dateInput?.focus();
  }

  async function applyPrefill(p: NonNullable<typeof registerState.prefill>) {
    const name = p.entry.payee ? (listsState.payee(p.entry.payee)?.name ?? "") : "";
    d = draftFromEntry(p.entry, name);
    auto = null;
    occ = { schedule: p.schedule, due: p.due };
    recalledMemo = d.memo;
    filledIn = asText();
    error = null;
    status = "Scheduled transaction: change anything needed (usually the amount), then Enter.";
    await tick();
    const amount = formEl?.querySelector<HTMLInputElement>(d.deposit.trim() ? ".c-dep" : ".c-pay");
    amount?.focus();
    amount?.select();
  }

  onMount(async () => {
    if (txn !== null) {
      try {
        const entry = await call(commands.entryGet(txn, account));
        const name = entry.payee ? (listsState.payee(entry.payee)?.name ?? "") : "";
        d = draftFromEntry(entry, name);
        original = asText();
        const kept = entryDrafts.take(row.account, row.txn);
        if (kept) {
          // Kept against the transaction as it was then.
          const was = JSON.parse(kept.original) as Draft;
          const date = reformatDate(was.date, kept.format, dateFormatState.value, listsState.today);
          if (JSON.stringify({ ...was, date }) === original) restore(kept);
          else error = "This transaction has changed since you edited it: what you had typed and not saved is dropped.";
        }
      } catch (e) {
        error = e instanceof Error ? e.message : String(e);
      }
      // `split` follows registerState.editSplit, so read it before
      // clearing the request.
      const wantSplit = split;
      registerState.editSplit = false;
      found = line;
      registerState.editLine = null;
      if (wantSplit && !error && !isSplit) {
        await startSplit();
        await revealForm();
        return;
      }
    }
    dateInput?.focus();
    dateInput?.select();
    if (txn !== null) await revealForm();
  });

  /** Scroll the whole edit row into view once its lines are drawn: a
   * split near the end of the register grows below the window. */
  async function revealForm() {
    await tick();
    formEl?.scrollIntoView?.({ block: "nearest" });
  }

  // Live split remainder from Rust (TXN-020); latest answer wins.
  $effect(() => {
    if (!isSplit) return;
    const parts = splitParts($state.snapshot(d) as Draft);
    const mine = ++seq;
    if (parts === null) {
      remainder = null;
      return;
    }
    void call(commands.splitRemainder(parts.total, parts.parts)).then(
      (r) => {
        if (mine === seq) remainder = r;
      },
      () => {
        if (mine === seq) remainder = null;
      },
    );
  });

  /** The split remainder from Rust now, not when the effect answers. */
  async function freshRemainder(): Promise<string | null> {
    const parts = splitParts($state.snapshot(d) as Draft);
    if (parts === null) return null;
    try {
      return await call(commands.splitRemainder(parts.total, parts.parts));
    } catch {
      return null;
    }
  }

  /** What the filled-in line must follow: the total and the other lines,
   * as one comparable key (memo or category changes do not count). */
  const refillKey = $derived.by(() => {
    if (!isSplit || auto === null) return null;
    const snap = $state.snapshot(d) as Draft;
    const line = snap.splits[auto.line];
    if (!line || line.amount !== auto.value) return null;
    const others = { ...snap, splits: snap.splits.map((s, j) => (j === auto!.line ? { ...s, amount: "" } : s)) };
    const parts = splitParts(others);
    return parts === null ? null : JSON.stringify([auto.line, parts.total, parts.parts]);
  });

  // The filled-in line is what the others leave, worked out by Rust
  // (#74, TXN-020); nothing is added up here. Latest answer wins.
  $effect(() => {
    const key = refillKey;
    if (key === null) return;
    const [line, total, parts] = JSON.parse(key) as [number, string, string[]];
    const mine = ++refillSeq;
    void call(commands.splitRemainder(total, parts)).then(
      (r) => {
        if (mine !== refillSeq || auto?.line !== line) return;
        const s = d.splits[line];
        if (!s || s.amount !== auto.value) return;
        const value = isZeroMoney(r) || r.startsWith("-") !== total.startsWith("-") ? "" : r.replace(/^-/, "");
        if (value === s.amount) return;
        s.amount = value;
        auto = { line, value };
      },
      () => {
        /* the remainder line shows the problem */
      },
    );
  });

  /** Remove a split line; the filled-in one keeps following its line. */
  function removeSplit(i: number) {
    d.splits = d.splits.filter((_, j) => j !== i);
    if (found !== null) found = found === i ? null : found > i ? found - 1 : found;
    if (auto === null) return;
    if (auto.line === i) auto = null;
    else if (auto.line > i) auto = { ...auto, line: auto.line - 1 };
  }

  function onDateKey(e: KeyboardEvent) {
    if (e.ctrlKey || e.metaKey || e.altKey) return;
    const next = dateFieldKey(e.key, d.date, listsState.today);
    if (next !== null) {
      e.preventDefault();
      d.date = next;
    }
  }

  /** Deleting, not typing: no completion is offered (#76). */
  let completing = false;

  /** Payee as last typed; null after a deletion, which Tab keeps (#178). */
  let typedPayee: string | null = null;

  async function onPayeeInput(e: Event) {
    const typed = d.payee;
    typedPayee = isDeleting(e) ? null : typed;
    const text = typed.trim();
    const input = e.currentTarget as HTMLInputElement;
    completing = (e as InputEvent).inputType?.startsWith("insert") ?? false;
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
    if (d.payee !== typed) return; // typed on meanwhile: a later answer comes
    suggestions = found;
    // Type-ahead (#76): the first match, in its own spelling, with the
    // part not typed selected, so typing on replaces it.
    if (!completing || d.payee !== typed || typed !== typed.trimStart()) return;
    const hit = suggestions.find((p) => p.name.toLowerCase().startsWith(typed.toLowerCase()));
    if (!hit || hit.name.length <= typed.length) return;
    d.payee = hit.name;
    await tick();
    if (document.activeElement === input) input.setSelectionRange(typed.length, hit.name.length);
  }

  /** A visible payee whose name is the text typed, ignoring case. */
  function exactPayee(): Payee | null {
    const name = d.payee.trim().toLowerCase();
    if (!name) return null;
    return (
      suggestions.find((x) => x.name.toLowerCase() === name) ??
      listsState.payees.find((x) => !x.hidden && x.name.toLowerCase() === name) ??
      null
    );
  }

  /** The payee typed: an exact match (any case), else the only one whose
   * name starts with the text (#76), unless the last change was a
   * deletion (#178). Hidden payees are not offered. */
  function matchedPayee(): Payee | null {
    const exact = exactPayee();
    if (exact) return exact;
    const t = d.payee.trim().toLowerCase();
    if (!t || d.payee !== typedPayee) return null;
    const hits = listsState.payees.filter((p) => !p.hidden && p.name.toLowerCase().startsWith(t));
    return hits.length === 1 ? hits[0] : null;
  }

  /** Leaving Payee on a known payee: its own spelling, then the offer of
   * its due scheduled transaction (#76, #77). */
  function onPayeeChange() {
    const p = exactPayee();
    if (!p) return;
    d.payee = p.name;
    void offerScheduled(p);
  }

  /** Tab or Enter on a known payee takes it and moves on (PAY-020, #76). */
  function onPayeeKey(e: KeyboardEvent) {
    if ((e.key !== "Tab" && e.key !== "Enter") || e.shiftKey) return;
    const p = matchedPayee();
    if (!p) return;
    d.payee = p.name;
    if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      (e.currentTarget as HTMLElement)
        .closest("form")
        ?.querySelector<HTMLElement>(".c-pay")
        ?.focus();
    }
    void offerScheduled(p);
  }

  /** Whose offer was last made, so Tab then change does not ask twice. */
  let offered: number | null = null;

  /**
   * A payee with a due scheduled transaction on this account (#77, REC-110):
   * ask whether this is it. Yes fills the entry from the schedule and
   * saving records it entered; No keeps just the name.
   */
  async function offerScheduled(p: Payee) {
    if (txn !== null || occ !== null || offered === p.id) return;
    offered = p.id;
    // Each schedule's next occurrence, however far ahead: not only those
    // in the due list's reminder window (#77).
    let next: OccurrenceView[];
    try {
      next = await call(commands.scheduleNextForPayee(p.id, account));
    } catch {
      return; // the question is a help; the entry goes on without it
    }
    const due = next.filter((v) => v.status === "pending" && v.actionable && !scheduleOnInvestment(v));
    if (due.length === 0 || txn !== null || occ !== null || d.payee !== p.name) return;
    const what = (v: OccurrenceView) =>
      `due ${displayDate(v.date)} for ${formatMoney(v.amount).replace(/^-/, "")}${v.estimated ? " (an estimate)" : ""}`;
    let pick: OccurrenceView | undefined;
    if (due.length === 1) {
      const a = await confirmState.choose(`Is this the scheduled payment to ${p.name} ${what(due[0])}?`, ["Yes", "No"]);
      if (a === "Yes") pick = due[0];
    } else {
      const labels = due.map((v) => what(v).replace(/^due/, "Due"));
      const a = await confirmState.choose(`Is this one of the scheduled payments to ${p.name}?`, [...labels, "None of these"]);
      pick = a === null ? undefined : due[labels.indexOf(a)];
    }
    if (!pick || d.payee !== p.name) return;
    try {
      const entry = await call(commands.schedulePrefill(pick.schedule, pick.nominal));
      await applyPrefill({ entry, schedule: pick.schedule, due: pick.nominal });
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    }
  }

  /** Cash in or out of an investment account is entered from the
   * schedule, not here (REC-110). */
  function scheduleOnInvestment(v: OccurrenceView): boolean {
    const row = scheduleState.row(v.schedule);
    return row !== undefined && scheduleState.movesInvestmentCash(row.schedule.fields);
  }

  function addSplit() {
    d.splits = [...d.splits, emptySplit()];
  }

  /** Amount fields keep whatever is typed; what is not an amount or a
   * sum is refused on leaving the field, and on saving (REG-035). */
  function amountField(field: "payment" | "deposit") {
    return (e: Event & { currentTarget: HTMLInputElement }) => {
      d = setAmountField(d, field, e.currentTarget.value);
      amountChanged();
    };
  }

  function splitAmountInput(i: number) {
    return (e: Event & { currentTarget: HTMLInputElement }) => {
      d.splits[i].amount = e.currentTarget.value;
      amountChanged();
      // Typed in: the line is the user's now.
      if (auto?.line === i) auto = null;
    };
  }

  /** The error an amount field gave, gone once an amount is typed over. */
  let amountError: string | null = null;

  function refuse(message: string): false {
    amountError = message;
    error = message;
    return false;
  }

  function amountChanged() {
    if (amountError !== null && error === amountError) error = null;
    amountError = null;
  }

  /** `=` works the sum out now and is not typed. */
  function sumKey(settle: () => Promise<boolean>) {
    return (e: InputEvent) => {
      if (e.data !== "=") return;
      e.preventDefault();
      void settle();
    };
  }

  /** What a typed sum (REG-035) or foreign amount (REG-036) comes to, with
   * the memo note a foreign amount leaves. Rust does the arithmetic. */
  async function workOut(text: string): Promise<{ amount: string; memo: string }> {
    if (!isForeignAmount(text)) return { amount: await call(commands.amountEval(text)), memo: "" };
    const date = parseDate(d.date, listsState.today);
    if (date === null) throw new Error("Enter a valid date.");
    return call(commands.fxConvert(text, date));
  }

  /**
   * Work out a sum (REG-035) or foreign amount (REG-036) typed in Payment
   * or Deposit and put the result in its place. These fields hold amounts
   * without sign, so a negative result is an error. False (with the error
   * shown) when it cannot be worked out.
   */
  async function settleAmount(field: "payment" | "deposit"): Promise<boolean> {
    const text = d[field];
    const label = field === "payment" ? labels.out : labels.in;
    if (!isAmountSum(text) && !isForeignAmount(text)) {
      const bad = notAnAmount(text);
      if (bad !== null) return refuse(bad);
      if (parseMoney(text)?.startsWith("-")) return refuse(`${label} ${text.trim()}: it cannot be negative.`);
      return true;
    }
    try {
      const r = await workOut(text);
      if (r.amount.startsWith("-") && !isZeroMoney(r.amount)) {
        return refuse(`${label} ${text.trim()} = ${formatMoney(r.amount)}: it cannot be negative.`);
      }
      if (d[field] === text) {
        d = setAmountField(d, field, formatMoney(r.amount));
        // A memo recalled and left as it was gives way to the note.
        const kept = r.memo && d.memo === recalledMemo ? "" : d.memo;
        d.memo = withNote(kept, r.memo);
      }
      return true;
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      return false;
    }
  }

  /** As `settleAmount` for split line `i`; a negative result is the
   * line going the other way, as a typed leading `-` (TXN-020). */
  async function settleSplit(i: number): Promise<boolean> {
    const text = d.splits[i]?.amount ?? "";
    if (!isAmountSum(text) && !isForeignAmount(text)) {
      const bad = notAnAmount(text);
      return bad === null || refuse(bad);
    }
    try {
      const r = await workOut(text);
      if (d.splits[i]?.amount === text) {
        d.splits[i].amount = formatMoney(r.amount);
        d.splits[i].memo = withNote(d.splits[i].memo, r.memo);
      }
      return true;
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
      return false;
    }
  }

  /** Every sum on the form worked out, before a save. */
  async function settleSums(): Promise<boolean> {
    if (!(await settleAmount("payment")) || !(await settleAmount("deposit"))) return false;
    for (let i = 0; i < d.splits.length; i++) if (!(await settleSplit(i))) return false;
    return true;
  }

  /**
   * An empty split amount is offered what is still unassigned, as the
   * magnitude (TXN-020): the whole total on the first line, then what is
   * left after each completed line. Rust computes it; nothing is added up
   * here. Nothing is offered once the split is complete or over-allocated.
   */
  async function prefill(i: number) {
    const s = d.splits[i];
    if (!s || s.amount.trim() !== "") return;
    const parts = splitParts($state.snapshot(d) as Draft);
    if (parts === null) return;
    try {
      const r = await call(commands.splitRemainder(parts.total, parts.parts));
      if (isZeroMoney(r) || r.startsWith("-") !== parts.total.startsWith("-")) return;
      if (d.splits[i] && d.splits[i].amount.trim() === "") {
        const value = r.replace(/^-/, "");
        d.splits[i].amount = value;
        auto = { line: i, value };
      }
    } catch {
      /* the remainder line shows the problem */
    }
  }

  /** Unassigned amount left, in the total's direction. */
  const unassigned = $derived(
    remainder !== null &&
      !isZeroMoney(remainder) &&
      remainder.startsWith("-") === (splitParts($state.snapshot(d) as Draft)?.total.startsWith("-") ?? false),
  );

  /** The lines add up and every line with an amount has a category or
   * transfer account: the split foot offers Enter, not Add line (#79).
   * A line filled with what was left, still without a category, doesn't
   * count as done. */
  const readyToEnter = $derived(
    remainder !== null &&
      isZeroMoney(remainder) &&
      d.splits.every((s) => s.amount.trim() === "" || s.target.trim() !== ""),
  );

  function focusSplit(i: number) {
    formEl
      ?.querySelector<HTMLElement>(`[aria-label="Split ${i + 1} category"]`)
      ?.focus();
  }

  /** Tab out of the last line while amount is left over: open a new line. */
  async function onSplitMemoKey(e: KeyboardEvent, i: number) {
    if (e.key !== "Tab" || e.shiftKey || i !== d.splits.length - 1 || !unassigned) return;
    e.preventDefault();
    addSplit();
    await tick();
    focusSplit(i + 1);
  }

  /** The book's first split line category (#75), while it exists and
   * is shown; else null. */
  function firstSplitTarget(): string | null {
    const id = bookSettings.value.first_split_category;
    if (id == null) return null;
    const cat = listsState.categories.find((c) => c.id === id);
    return cat && !cat.hidden ? `c:${id}` : null;
  }

  /** Line `i`'s amount, focused with its text selected to type over. */
  function focusSplitAmount(i: number) {
    const el = formEl?.querySelector<HTMLInputElement>(`[aria-label="Split ${i + 1} amount"]`);
    el?.focus();
    el?.select();
  }

  /** Open two split lines. With a first split line category set (#75) it
   * takes line 1, `chosen` moves to line 2, and the cursor goes to line
   * 1's amount; otherwise `chosen` takes line 1. Line 1 is offered the
   * whole amount. */
  async function openSplit(chosen: string) {
    const lead = firstSplitTarget();
    // The line's own memo and tags go with its category (TAG-030).
    const first = { ...splitFromLine($state.snapshot(d) as Draft), target: chosen };
    d.lineMemo = "";
    d.lineTags = [];
    d.category = SPLIT;
    d.splits =
      lead !== null && lead !== chosen
        ? [{ ...emptySplit(), target: lead }, first]
        : [first, emptySplit()];
    await tick();
    await prefill(0);
    if (lead !== null && lead !== chosen) focusSplitAmount(0);
    else focusSplit(0);
  }

  /** The Split button: the category chosen so far goes into the split. */
  async function startSplit() {
    if (isSplit) return;
    await openSplit(d.category);
  }

  /** --Split-- chosen in Category. */
  async function onCategoryChange() {
    if (d.category === SPLIT && d.splits.length === 0) await openSplit("");
  }

  /** The warnings and the save confirmation the settings ask for
   * (REG-130, REG-140, REG-150, REG-160). A scheduled item is not warned about its
   * date: it is due when it is. */
  async function confirmSave(entry: Entry): Promise<boolean> {
    const notes: string[] = [];
    if (!occ) {
      const found = await call(commands.entryWarnings(entry, txn));
      if (found.includes("out_of_date")) {
        notes.push("The date is more than 30 days past or ahead.");
      }
      if (found.includes("check_reused")) {
        notes.push(`Check number ${entry.check_num.trim()} is already used in this account.`);
      }
      if (found.includes("uncategorized")) {
        notes.push("A line is in Uncategorized.");
      }
      if (found.includes("retirement_to_daf")) {
        notes.push(RETIREMENT_TO_DAF);
      }
    }
    if (txn !== null && bookSettings.value.confirm_save_change) {
      notes.push("Save the changes to this transaction?");
    } else if (notes.length > 0) {
      notes.push("Save anyway?");
    }
    return notes.length === 0 || (await confirmState.ask(notes.join(" ")));
  }

  /** `n` or `N` alone in Num becomes the account's next check number
   * (#111); with no number yet the cell is emptied, with a note, and
   * this answers false so a save stops for the number to be typed. */
  async function fillCheckNumber(): Promise<boolean> {
    if (!isChecking || !/^[nN]$/.test(d.check_num.trim())) return true;
    let next: string | null;
    try {
      next = await call(commands.nextCheckNumber(account));
    } catch {
      return true; // the n stays; it can be typed over
    }
    if (!/^[nN]$/.test(d.check_num.trim())) return true; // typed over meanwhile
    d.check_num = next ?? "";
    if (next !== null) return true;
    status = "No check number yet: type the first one.";
    return false;
  }

  async function save(e?: Event) {
    e?.preventDefault();
    if (busy) return; // Enter again (on a select) while saving
    // A tag typed in New tag… and left by clicking Save is still being
    // made (#67).
    busy = true;
    try {
      await tagsSettled();
    } finally {
      busy = false;
    }
    error = null;
    if (txn === null && isBlank(d)) return; // Enter on an empty new row
    // Enter on an untouched edit writes nothing; it just moves on.
    if (txn !== null && original !== "" && JSON.stringify($state.snapshot(d)) === original) {
      finished = true;
      ondone?.(true);
      return;
    }
    status = null;
    // Busy from here to the end: a second Enter while a sum or the split
    // remainder is worked out must not save twice.
    busy = true;
    let saved = false;
    try {
      if (!(await settleSums())) return;
      if (!(await fillCheckNumber())) return;
      const built = buildEntry($state.snapshot(d) as Draft, account, listsState.today, labels);
      if (!built.ok) {
        error = built.error;
        return;
      }
      // A sum just worked out may not have reached the live remainder yet.
      if (isSplit) remainder = await freshRemainder();
      if (isSplit && (remainder === null || !isZeroMoney(remainder))) {
        error = `Split lines must add up to the total${
          remainder !== null ? ` (remainder ${formatMoney(remainder)})` : ""
        }.`;
        return;
      }
      if (!(await confirmSave(built.entry))) return;
      const name = built.payeeName;
      let savedId: number = txn ?? -1;
      if (txn === null && occ) {
        const entered = await call(
          commands.scheduleEnter(
            occ.schedule,
            occ.due,
            { date: null, amount: null, entry: built.entry },
            name,
            false,
          ),
        );
        savedId = entered.txn;
      } else if (txn === null) {
        savedId = await call(commands.entryCreate(built.entry, name));
      } else {
        const id = txn;
        const done = await withConfirmation(
          (c) => commands.entryUpdate(id, built.entry, name, c),
          confirmState.ask,
        );
        if (done === DECLINED) return;
      }
      // Stored. First this row lets go of it: whatever fails after this,
      // another Enter must not store it again.
      saved = true;
      const scheduled = occ !== null;
      if (txn === null) {
        // Ready for the next one; keep the date for fast entry.
        status = `Saved ${displayDate(built.entry.date)} ${name} ${formatMoney(built.entry.amount)}`;
        d = newDraft(listsState.today, built.entry.date);
        occ = null;
        auto = null;
        recalledMemo = "";
        filledIn = "";
        offered = null;
        remainder = null;
      } else {
        finished = true;
      }
      entryDing();
      const note = name ? await listsState.refreshPayees() : null;
      if (!gone) {
        registerState.selected = savedId;
        registerState.reveal = savedId;
      }
      // A new entry changes no schedule; one entered from a reminder, or
      // an edited one, can (REC-160).
      if (scheduled || txn !== null) await transactionChanged();
      else await registerState.refresh();
      if (note !== null) {
        if (txn === null) status = note;
        else statusState.show(note);
      }
      if (gone) {
        if (txn !== null && registerState.editing === txn) registerState.editing = null;
        return;
      }
      if (txn === null) {
        await tick();
        // Keep the saved row fully in view, even as this row's height
        // changes (the grid re-applies it on resize).
        registerState.reveal = savedId;
        dateInput?.focus();
        dateInput?.select();
      }
      ondone?.(true);
    } catch (err) {
      error =
        (err instanceof Error ? err.message : String(err)) || "Save failed.";
    } finally {
      busy = false;
      // This row went away meanwhile and the entry was not stored.
      if (gone && !saved && changed()) entryDrafts.keep(row.account, row.txn, current());
    }
  }

  function cancel() {
    error = null;
    occ = null;
    offered = null;
    status = null;
    if (txn === null) {
      d = newDraft(listsState.today);
      auto = null;
      recalledMemo = "";
      filledIn = "";
      remainder = null;
    } else {
      finished = true;
    }
    ondone?.(false);
  }

  function onkeydown(e: KeyboardEvent) {
    // A text input submits the form on Enter by itself; a select does not.
    if (e.key === "Enter" && e.target instanceof HTMLSelectElement) {
      e.preventDefault();
      void save();
      return;
    }
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      cancel();
    }
  }

  /** Focus the date field (used by the grid's "new entry" shortcut). */
  export function focus() {
    dateInput?.focus();
    dateInput?.select();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<form class="entry" class:editing={txn !== null} data-tour={txn === null ? "entry" : undefined} onsubmit={save} {onkeydown} bind:this={formEl}>
  {#if isSplit && !registerState.descending}{@render splitPanel()}{/if}
  <div class="cells">
    <input class="c-date" aria-label="Date" placeholder="Date" bind:this={dateInput} bind:value={d.date} onkeydown={onDateKey} onblur={() => (d.date = completeDate(d.date.trim(), listsState.today))} />
    <input class="c-num" aria-label="Num" placeholder="Num" bind:value={d.check_num}
      oninput={(e) => {
        // n or N alone becomes the next check number at once (REG-145).
        d.check_num = e.currentTarget.value;
        void fillCheckNumber();
      }} />
    <input class="c-payee" aria-label="Payee" placeholder="Payee" list={listId} autocomplete="off" bind:value={d.payee} oninput={onPayeeInput} onchange={onPayeeChange} onkeydown={onPayeeKey} />
    <datalist id={listId}>{#each suggestions as p (p.id)}<option value={p.name}></option>{/each}</datalist>
    <input class="c-pay num" aria-label={labels.out} placeholder={labels.out} inputmode="decimal" value={d.payment} onbeforeinput={sumKey(() => settleAmount("payment"))} oninput={amountField("payment")} onblur={() => void settleAmount("payment")} />
    <input class="c-dep num" aria-label={labels.in} placeholder={labels.in} inputmode="decimal" value={d.deposit} onbeforeinput={sumKey(() => settleAmount("deposit"))} oninput={amountField("deposit")} onblur={() => void settleAmount("deposit")} />
    <div class="c-cat">
      <TargetCombo bind:value={d.category} excludeAccount={account} allowSplit placeholder="Category" newKind={newKind} onchange={onCategoryChange} />
    </div>
    <TagPicker class="c-tag" bind:value={d.tag} empty="Tag" />
    <input class="c-memo" aria-label="Memo" placeholder="Memo" bind:value={d.memo} />
    <span class="c-clr">{d.cleared === "cleared" ? "c" : d.cleared === "reconciled" ? "R" : ""}</span>
    <span class="c-actions">
      <button
        type="button"
        class="icon"
        aria-label="Split"
        title={isSplit ? "The split lines are open" : "Split this transaction"}
        disabled={isSplit || busy}
        onclick={() => void startSplit()}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true"><path d={SPLIT_ICON} /></svg>
      </button>
      <button type="submit" disabled={busy}>{txn === null ? "Enter" : "Save"}</button>
      <button type="button" onclick={cancel}>Cancel</button>
    </span>
  </div>

  {#snippet splitPanel()}
    <div class="split" role="group" aria-label="Split lines">
      <div class="split-title">
        Split of {d.payment.trim() ? `${labels.out.toLowerCase()} ${d.payment}` : d.deposit.trim() ? `${labels.in.toLowerCase()} ${d.deposit}` : "the total above"}: give each part a category or transfer account and an amount. Type a part going the other way (a paycheck deduction) with a leading -; each new line offers what is left.
      </div>
      <div class="split-line split-head" aria-hidden="true">
        <span>Category or transfer account</span><span class="num">Amount</span><span>Tag</span><span>Memo</span><span title="Cleared in the other account (transfer lines)">Clr</span><span></span>
      </div>
      {#each d.splits as s, i (i)}
        <div class="split-line" class:found={found === i} role="group" aria-label={`Split line ${i + 1}`} aria-current={found === i ? "true" : undefined} title={found === i ? "Matches the search" : undefined} onfocusin={() => prefill(i)}>
          <TargetCombo bind:value={s.target} excludeAccount={account} newKind={newKind} label={`Split ${i + 1} category`} />
          <input aria-label={`Split ${i + 1} amount`} class="num" inputmode="decimal" value={s.amount} onbeforeinput={sumKey(() => settleSplit(i))} oninput={splitAmountInput(i)} onblur={() => void settleSplit(i)} />
          <select aria-label={`Split ${i + 1} tag`} value={splitTagValue(s)} onchange={(e) => (d.splits[i] = setSplitTag(s, e.currentTarget.value))}>
            <option value="">—</option>
            {#each listsState.tags.filter((t) => !t.hidden || s.tags.includes(t.id)) as t (t.id)}
              <option value={String(t.id)}>{t.name}</option>
            {/each}
          </select>
          <input aria-label={`Split ${i + 1} memo`} bind:value={s.memo} onkeydown={(e) => onSplitMemoKey(e, i)} />
          <!-- A transfer line's cleared mark belongs to the other account: set there or by reconciling it. -->
          <span class="c-clr" aria-label={`Split ${i + 1} cleared`}>{splitCleared(s)}</span>
          <button type="button" tabindex="-1" aria-label={`Remove split ${i + 1}`} onclick={() => removeSplit(i)}>×</button>
        </div>
      {/each}
      <div class="split-foot">
        <!-- Lines that add up, each with a category: the next step is entering it (#79). -->
        {#if readyToEnter}
          <button type="submit" disabled={busy}>{txn === null ? "Enter" : "Save"}</button>
        {:else}
          <button type="button" onclick={addSplit}>Add line</button>
        {/if}
        <span class="rem" class:ok={remainder !== null && isZeroMoney(remainder)}>
          Remainder: {remainder === null ? "—" : `${isZeroMoney(remainder) ? "✓" : "✗"} ${formatMoney(remainder)}`}
        </span>
      </div>
    </div>
  {/snippet}

  {#if isSplit && registerState.descending}{@render splitPanel()}{/if}
  {#if txn === null}
    <!-- Always one line tall, so a message appearing never resizes the row. -->
    <div class="msg" class:err={error} class:ok={!error && status} role={error ? "alert" : "status"}>{error ?? status ?? ""}</div>
  {:else if error}
    <div class="err" role="alert">{error}</div>
  {/if}
</form>

<style>
  .entry {
    border-top: 1px solid var(--line-soft);
    padding: 0.25rem 0;
    background: var(--entry-bg);
  }
  .entry.editing {
    background: var(--edit-bg);
  }
  .cells {
    display: grid;
    grid-template-columns: var(--cols);
    gap: 2px var(--col-gap);
    align-items: center;
    padding-right: var(--gap-r, 0.5rem);
  }
  input,
  select {
    min-width: 0;
    width: 100%;
    box-sizing: border-box;
    font: inherit;
  }
  .num {
    text-align: right;
  }
  .c-actions {
    display: flex;
    gap: 2px;
  }
  .icon {
    display: inline-flex;
    align-items: center;
    padding-inline: 0.3rem;
  }
  .icon svg {
    width: 1rem;
    height: 1rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .split {
    margin: 0.25rem 0 0.25rem 4rem;
    display: grid;
    gap: 2px;
    max-width: 54rem;
  }
  .split-line {
    display: grid;
    grid-template-columns: 2fr 8rem 7rem 2fr 2rem 2rem;
    align-items: center;
    gap: 2px var(--col-gap);
  }
  /* A search match: a ring, not a color alone (#82). */
  .split-line.found {
    outline: 2px solid var(--fg);
    outline-offset: 2px;
  }
  .split-title {
    font-size: var(--fs-register);
    opacity: 0.85;
  }
  .split-head {
    font-size: var(--fs-header);
    font-weight: 600;
    opacity: 0.85;
  }
  .split-foot {
    display: flex;
    gap: 1rem;
    align-items: center;
  }
  .rem {
    color: var(--bad);
  }
  .rem.ok {
    color: var(--good);
  }
  .err {
    color: var(--bad);
    padding: 0.15rem 0.25rem;
  }
  .msg {
    min-height: 1.4em;
    padding: 0.15rem 0.25rem;
  }
  .ok {
    color: var(--good);
    padding: 0.15rem 0.25rem;
  }
</style>
