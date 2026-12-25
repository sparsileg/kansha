// Help > Take a Tour (UI-076, #62): the steps, as plain data. Each is a
// sentence or two about one area; the user only looks.

import { openAccount, openInsights } from "../shell/nav";
import { openPanel } from "../shell/panels";
import { groupAccounts } from "../state/groups";
import { listsState } from "../state/lists.svelte";
import { settingsState } from "../state/settings.svelte";
import type { Account, AccountType } from "../types/bindings";

export interface TourStep {
  title: string;
  text: string;
  /** What to point at: the element marked `data-tour="…"`. None: a box
   * in the middle of the window. */
  target?: string;
  /** Whether the target is on the screen in this book; when it is not,
   * `without` replaces the text and the box is centered. */
  ready?: () => boolean;
  without?: string;
  /** Another thing to point at while `when` holds, with its own text. */
  instead?: { when: () => boolean; target: string; text: string };
  /** Goes to the screen the step is about. */
  show?: () => void | Promise<void>;
  /** The User's Guide chapter with more, and its name. */
  guide: { section: string; name: string };
}

/** The register to show: the account list's first, ahead of any
 * investment account, whose register is another kind. */
export function tourAccount(): Account | undefined {
  const listed = groupAccounts(listsState.accounts, false).flatMap((g) => g.accounts);
  return listed.find((a) => !a.investment) ?? listed[0];
}

const hasRegister = () => tourAccount() !== undefined;
const hasEntryForm = () => tourAccount()?.investment === null;
const hasInvestments = () => listsState.accounts.some((a) => a.investment && a.status === "open");

function showRegister(): void | Promise<void> {
  const a = tourAccount();
  return a ? openAccount(a.id) : openInsights();
}

export const STEPS: TourStep[] = [
  {
    title: "Welcome to Kansha",
    text: "Kansha keeps track of your money: bank accounts, cards, loans, investments, and budgets. Everything is in one encrypted file, your book, which stays on this computer. This tour points out the main areas. It changes nothing in your book.",
    guide: { section: "introduction", name: "Introduction" },
  },
  {
    title: "The account list",
    text: "Your accounts and their balances, grouped by type, with your net worth at the bottom. Click an account to open its register. The Accounts panel is anchored to the side of the window, as here, or collapsed into a menu at the top of that side. The triangle on the Accounts bar opens and closes it. Choose left or right in Edit > Settings.",
    target: "accounts",
    ready: () => settingsState.accountPanelOpen && !listsState.isEmptyBook,
    instead: {
      when: () => !settingsState.accountPanelOpen && !listsState.isEmptyBook,
      target: "accounts-bar",
      text: "Your accounts are in this menu, collapsed at the top of the side of the window. Click it to see them and their balances. The triangle opens it as a panel anchored to the side. Choose left or right in Edit > Settings.",
    },
    without:
      "Once you have accounts, the Accounts panel lists them with their balances, grouped by type, with your net worth at the bottom. It is anchored to the side of the window, or collapsed into a menu at the top of that side. The triangle on the Accounts bar opens and closes it. Choose left or right in Edit > Settings.",
    guide: { section: "accounts", name: "Accounts" },
  },
  {
    title: "A register",
    text: "Each account has a register: every transaction in it, with the balance after each one. Double-click a transaction to change it. Right-click it for more choices.",
    target: "register",
    ready: hasRegister,
    without: "Each account has a register: every transaction in it, with the balance after each one. You'll see it as soon as you add an account.",
    show: showRegister,
    guide: { section: "register", name: "The Register" },
  },
  {
    title: "Entering a transaction",
    text: "New transactions go in the line at the bottom: the date, who it was, the amount, and a category. Enter saves it. Kansha autocompletes payee and category names as you type. You can also add a tag or a memo.",
    target: "entry",
    ready: hasEntryForm,
    without: "In a bank or card register, new transactions go in the line at the bottom: the date, who it was, the amount, and a category. Enter saves it.",
    show: showRegister,
    guide: { section: "register/enter-a-transaction", name: "Enter a Transaction" },
  },
  {
    title: "Investments",
    text: "All your holdings in one place: shares, prices, what they're worth, and your gain or loss. The list at the top left changes the view.",
    target: "investments",
    ready: hasInvestments,
    without: "With an investment account, this screen shows your holdings: shares, prices, what they're worth, and your gain or loss.",
    show: () => openPanel("investments"),
    guide: { section: "investments/the-investments-screen", name: "The Investments Screen" },
  },
  {
    title: "Insights",
    text: "Your money at a glance: net worth, this month's spending, bills coming up, and anything that needs attention. You choose the cards, and can make more tabs of your own.",
    target: "insights",
    ready: () => !listsState.isEmptyBook,
    without: "Once you have accounts, this screen shows your money at a glance: net worth, this month's spending, bills coming up, and anything that needs attention.",
    show: openInsights,
    guide: { section: "insights", name: "Insights" },
  },
  {
    title: "Budgets",
    text: "The Budget menu creates a budget and opens the ones you have. A budget shows what you planned for each category as well as what you spent.",
    target: "menu-budget",
    guide: { section: "budgets", name: "Budgets" },
  },
  {
    title: "Reports",
    text: "The Reports menu has reports on spending, net worth, investments, and taxes. Click a figure to see the transactions behind it.",
    target: "menu-reports",
    guide: { section: "reports", name: "Reports" },
  },
  {
    title: "Settings",
    text: "Settings is in the Edit menu. Set the backup folder early, on a separate disk that is copied to the cloud. The theme, font, and text size are at the right end of the menu bar.",
    target: "menu-edit",
    guide: { section: "settings", name: "Settings and Themes" },
  },
  {
    title: "Backups and help",
    text: "Kansha backs up your book each time it closes. File > Back Up Now makes a backup at any time. For help, press F1 on any screen, or open Help > User's Guide.",
    target: "menu-file",
    guide: { section: "backups", name: "Backups and Restore" },
  },
];

/** What a step says and points at, as the screen is now. */
export function showing(s: TourStep): { text: string; target?: string } {
  if (s.instead?.when()) return s.instead;
  if (s.ready?.() ?? true) return s;
  return { text: s.without ?? s.text };
}

/** The accounts the tour shows best with, and the types that count. */
const SUGGESTED: [string, AccountType[]][] = [
  ["Cash", ["cash"]],
  ["Checking", ["checking"]],
  ["Savings", ["savings", "money_market"]],
  ["Credit card", ["credit_card"]],
  [
    "Investment",
    ["brokerage", "traditional_ira", "roth_ira", "retirement_401k", "hsa", "education_529", "donor_advised_fund"],
  ],
];

/** Which of them the book has no open account of. */
export function missingAccounts(accounts: Account[]): string[] {
  const have = new Set(accounts.filter((a) => a.status === "open").map((a) => a.account_type));
  return SUGGESTED.filter(([, types]) => !types.some((t) => have.has(t))).map(([name]) => name);
}
