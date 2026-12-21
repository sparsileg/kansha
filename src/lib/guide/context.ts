// F1 knows where you are (#87): the guide section for the view or
// window showing now, or for the dialog open (#86: Modal's `help`).

import { BUDGET_WINDOW } from "../state/budget.svelte";
import { listsState } from "../state/lists.svelte";
import { REPORT_WINDOW } from "../state/reports.svelte";
import { viewState } from "../state/view.svelte";
import { windowState } from "../state/windows.svelte";
import type { PanelKind } from "../shell/panels";

/** Windows by kind: every kind has a section (the type says so). */
const WINDOWS: Record<PanelKind | typeof BUDGET_WINDOW | typeof REPORT_WINDOW, string> = {
  reconcile: "reconciling",
  scheduled: "scheduled/reminders",
  calendar: "scheduled/the-calendar",
  accounts: "accounts/the-accounts-panel",
  investments: "investments/the-investments-screen",
  review: "command-line/review-entries",
  [BUDGET_WINDOW]: "budgets",
  [REPORT_WINDOW]: "reports/the-report-window",
};

/** Tools > Payees, Categories, Securities, Tags, by tab. */
const MANAGE_TABS: Record<string, string> = {
  payees: "categories/payees",
  categories: "categories/categories",
  tags: "categories/tags",
  securities: "investments/securities",
};

const REGISTERS = {
  banking: "register",
  investment: "investments/the-investment-register",
  loan: "loans",
};

/** The Search screen's section. */
const SEARCH = "register/search-every-account";
/** The start screen's section (no book open). */
export const START = "getting-started/opening-kansha-each-day";
/** Where help opens when nothing else fits: never, the tests say. */
export const INTRODUCTION = "introduction";

/** Every section the table names: a test checks each is in the guide. */
export const HELP_SECTIONS: string[] = [
  ...Object.values(WINDOWS),
  ...Object.values(MANAGE_TABS),
  ...Object.values(REGISTERS),
  "insights",
  "settings/settings",
  SEARCH,
  START,
  INTRODUCTION,
];

/** The guide section of the dialog in front, if it names one (Modal's
 * `help`, #86): the last open dialog in the page that has one. */
export function dialogHelp(root: Document): string | null {
  const named = [...root.querySelectorAll<HTMLElement>('[role="dialog"][data-help]')];
  return named.at(-1)?.dataset.help ?? null;
}

/** The section for where the reader is; null in the Guide view itself
 * (and for a window kind not in the table, which the types forbid). */
export function helpSection(): string | null {
  switch (viewState.current) {
    case "account": {
      const id = viewState.params.account;
      const a = id === undefined ? undefined : listsState.account(id);
      if (a?.account_type === "loan") return REGISTERS.loan;
      return a?.investment ? REGISTERS.investment : REGISTERS.banking;
    }
    case "window": {
      const kind = windowState.shownKind;
      return kind ? (WINDOWS[kind as keyof typeof WINDOWS] ?? null) : null;
    }
    case "manage":
      return MANAGE_TABS[viewState.params.tab ?? "payees"] ?? null;
    case "insights":
      return "insights";
    case "settings":
      return "settings/settings";
    case "search":
      return SEARCH;
    case "guide":
      return null;
  }
}
