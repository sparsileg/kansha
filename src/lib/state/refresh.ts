// What to read again after the book changed. Every screen that shows a
// figure or a list reads it from a shared state; these two calls cover
// them all, so no dialog keeps its own list of what to refresh.

import { budgetState } from "./budget.svelte";
import { entriesState } from "./entries.svelte";
import { investState } from "./invest.svelte";
import { listsState } from "./lists.svelte";
import { registerState } from "./register.svelte";
import { scheduleState } from "./schedule.svelte";
import { searchState } from "./search.svelte";

/** After an import, a rollback, or anything else that can change every
 * list: accounts and balances, categories, payees, tags, securities,
 * schedules, the open register, budgets, the search, and Review entries. */
export async function everythingChanged(): Promise<void> {
  budgetState.version++;
  searchState.version++;
  await Promise.all([
    listsState.loadAll(),
    scheduleState.load(),
    registerState.reload(),
    investState.accountId !== null ? investState.reload() : investState.loadSecurities(),
    entriesState.isOpen ? entriesState.load() : entriesState.refreshCount(),
  ]);
}

/** After a transaction was edited, voided, moved, or deleted: the open
 * register, the balances, the search, and the schedules. A deleted scheduled
 * transaction is due again (REC-160), and a changed payment changes an
 * estimate (REC-065). */
export async function transactionChanged(): Promise<void> {
  searchState.version++;
  await Promise.all([
    registerState.reload(),
    investState.reload(),
    listsState.loadBalances(),
    scheduleState.load(),
  ]);
}
