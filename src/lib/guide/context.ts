// F1 knows where you are (#87): the guide section for the view or
// window showing now. The ? buttons (#86) are to use this table too.

import { BUDGET_WINDOW } from "../state/budget.svelte";
import { listsState } from "../state/lists.svelte";
import { REPORT_WINDOW } from "../state/reports.svelte";
import { viewState } from "../state/view.svelte";
import { windowState } from "../state/windows.svelte";

/** Windows by kind. */
const WINDOWS: Record<string, string> = {
  reconcile: "reconciling",
  scheduled: "scheduled/reminders",
  calendar: "scheduled/the-calendar",
  accounts: "accounts/the-accounts-panel",
  investments: "investments/the-investments-screen",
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

/** Every section the table names: a test checks each is in the guide. */
export const HELP_SECTIONS: string[] = [
  ...Object.values(WINDOWS),
  ...Object.values(MANAGE_TABS),
  ...Object.values(REGISTERS),
  "insights",
  "settings/settings",
];

/** The section for where the reader is; null when none fits (the
 * Search view, the Guide view itself). */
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
      return kind ? (WINDOWS[kind] ?? null) : null;
    }
    case "manage":
      return MANAGE_TABS[viewState.params.tab ?? "payees"] ?? null;
    case "insights":
      return "insights";
    case "settings":
      return "settings/settings";
    case "search":
    case "guide":
      return null;
  }
}
