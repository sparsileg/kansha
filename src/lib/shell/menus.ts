// The menu bar's contents (UI-conventions). Data only: App.svelte maps an
// item's `id` to what it does. An item with `disabled` is shown greyed out
// with that text as its reason, so what is still to come stays in view.

export interface MenuItem {
  id: string;
  label: string;
  /** Why it is unavailable; present means greyed out. */
  disabled?: string;
  /** A separator line above this item. */
  divider?: boolean;
  /** A submenu: the item opens these instead of running. */
  items?: MenuItem[];
}

export interface Menu {
  id: string;
  label: string;
  items: MenuItem[];
}

const later = (phase: string) => `Planned: ${phase}`;

export const MENUS: Menu[] = [
  {
    id: "file",
    label: "File",
    items: [
      { id: "file.new", label: "New…" },
      { id: "file.open", label: "Open…" },
      // Filled from the recent books list (App.svelte).
      { id: "file.recent", label: "Recent", items: [] },
      { id: "file.rename", label: "Rename Book…" },
      { id: "file.backup", label: "Back Up Now", divider: true },
      { id: "file.restore", label: "Restore…" },
      // Every import and export in two submenus. Item ids are
      // kept from before the move, as the navigation bar stores them.
      {
        id: "file.import_menu",
        label: "Import",
        divider: true,
        items: [
          // Most used first.
          // Card downloads into Review Entries (MIG-207).
          { id: "file.import_ofx", label: "Bank or Card (OFX/QFX)…" },
          // Vanguard and Fidelity transaction downloads (MIG-205, MIG-206).
          { id: "file.import_vanguard", label: "Vanguard or Fidelity…" },
          { id: "tools.import_prices", label: "Prices…" },
          { id: "file.import", label: "QIF…" },
          // Entries from the command line and files (CLI-030).
          { id: "file.import_entries", label: "Entries…", divider: true },
        ],
      },
      {
        id: "file.export_menu",
        label: "Export",
        items: [
          // Written at once to the folder in Settings (INV-085).
          { id: "file.export_holdings", label: "Holdings" },
          // One investment account's register (INV-080).
          { id: "file.export_investment", label: "Investment Transactions (CSV)…" },
          // The whole book (RPT-055).
          { id: "file.export_all", label: "All Transactions (CSV)…" },
        ],
      },
      // The count of entries waiting is filled in (App.svelte).
      { id: "file.review_entries", label: "Review Entries…" },
      { id: "file.integrity", label: "Integrity Check", divider: true },
      { id: "file.exit", label: "Exit", divider: true },
    ],
  },
  {
    id: "edit",
    label: "Edit",
    items: [
      { id: "edit.undo", label: "Undo (Ctrl+Z)" },
      { id: "edit.find", label: "Find (Ctrl+F)" },
      { id: "edit.find_replace", label: "Find/Replace…" },
      { id: "edit.data_cleanup", label: "Data Cleanup…" },
      { id: "edit.settings", label: "Settings…", divider: true },
      { id: "edit.navbar", label: "Navigation Bar…" },
      { id: "edit.renaming", label: "Renaming…", disabled: later("to be defined") },
    ],
  },
  {
    id: "tools",
    label: "Tools",
    items: [
      { id: "tools.accounts", label: "Accounts" },
      { id: "tools.calendar", label: "Calendar" },
      { id: "tools.reminders", label: "Reminders" },
      { id: "tools.investments", label: "Investments" },
      { id: "tools.insights", label: "Insights" },
      { id: "tools.payees", label: "Payees", divider: true },
      { id: "tools.categories", label: "Categories" },
      { id: "tools.tags", label: "Tags" },
      { id: "tools.securities", label: "Securities" },
      { id: "tools.reconcile", label: "Reconcile", divider: true },
    ],
  },
  {
    id: "reports",
    label: "Reports",
    items: [
      // Folders of saved reports are filled in ahead of this (App.svelte).
      { id: "reports.saved_menu", label: "Saved Reports", items: [{ id: "reports.saved", label: "Manage Saved Reports…" }] },
      {
        id: "reports.investing",
        label: "Investing",
        divider: true,
        items: [
          { id: "reports.capital_gains", label: "Capital Gains" },
          { id: "reports.performance", label: "Investment Performance" },
          { id: "reports.investment_income", label: "Investment Income" },
          { id: "reports.holdings", label: "Holdings" },
          { id: "reports.asset_allocation", label: "Asset Allocation" },
        ],
      },
      { id: "reports.networth", label: "Net Worth", items: [{ id: "reports.net_worth", label: "Net Worth" }] },
      {
        id: "reports.spending",
        label: "Spending",
        items: [
          { id: "reports.itemized_categories", label: "Itemized Categories" },
          { id: "reports.itemized_payees", label: "Itemized Payees" },
          { id: "reports.income_expense", label: "Income/Expense by Category" },
          { id: "reports.income_expense_payee", label: "Income/Expense by Payee" },
        ],
      },
      {
        id: "reports.comparison",
        label: "Comparison",
        items: [
          { id: "reports.compare_category", label: "Current Spending vs. Average by Category" },
          { id: "reports.compare_payee", label: "Current Spending vs. Average by Payee" },
        ],
      },
      {
        id: "reports.budget",
        label: "Budget",
        items: [
          { id: "reports.budget_actual", label: "Budget vs. Actual" },
          { id: "reports.budget_historical", label: "Historical Budgets" },
        ],
      },
      {
        id: "reports.tax",
        label: "Tax",
        items: [
          { id: "reports.tax_capital_gains", label: "Capital Gains" },
          { id: "reports.tax_schedule", label: "Tax Schedule" },
          { id: "reports.tax_summary", label: "Tax Summary" },
        ],
      },
    ],
  },
  {
    id: "budget",
    label: "Budget",
    // The budgets by name follow Create Budget… (App.svelte).
    items: [{ id: "budget.create", label: "Create Budget…" }],
  },
  {
    id: "help",
    label: "Help",
    items: [
      // The guide inside the app (#84); the PDF is the same guide to
      // print or save.
      { id: "help.context", label: "Help for this screen (F1)" },
      { id: "help.guide", label: "User's Guide" },
      { id: "help.guide_pdf", label: "User's Guide (PDF)" },
      // The short tour of the main areas (UI-076).
      { id: "help.tour", label: "Take a Tour" },
      // Goes online only when clicked (UI-077).
      { id: "help.new_version", label: "Check for a New Version…", divider: true },
      { id: "help.about", label: "About Kansha" },
    ],
  },
];

