// Budgets (BUD-020, BUD-040): the list for the Budget menu, and one
// window per open budget. A window keeps what it shows (view, year,
// Show, period) so the dock and Back bring it back as it was.

import { call, commands } from "../api";
import type { Budget, BudgetId, GraphAt, GraphPeriod } from "../types/bindings";
import { windowState } from "./windows.svelte";

export const BUDGET_WINDOW = "budget";

export type BudgetShow = "details" | "budget" | "balance" | "actual";

export interface BudgetWin {
  budget: BudgetId;
  view: "annual" | "graph";
  /** The Annual View's year. */
  year: number;
  show: BudgetShow;
  /** The Annual View's collapsed months, 1 to 12 (BUD-070). */
  closed: number[];
  period: GraphPeriod;
  /** The Graph View's month, quarter, or year; `null` the current one. */
  at: GraphAt | null;
}

/** A separate budget for a year the shown one lacks (BUD-050). */
export interface NewYear {
  /** The held year its amounts come from. */
  from: number;
  year: number;
  /** The Graph View's period there. */
  at: GraphAt | null;
  /** The window it goes on from. */
  win: BudgetWin;
}

/** A name for `name`'s next budget: "2026" gives "2027", "Household"
 * gives "Household 2027". */
export function nameFor(name: string, from: number, year: number): string {
  const moved = name.replace(/\d+/g, (n) => (n === String(from) ? String(year) : n));
  return moved === name ? `${name} ${year}` : moved;
}

/** The held year nearest `year`; `null` when none is held. */
export function nearestHeld(year: number, years: number[]): number | null {
  let best: number | null = null;
  for (const y of years) if (best === null || Math.abs(y - year) < Math.abs(best - year)) best = y;
  return best;
}

class BudgetState {
  /** Every budget, by name. */
  list = $state<Budget[]>([]);
  /** The name dialog: create, copy, rename, or a separate budget for a
   * new year (`to`). */
  naming = $state<{ mode: "create" | "copy" | "rename" | "year"; id: BudgetId | null; name: string; to?: NewYear } | null>(null);
  /** Bumped when a budget's categories change: open windows reload. */
  version = $state(0);
  /** Select categories to budget… for this budget. */
  choosing = $state<BudgetId | null>(null);
  /** Each budget window's state, by window ID (deeply reactive). */
  #wins = $state<Record<number, BudgetWin>>({});

  constructor() {
    windowState.register(BUDGET_WINDOW, {
      closed: (id) => delete this.#wins[id],
      keep: (id) => {
        const w = this.#wins[id];
        return w && $state.snapshot(w);
      },
      reopen: (kept) => this.#add(kept as BudgetWin),
    });
  }

  async refresh(): Promise<void> {
    this.list = await call(commands.budgetList());
  }

  name(id: BudgetId): string {
    return this.list.find((b) => b.id === id)?.name ?? "Budget";
  }

  /** The window's title: "2026" reads "2026 Budget"; a name that says
   * budget already stays as it is. */
  title(id: BudgetId): string {
    const name = this.name(id);
    return /\bbudget\b/i.test(name) ? name : `${name} Budget`;
  }

  win(id: number): BudgetWin | undefined {
    return this.#wins[id];
  }

  #add(w: BudgetWin): number {
    const id = windowState.add(BUDGET_WINDOW, () => this.title(w.budget));
    this.#wins[id] = w;
    return id;
  }

  /** Show a budget: its open window, else a new one on `year`, or on
   * the nearest year it holds (one made for a coming year). */
  open(budget: BudgetId, year: number): void {
    const open = Object.entries(this.#wins).find(([, w]) => w.budget === budget);
    if (open) {
      windowState.show(Number(open[0]));
      return;
    }
    const held = this.list.find((b) => b.id === budget)?.years ?? [];
    windowState.show(
      this.#add({ budget, view: "annual", year: nearestHeld(year, held) ?? year, show: "details", closed: [], period: "monthly", at: null }),
    );
  }

  /** The other budgets that hold `year`. */
  elsewhere(budget: BudgetId, year: number): Budget[] {
    return this.list.filter((b) => b.id !== budget && b.years.includes(year));
  }

  /** The budget to go on to for `year`: the only other one that holds
   * it, when the two share no year ("2026" and "2027"). Two that share
   * one are alternatives, not one after the other. */
  neighbor(budget: BudgetId, year: number): Budget | null {
    const mine = this.list.find((b) => b.id === budget)?.years ?? [];
    const others = this.elsewhere(budget, year);
    return others.length === 1 && !others[0].years.some((y) => mine.includes(y)) ? others[0] : null;
  }

  /** Go on from one budget's window to another's, on `year` (and the
   * Graph View's `at`), looking the same. */
  goOn(from: BudgetWin, budget: BudgetId, year: number, at: GraphAt | null): void {
    const { view, show, closed, period } = from;
    this.open(budget, year);
    const open = Object.values(this.#wins).find((w) => w.budget === budget);
    if (open) Object.assign(open, { view, show, closed: [...closed], period, year, at });
  }

  /** A budget was deleted: close its windows. */
  async closeBudget(budget: BudgetId): Promise<void> {
    for (const [id, w] of Object.entries(this.#wins)) {
      if (w.budget === budget) await windowState.close(Number(id));
    }
  }
}

export const budgetState = new BudgetState();
