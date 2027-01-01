// The register's entry row as plain data, and its conversion to and from
// the IPC `Entry`. Pure: no IPC, no Svelte, no money arithmetic (amounts
// are parsed and signed by string operations in `format/money`). Covered
// by Vitest (TEST-120).

import { applyDateKey, displayDate, parseDate } from "../format/date";
import {
  combinePaymentDeposit,
  isZeroMoney,
  negateMoney,
  parseMoney,
  splitPaymentDeposit,
} from "../format/money";
import type {
  AccountId,
  Cleared,
  Entry,
  EntryLine,
  TagId,
  Target,
} from "../types/bindings";

/** Picker value: "" none, "c:<id>" category, "a:<id>" transfer, "split". */
export type TargetValue = string;

export const SPLIT = "split";

export function targetValue(t: Target): TargetValue {
  return t.kind === "category" ? `c:${t.id}` : `a:${t.id}`;
}

export function parseTargetValue(v: TargetValue): Target | null {
  const m = /^([ca]):(\d+)$/.exec(v);
  if (!m) return null;
  return m[1] === "c"
    ? { kind: "category", id: Number(m[2]) }
    : { kind: "account", id: Number(m[2]) };
}

export interface SplitDraft {
  target: TargetValue;
  /** Typed magnitude; the direction comes from Payment vs Deposit. */
  amount: string;
  memo: string;
  cleared: Cleared;
  tags: TagId[];
}

export interface Draft {
  date: string;
  check_num: string;
  payee: string;
  payment: string;
  deposit: string;
  category: TargetValue;
  /** The tag shown: the first. */
  tag: string;
  /** Further tags, not shown, carried through unchanged (TAG-030). */
  moreTags: TagId[];
  memo: string;
  notes: string;
  cleared: Cleared;
  /** Carried through a simple (one-line) entry unchanged. */
  lineCleared: Cleared;
  /** That line's own memo and tags, not shown, carried the same way. */
  lineMemo: string;
  lineTags: TagId[];
  splits: SplitDraft[];
}

export function newDraft(today: string, date?: string): Draft {
  return {
    date: displayDate(date ?? today),
    check_num: "",
    payee: "",
    payment: "",
    deposit: "",
    category: "",
    tag: "",
    moreTags: [],
    memo: "",
    notes: "",
    cleared: "unmarked",
    lineCleared: "unmarked",
    lineMemo: "",
    lineTags: [],
    splits: [],
  };
}

function unsigned(canonical: string): string {
  return canonical.startsWith("-") ? canonical.slice(1) : canonical;
}

/** A split line as typed: its magnitude, with a leading `-` when it goes
 * the other way from the total (a zero total counts as a deposit). */
export function lineText(line: string, total: string): string {
  const opposite =
    !isZeroMoney(line) && line.startsWith("-") !== total.startsWith("-");
  return opposite ? `-${unsigned(line)}` : unsigned(line);
}

export function draftFromEntry(entry: Entry, payeeName: string): Draft {
  const { payment, deposit } = splitPaymentDeposit(entry.amount);
  const d = newDraft("", entry.date);
  d.date = displayDate(entry.date);
  d.check_num = entry.check_num;
  d.payee = payeeName;
  d.payment = payment;
  d.deposit = deposit;
  d.memo = entry.memo;
  d.notes = entry.notes;
  d.cleared = entry.cleared;
  d.tag = entry.tags.length ? String(entry.tags[0]) : "";
  d.moreTags = entry.tags.slice(1);
  if (entry.lines.length === 1) {
    const l = entry.lines[0];
    d.category = targetValue(l.target);
    d.lineCleared = l.cleared;
    // A one-line entry's tag may sit on its line (#70); the Tag box shows
    // it, and saving moves it to the entry's own side. Beside a tag of
    // the entry's own, the line's stay on the line.
    d.lineMemo = l.memo;
    if (!d.tag && l.tags.length) {
      d.tag = String(l.tags[0]);
      d.moreTags = l.tags.slice(1);
    } else {
      d.lineTags = l.tags;
    }
  } else if (entry.lines.length > 1) {
    d.category = SPLIT;
    d.splits = entry.lines.map((l) => ({
      target: targetValue(l.target),
      amount: lineText(l.amount, entry.amount),
      memo: l.memo,
      cleared: l.cleared,
      tags: l.tags,
    }));
  }
  return d;
}

/** A memo with a note added after what it holds (REG-036). */
export function withNote(memo: string, note: string): string {
  return memo.trim() && note ? `${memo.trim()}; ${note}` : memo || note;
}

/** Nothing typed except (possibly) the date: Enter on it is a no-op. */
export function isBlank(d: Draft): boolean {
  return [d.check_num, d.payee, d.payment, d.deposit, d.memo, d.tag].every(
    (v) => v.trim() === "",
  ) && d.category === "";
}

export function emptySplit(): SplitDraft {
  return { target: "", amount: "", memo: "", cleared: "unmarked", tags: [] };
}

/** The split line a one-line entry becomes: its category, and the memo
 * and tags its line held. */
export function splitFromLine(d: Draft): SplitDraft {
  return { ...emptySplit(), target: d.category, memo: d.lineMemo, tags: d.lineTags };
}

/** A split line's tag picker shows its first tag ("" for none). */
export function splitTagValue(s: SplitDraft): string {
  return s.tags.length ? String(s.tags[0]) : "";
}

/** Picking a tag replaces the line's first tag; "—" removes it. Any
 * further tags (from an import) are kept. */
