// Typing not saved yet (REG-030): the register's entry row and row edits,
// and the dialogs that say so. A register draft outlives its row, so
// going to another account, view, or filter and back loses nothing; and
// leaving the book asks first. In memory only.

import type { DateFormat } from "../state/dateformat.svelte";
import { listsState } from "../state/lists.svelte";
import type { AccountId, TxnId } from "../types/bindings";
import type { Draft } from "./draft";

/** What an entry row needs to go on where it was. */
export interface KeptDraft {
  draft: Draft;
  /** The transaction's draft as loaded ("" for a new entry). */
  original: string;
  /** The scheduled occurrence a new entry records. */
  occ: { schedule: number; due: string } | null;
  recalledMemo: string;
  auto: { line: number; value: string } | null;
  /** The date format the draft's date is written in. */
  format: DateFormat;
}

/** An entry row on screen. */
interface Live {
  /** Its draft, or null when nothing in it would be lost. */
  read: () => KeptDraft | null;
  dropped: boolean;
}

const keyOf = (account: AccountId, txn: TxnId | null) => `${account}:${txn ?? "new"}`;

class EntryDrafts {
  #kept = new Map<string, KeptDraft>();
  #live = new Map<string, Live>();
  #dialogs = new Set<() => string | null>();

  /** An entry row was drawn. The function returned takes it off again
   * and, when `keep`, holds on to what was not saved. */
  attach(account: AccountId, txn: TxnId | null, read: () => KeptDraft | null): (keep: boolean) => void {
    const key = keyOf(account, txn);
    const live: Live = { read, dropped: false };
    this.#live.set(key, live);
    return (keep) => {
      if (this.#live.get(key) === live) this.#live.delete(key);
      const left = keep && !live.dropped ? read() : null;
      if (left !== null) this.#kept.set(key, left);
    };
  }

  /** Hold on to a draft whose row is gone (its save failed after). */
  keep(account: AccountId, txn: TxnId | null, draft: KeptDraft): void {
    this.#kept.set(keyOf(account, txn), draft);
  }

  /** The draft kept for this row, once. */
  take(account: AccountId, txn: TxnId | null): KeptDraft | null {
    const key = keyOf(account, txn);
    const kept = this.#kept.get(key) ?? null;
    this.#kept.delete(key);
    return kept;
  }

  /** The row edits kept for an account. */
  keptEdits(account: AccountId): TxnId[] {
    return [...this.#kept.keys()]
      .map((k) => k.split(":"))
      .filter(([a, t]) => a === String(account) && t !== "new")
      .map(([, t]) => Number(t));
  }

  /** Something typed in this row is not saved. */
  unsaved(account: AccountId, txn: TxnId | null): boolean {
    const key = keyOf(account, txn);
    const live = this.#live.get(key);
    return this.#kept.has(key) || (live !== undefined && !live.dropped && live.read() !== null);
  }

  /** The user chose to lose what is typed in this row. */
  drop(account: AccountId, txn: TxnId | null): void {
    const key = keyOf(account, txn);
    this.#kept.delete(key);
    const live = this.#live.get(key);
    if (live) live.dropped = true;
  }

  /** A dialog that can hold typing: `read` names what is not saved ("a
   * schedule"), or null. Returns how to take it off. */
  watch(read: () => string | null): () => void {
    this.#dialogs.add(read);
    return () => void this.#dialogs.delete(read);
  }

  /** The question to ask before the book closes, or null when nothing
   * would be lost. */
  question(): string | null {
    const keys = new Set(this.#kept.keys());
    for (const [k, l] of this.#live) if (!l.dropped && l.read() !== null) keys.add(k);
    const what = [...keys].map((k) => {
      const [account, txn] = k.split(":");
      const name = listsState.account(Number(account))?.name ?? "an account";
      return `${txn === "new" ? "an entry" : "a changed transaction"} in ${name}`;
    });
    for (const read of this.#dialogs) {
      const name = read();
      if (name !== null) what.push(name);
    }
    return what.length === 0 ? null : `Not saved yet: ${what.join("; ")}. Leave without saving?`;
  }

  /** Forget everything (tests). */
  reset(): void {
    this.#kept.clear();
    this.#live.clear();
    this.#dialogs.clear();
  }
}

export const entryDrafts = new EntryDrafts();