/** Menu item id for a budget (BUD-020). */
export const BUDGET_PREFIX = "budget:";

/** The Budget menu: Create Budget…, then the budgets by name. */
export function budgetItems(create: MenuItem, budgets: { id: number; name: string }[]): MenuItem[] {
  return [create, ...budgets.map((b, i) => ({ id: `${BUDGET_PREFIX}${b.id}`, label: b.name, divider: i === 0 }))];
}

/** Menu item id for a saved report. */
export const SAVED_PREFIX = "saved:";

/** The Reports > Saved Reports submenu: each folder (by name) a submenu
 * of its reports (by name), then Manage Saved Reports. */
export function savedReportItems(
  folders: { id: number; name: string }[],
  reports: { id: number; name: string; folder: number }[],
  manage: MenuItem,
): MenuItem[] {
  const byName = <T extends { name: string }>(xs: T[]) =>
    [...xs].sort((a, b) => a.name.localeCompare(b.name, undefined, { sensitivity: "base" }));
  const items: MenuItem[] = byName(folders).map((f) => {
    const inside = byName(reports.filter((r) => r.folder === f.id)).map((r) => ({ id: `${SAVED_PREFIX}${r.id}`, label: r.name }));
    return {
      id: `reports.folder.${f.id}`,
      label: f.name,
      items: inside.length > 0 ? inside : [{ id: `reports.folder.${f.id}.empty`, label: "(empty)", disabled: "No saved reports in this folder" }],
    };
  });
  return [...items, { ...manage, divider: items.length > 0 }];
}

/** Every item that runs something (submenu items, not the submenus). */
export function leafItems(items: MenuItem[]): MenuItem[] {
  return items.flatMap((i) => (i.items ? leafItems(i.items) : [i]));
}