export function setSplitTag(s: SplitDraft, value: string): SplitDraft {
  return { ...s, tags: withFirstTag(value, s.tags.slice(1)) };
}

/** The tag shown, then the further ones. */
function withFirstTag(first: string, more: TagId[]): TagId[] {
  return first ? [Number(first), ...more.filter((t) => t !== Number(first))] : more;
}

/** A transfer line's cleared mark in the other account ("c", "R", or ""),
 * shown read-only: it is set in that account or by reconciling it.
 * Category lines have none. */
export function splitCleared(s: SplitDraft): string {
  if (!s.target.startsWith("a:")) return "";
  return s.cleared === "cleared" ? "c" : s.cleared === "reconciled" ? "R" : "";
}

/** Whether the split direction is a payment (negative) for this draft. */
function isPayment(d: Draft): boolean {
  return d.payment.trim() !== "";
}

/** Signed canonical amount of one split line, or null if not a number.
 * A plain amount goes the total's way; a leading `-` the other way. */
export function splitAmount(d: Draft, s: SplitDraft): string | null {
  return signedLine(s.amount, isPayment(d));
}

/** A typed split line amount signed for a payment (negative) or deposit
 * total; a leading `-` goes the other way. Null if not a number. */
export function signedLine(typed: string, payment: boolean): string | null {
  const m = parseMoney(typed);
  if (m === null) return null;
  const sameWay = payment ? negateMoney(unsigned(m)) : unsigned(m);
  return m.startsWith("-") ? negateMoney(sameWay) : sameWay;
}

/** The entry's signed total, or null. A split with neither Payment nor
 * Deposit typed totals zero (its lines move money between categories or
 * accounts). */
function draftTotal(d: Draft): string | null {
  if (d.category === SPLIT && !d.payment.trim() && !d.deposit.trim()) {
    return "0.00";
  }
  return combinePaymentDeposit(d.payment, d.deposit);
}

/**
 * The arguments for the `split_remainder` command, or null while the
 * total or any part is empty or invalid.
 */
export function splitParts(
  d: Draft,
): { total: string; parts: string[] } | null {
  const total = draftTotal(d);
  if (total === null) return null;
  const parts: string[] = [];
  for (const s of d.splits) {
    if (s.amount.trim() === "") continue;
    const a = splitAmount(d, s);
    if (a === null) return null;
    parts.push(a);
  }
  return { total, parts };
}

/** Typing in Payment clears Deposit and vice versa (D-10). */
export function setAmountField(
  d: Draft,
  field: "payment" | "deposit",
  value: string,
): Draft {
  return field === "payment"
    ? { ...d, payment: value, deposit: value.trim() ? "" : d.deposit }
    : { ...d, deposit: value, payment: value.trim() ? "" : d.payment };
}

/** Date-field keys (REG-030); returns the new field text or null. */
export function dateFieldKey(
  key: string,
  text: string,
  today: string,
): string | null {
  const cur = parseDate(text, today) ?? "";
  const next = applyDateKey(key, cur, today);
  return next === null ? null : displayDate(next);
}

export type Built =
  | { ok: true; entry: Entry; payeeName: string }
  | { ok: false; error: string };

/** "a payment", "an increase": a label as a lowercase noun with its article. */
function article(label: string): string {
  const w = label.toLowerCase();
  return `${/^[aeiou]/.test(w) ? "an" : "a"} ${w}`;
}

/**
 * Turn the draft into an `Entry`. Split remainder is checked by the
 * caller through `split_remainder`; everything else is checked here.
 */
export function buildEntry(
  d: Draft,
  account: AccountId,
  today: string,
  labels: { out: string; in: string } = { out: "Payment", in: "Deposit" },
): Built {
  const date = parseDate(d.date, today);
  if (date === null) return { ok: false, error: "Enter a valid date." };
  const amount = draftTotal(d);
  if (amount === null) {
    return {
      ok: false,
      error:
        d.payment.trim() && d.deposit.trim()
          ? `Enter ${article(labels.out)} or ${article(labels.in)}, not both.`
          : `Enter a valid ${labels.out.toLowerCase()} or ${labels.in.toLowerCase()} amount.`,
    };
  }
  if (d.category === "") {
    return {
      ok: false,
      error: "Choose a category, a transfer account, or Split.",
    };
  }
  const tags = withFirstTag(d.tag, d.moreTags);
  let lines: EntryLine[];
  if (d.category === SPLIT) {
    lines = [];
    for (const s of d.splits) {
      if (s.amount.trim() === "" && s.target === "") continue;
      const target = parseTargetValue(s.target);
      const a = splitAmount(d, s);
      if (target === null || a === null) {
        return {
          ok: false,
          error: "Every split line needs a category or account and an amount.",
        };
      }
      lines.push({
        target,
        amount: a,
        memo: s.memo,
        cleared: target.kind === "account" ? s.cleared : "unmarked",
        tags: s.tags,
      });
    }
    if (lines.length < 2) {
      return { ok: false, error: "A split needs at least two lines." };
    }
  } else {
    const target = parseTargetValue(d.category);
    if (target === null) return { ok: false, error: "Enter a valid category." };
    lines = [
      {
        target,
        amount,
        memo: d.lineMemo,
        cleared: target.kind === "account" ? d.lineCleared : "unmarked",
        tags: d.lineTags,
      },
    ];
  }
  return {
    ok: true,
    payeeName: d.payee.trim(),
    entry: {
      account,
      date,
      payee: null,
      check_num: d.check_num.trim(),
      memo: d.memo,
      notes: d.notes,
      amount,
      cleared: d.cleared,
      tags,
      lines,
    },
  };
}
