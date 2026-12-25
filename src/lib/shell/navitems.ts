// What the navigation bar can hold, and the pure list operations the
// "Navigation Bar" dialog uses. An item is a menu action, the
// investments view, or an account: everything that can be run has an id
// (see actions.ts). No I/O.

import type { Account } from "../types/bindings";
import { MENUS, leafItems } from "./menus";

export interface NavEntry {
  id: string;
  /** What the button says. */
  label: string;
  /** Heading in the dialog's list of everything available. */
  group: string;
  /** Present when it cannot be used yet; says why. */
  disabled?: string;
}

/** The Insights view: the Tools > Insights menu item. */
export const INSIGHTS_ID = "tools.insights";
export const INVESTMENTS_ID = "view.investments";
export const DEFAULT_NAV = [INSIGHTS_ID, "tools.reminders", "tools.calendar", "tools.reconcile", INVESTMENTS_ID];

/** Button text where the menu wording alone would be unclear on a bar. */
const NAV_LABEL: Record<string, string> = {
  "file.new": "New book",
  "file.open": "Open book",
  "file.backup": "Back up",
  "file.restore": "Restore",
  "file.import": "Import QIF",
  "file.import_vanguard": "Import Vanguard or Fidelity",
  "file.import_ofx": "Import OFX/QFX",
  "tools.import_prices": "Import prices",
  "file.import_entries": "Import entries",
  "file.export_names": "Export names for phones",
  "file.export_holdings": "Export holdings",
  "file.export_investment": "Export investment transactions",
  "file.export_all": "Export all transactions",
  "edit.navbar": "Navigation bar",
  "reports.saved": "Saved reports",
  "reports.capital_gains": "Capital Gains",
  "reports.performance": "Performance",
  "reports.investment_income": "Investment Income",
  "reports.holdings": "Holdings",
  "reports.asset_allocation": "Asset Allocation",
  "reports.net_worth": "Net Worth",
  "reports.itemized_categories": "Itemized Categories",
  "reports.itemized_payees": "Itemized Payees",
  "reports.income_expense": "Income/Expense",
  "reports.income_expense_payee": "Income/Expense by Payee",
  "reports.tax_capital_gains": "Capital Gains (tax)",
  "reports.tax_schedule": "Tax Schedule",
  "reports.tax_summary": "Tax Summary",
  "help.guide": "User's Guide",
  "help.new_version": "Check for a new version",
  "help.about": "About",
};

const plain = (label: string) => label.replace(/…$/, "");

/** Everything that can go on the bar: the investments view, every
 * menu item (Insights among them), and every account. Single insights
 * are not offered: Insights opens them all (INS-040 withdrawn). */
export function navCatalog(accounts: Account[]): NavEntry[] {
  const out: NavEntry[] = [
    { id: INVESTMENTS_ID, label: "Investments", group: "General" },
  ];
  for (const menu of MENUS) {
    for (const item of leafItems(menu.items)) {
      out.push({
        id: item.id,
        label: NAV_LABEL[item.id] ?? plain(item.label),
        group: menu.label,
        disabled: item.disabled,
      });
    }
  }
  for (const a of accounts) {
    out.push({ id: `account:${a.id}`, label: a.name, group: "Accounts" });
  }
  return out;
}

/** The entries for `ids`, in that order. Ids that no longer exist (a
 * deleted account) and repeats are skipped. */
export function resolveNav(ids: string[], catalog: NavEntry[]): NavEntry[] {
  const byId = new Map(catalog.map((e) => [e.id, e]));
  const seen = new Set<string>();
  const out: NavEntry[] = [];
  for (const id of ids) {
    const e = byId.get(id);
    if (e && !seen.has(id)) {
      seen.add(id);
      out.push(e);
    }
  }
  return out;
}

export function addNav(ids: string[], id: string): string[] {
  return ids.includes(id) ? ids : [...ids, id];
}

export function removeNav(ids: string[], id: string): string[] {
  return ids.filter((x) => x !== id);
}

/** Move `id` one place earlier (`-1`) or later (`1`); unchanged at an end. */
export function moveNav(ids: string[], id: string, delta: -1 | 1): string[] {
  const from = ids.indexOf(id);
  const to = from + delta;
  if (from < 0 || to < 0 || to >= ids.length) return ids;
  const out = [...ids];
  [out[from], out[to]] = [out[to], out[from]];
  return out;
}

/** A saved list back into ids, or null if it is not a list of strings. */
export function parseNav(json: string): string[] | null {
  try {
    const v: unknown = JSON.parse(json);
    return Array.isArray(v) && v.every((x) => typeof x === "string") ? (v as string[]) : null;
  } catch {
    return null;
  }
}
