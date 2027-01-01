import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/svelte";

const book = vi.hoisted(() => ({
  state: "locked" as string,
  open: true,
  settings: null as unknown,
  unlocks: [] as string[],
  verifies: [] as string[],
  setups: [] as unknown[][],
  picks: 0,
  empty: false,
  invest: false,
}));

vi.mock("./lib/api", async (orig) => {
  const real = await orig<typeof import("./lib/api")>();
  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  // Not imported from booksettings: it imports this mocked module.
  const DEFAULT_SETTINGS = {
    date_format: "mdy",
    week_start: "sunday",
    startup: "insights",
    integrity_at_startup: false,
    nav_items: null,
    account_panel_open: true,
    account_panel_side: "left",
    account_panel_width: 0,
    invest_views: null,
    stale_price_days: 7,
    default_lot_method: "fifo",
    price_download: false,
    currency_lookup: false,
    holdings_export_folder: null,
    holdings_export_auto: false,
    upcoming_days: 14,
    spending_rows: 10,
    trend_years: 1,
    trend_fitted: false,
    backup_folder: null,
    backup_keep_last: 10,
    backup_keep_months: 12,
    backup_timeout_minutes: 5,
    gray_reconciled: true,
    capitalize_names: false,
    suggest_payees_months: 0,
    first_split_category: null,
    budget_card: { budget: null, period: "month", list: "over", rows: 3, categories: [] },
    warn_out_of_date: true,
    warn_check_reuse: true,
    confirm_save_change: false,
    entry_sound: false,
  };
  const acct = {
    id: 1,
    name: "Savings",
    account_type: "savings",
    group: "banking",
    status: "open",
    show_in_list: true,
    sort_order: 0,
    investment: null,
  };
  const broker = {
    ...acct,
    id: 2,
    name: "Broker",
    account_type: "brokerage",
    group: "investments",
    investment: { default_lot_method: "fifo", settlement_security: null },
  };
  return {
    ...real,
    commands: {
      reportRange: () => ok({ from: "2026-01-01", to: "2026-06-30" }),
      appVersion: () => Promise.resolve("x"),
      schemaVersion: () => Promise.resolve(21),
      bookStatus: () =>
        ok({
          state: book.state,
          open: book.open,
          name: "kansha",
          db_path: "/data/kansha.db",
          folder: "/data",
          downloads: "/home/u/Downloads",
        }),
      bookRecent: () =>
        Promise.resolve([
          {
            name: "kansha",
            path: "/data/kansha.db",
            exists: true,
            current: true,
          },
        ]),
      pickBookFile: () => {
        book.picks += 1;
        return Promise.resolve(null);
      },
      bookSetup: (...args: unknown[]) => {
        book.setups.push(args);
        book.open = true;
        return ok(null);
      },
      bookUnlock: (p: string) => {
        book.unlocks.push(p);
        if (p !== "right") {
          return Promise.resolve({
            status: "error" as const,
            error: {
              kind: "wrong_passphrase" as const,
              message: "the passphrase is not correct",
            },
          });
        }
        book.open = true;
        return ok(null);
      },
      backupVerifyLatest: (p: string) => {
        book.verifies.push(p);
        return ok(null);
      },
      settingsGet: () => ok(book.settings ?? DEFAULT_SETTINGS),
      settingsSet: (s: unknown) => {
        book.settings = s;
        return ok(s);
      },
      appearanceSet: () => ok(null),
      backupInfo: () =>
        ok({
          status: {
            last_at: null,
            last_path: null,
            last_issues: 0,
            last_verified_at: null,
            startup_checked_at: null,
            startup_path: null,
            startup_error: null,
            folder_missing: false,
          },
          folder: "/home/u/Downloads",
          folder_missing_now: false,
        }),
      today: () => ok("2026-09-24"),
      accountList: () => ok(book.empty ? [] : book.invest ? [acct, broker] : [acct]),
      accountNumberMasked: () => Promise.resolve(""),
      accountDefaults: (name: string, t: string) =>
        ok({ ...acct, name, account_type: t, description: "", institution: "", account_number: "", notes: "", opening_date: null }),
      accountBar: () =>
        ok({ balances: [{ account: 1, current: "10.00", ending: "10.00" }], section_totals: [], net_worth: "10.00" }),
      helpGuide: () => ok(null),
      categoryList: () => ok([]),
      tagList: () => ok([]),
      payeeList: () => ok([]),
      taxLineList: () => ok([]),
      insightList: () => ok([]),
      spendingCardList: () => ok([]),
      cardData: () =>
        Promise.resolve({
          status: "error" as const,
          error: { kind: "internal" as const, message: "not in this test" },
        }),
      registerQuery: () => ok({ rows: [], total: 0, today: "2026-09-24" }),
      registerSummary: () =>
        ok({
          current: "10.00",
          cleared: "0.00",
          ending: "10.00",
          available_credit: null,
        }),
      payeeSearch: () => ok([]),
      scheduleAutoEnter: () => ok({ entered: [], failed: [] }),
      scheduleList: () => ok([]),
      scheduleDueList: () => ok([]),
      scheduleReviewList: () => ok([]),
      calendarOccurrences: () => ok([]),
      calendarTransactions: () => ok([]),
      calendarProjection: () => ok([]),
    },
  };
});

import App from "./App.svelte";
import { runAction } from "./lib/shell/actions";
import { registerState } from "./lib/state/register.svelte";
import { dialogState } from "./lib/state/dialogs.svelte";
import { settingsState } from "./lib/state/settings.svelte";
import { viewState } from "./lib/state/view.svelte";
import { windowState } from "./lib/state/windows.svelte";
import { tourState } from "./lib/state/tour.svelte";
import { showing, STEPS } from "./lib/tour/steps";

const account = () => screen.findByRole("button", { name: /Savings/ });

beforeEach(() => {
  book.open = true;
  book.state = "locked";
  book.settings = null;
  book.unlocks = [];
  book.verifies = [];
  book.empty = false;
  book.invest = false;
  dialogState.account = undefined;
  settingsState.setAccountPanelOpen(true);
  settingsState.setStartup("insights");
  registerState.accountId = null;
  windowState.reset();
  viewState.reset();
});

describe("App shell", () => {
  it("shows the menu bar, the quick-jump bar, and the account list", async () => {
    render(App);
    await screen.findByRole("button", { name: "File" });
    for (const m of ["File", "Edit", "Tools", "Reports", "Help"]) {
      expect(screen.getByRole("button", { name: m })).toBeTruthy();
    }
    expect(screen.getByRole("button", { name: "Insights" })).toBeTruthy();
    expect(screen.getByRole("searchbox", { name: "Search" })).toHaveProperty(
      "disabled",
      false,
    );
    await account();
  });

  it("selecting an account shows its register and status line", async () => {
    render(App);
    await fireEvent.click(await account());
    await waitFor(() => expect(screen.getByRole("grid")).toBeTruthy());
    expect(screen.getByLabelText("Payment")).toBeTruthy();
    expect(screen.getByText("0 transactions")).toBeTruthy();
    // Current and Ending sit at the bottom right, not in the header.
    expect(screen.getByText("Ending")).toBeTruthy();
  });

  it("switches views from the menus and the quick-jump bar", async () => {
    render(App);
    await fireEvent.click(await account());
    await waitFor(() => expect(screen.getByRole("grid")).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "Insights" }));
    await waitFor(() => expect(screen.queryByRole("grid")).toBeNull());
    await fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Categories" }));
    await waitFor(() =>
      expect(
        screen.getByRole("tab", { name: "Categories", selected: true }),
      ).toBeTruthy(),
    );
    await fireEvent.click(screen.getByRole("tab", { name: "Tags" }));
    await waitFor(() =>
      expect(
        screen.getByRole("tab", { name: "Tags", selected: true }),
      ).toBeTruthy(),
    );
  });

  it("opens the reminders list and the calendar", async () => {
    render(App);
    await account();
    await fireEvent.click(screen.getByRole("button", { name: /^Reminders/ }));
    await waitFor(() =>
      expect(screen.getByText("No scheduled transactions yet.")).toBeTruthy(),
    );
    expect(screen.getByRole("heading", { name: "Reminders" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Calendar" }));
    await waitFor(() =>
      expect(screen.getByRole("grid", { name: "Month" })).toBeTruthy(),
    );
    expect(screen.getByText("September 2026")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Next month" }));
    await waitFor(() => expect(screen.getByText("October 2026")).toBeTruthy());
  });

  it("gets back to the current account from another view by clicking it in the list", async () => {
    render(App);
    await fireEvent.click(await account());
    await waitFor(() => expect(screen.getByRole("grid")).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "Calendar" }));
    await waitFor(() =>
      expect(screen.getByRole("grid", { name: "Month" })).toBeTruthy(),
    );
    await fireEvent.click(await account());
    await waitFor(() => expect(screen.getByLabelText("Payment")).toBeTruthy());
  });

  it("shows the open book's name on the menu bar, its path on hover", async () => {
    render(App);
    await account();
    const bar = screen.getByRole("navigation", { name: "Menu bar" });
    const name = within(bar).getByText("kansha");
    expect(name.getAttribute("title")).toBe("/data/kansha.db");
  });

  it("opens Settings and the Accounts list from the menus", async () => {
    render(App);
    await account();
    await fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: /Settings/ }));
    const dialog = await screen.findByRole("dialog", { name: "Settings" });
    // Theme and font size are on the menu bar, not in Settings.
    expect(
      within(dialog).queryByRole("combobox", { name: "Theme" }),
    ).toBeNull();
    expect(
      within(dialog).queryByRole("combobox", { name: "Font size" }),
    ).toBeNull();
    await fireEvent.click(
      within(dialog).getAllByRole("button", { name: "Close" }).at(-1)!,
    );
    await fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Accounts" }));
    expect(
      await screen.findByRole("heading", { name: "Accounts" }),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Edit Savings" })).toBeTruthy();
  });

  it("a book with no accounts offers New account…", async () => {
    book.empty = true;
    render(App);
    await screen.findByRole("heading", { name: "No accounts yet" });
    await fireEvent.click(screen.getByRole("button", { name: "New account…" }));
    expect(await screen.findByRole("dialog", { name: "New account" })).toBeTruthy();
  });

  it("a book with no accounts still opens Categories and Accounts from Tools", async () => {
    book.empty = true;
    render(App);
    await screen.findByRole("heading", { name: "No accounts yet" });
    await fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Categories" }));
    await waitFor(() =>
      expect(screen.getByRole("tab", { name: "Categories", selected: true })).toBeTruthy(),
    );
    expect(screen.queryByRole("heading", { name: "No accounts yet" })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Tools" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Accounts" }));
    expect(await screen.findByRole("heading", { name: "Accounts" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "New account" })).toBeTruthy();
  });

  it("picks the theme, font, and font size from the right end of the menu bar", async () => {
    render(App);
    const bar = await screen.findByRole("navigation", { name: "Menu bar" });
    const theme = within(bar).getByRole("combobox", { name: "Theme" });
    const font = within(bar).getByRole("combobox", { name: "Font" });
    const size = within(bar).getByRole("combobox", { name: "Font size" });
    // Theme, font, size, in that order, all after the menus.
    const order = Array.from(bar.querySelectorAll("button, select"));
    expect(order.indexOf(theme)).toBe(order.length - 3);
    expect(order.indexOf(font)).toBe(order.length - 2);
    expect(order.indexOf(size)).toBe(order.length - 1);
    expect(
      within(font)
        .getAllByRole("option")
        .map((o) => o.textContent),
    ).toEqual(["System", "Arial", "Verdana", "Courier New"]);
    await fireEvent.change(theme, { target: { value: "classic" } });
    await fireEvent.change(font, { target: { value: "verdana" } });
    await fireEvent.change(size, { target: { value: "17" } });
    await waitFor(() =>
      expect(document.documentElement.dataset.theme).toBe("classic"),
    );
    expect(
      document.documentElement.style.getPropertyValue("--font-ui"),
    ).toMatch(/^Verdana,/);
    expect(document.documentElement.style.fontSize).toBe("17px");
  });

  it("starts on the home screen setting", async () => {
    settingsState.setStartup("calendar");
    render(App);
    await waitFor(() =>
      expect(screen.getByRole("grid", { name: "Month" })).toBeTruthy(),
    );
  });

  it("starts locked: a wrong passphrase is asked again; the right one opens the book", async () => {
    book.open = false;
    render(App);
    const field = await screen.findByLabelText("Backup passphrase");
    expect(screen.queryByRole("button", { name: "File" })).toBeNull();
    await fireEvent.input(field, { target: { value: "wrong" } });
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(
      await screen.findByText("the passphrase is not correct"),
    ).toBeTruthy();
    await fireEvent.input(screen.getByLabelText("Backup passphrase"), {
      target: { value: "right" },
    });
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await account();
    expect(book.unlocks).toEqual(["wrong", "right"]);
    // The last backup is checked with the passphrase that opened the
    // book, and only that one (BAK-080).
    expect(book.verifies).toEqual(["right"]);
  });

  it("a locked book still offers Create a new book…, with an empty name to fill in", async () => {
    book.open = false;
    book.state = "locked";
    book.setups = [];
    render(App);
    await fireEvent.click(await screen.findByRole("button", { name: "Create a new book…" }));
    expect(screen.getByText(/Create a new book$/)).toBeTruthy();
    const create = screen.getByRole("button", { name: "Create book" }) as HTMLButtonElement;
    await fireEvent.input(screen.getByLabelText("Passphrase"), { target: { value: "p" } });
    await fireEvent.input(screen.getByLabelText("Again"), { target: { value: "p" } });
    expect(create.disabled).toBe(true); // no name yet
    await fireEvent.input(screen.getByLabelText("Name"), { target: { value: "fresh" } });
    expect(create.disabled).toBe(false);
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByLabelText("Backup passphrase")).toBeTruthy();
  });

  it("first run shows setup: folder, passphrase twice, and the lost-passphrase warning", async () => {
    book.open = false;
    book.state = "new";
    render(App);
    expect(await screen.findByText(/Create a new book$/)).toBeTruthy();
    expect(screen.getByText("/home/u/Downloads (default)")).toBeTruthy();
    expect(
      screen.getByText(/If it is lost, they cannot be recovered/),
    ).toBeTruthy();
    const create = screen.getByRole("button", {
      name: "Create book",
    }) as HTMLButtonElement;
    expect(create.disabled).toBe(true);
    await fireEvent.input(screen.getByLabelText("Passphrase"), {
      target: { value: "a" },
    });
    await fireEvent.input(screen.getByLabelText("Again"), {
      target: { value: "b" },
    });
    expect(screen.getByText("The passphrases do not match.")).toBeTruthy();
    expect(create.disabled).toBe(true);
  });

  it("first run names the new book; a bad name cannot be used", async () => {
    book.open = false;
    book.state = "new";
    book.setups = [];
    render(App);
    const name = (await screen.findByLabelText("Name")) as HTMLInputElement;
    expect(name.value).toBe("kansha");
    expect(screen.getByText("/data")).toBeTruthy();
    await fireEvent.input(screen.getByLabelText("Passphrase"), {
      target: { value: "p" },
    });
    await fireEvent.input(screen.getByLabelText("Again"), {
      target: { value: "p" },
    });
    const create = screen.getByRole("button", {
      name: "Create book",
    }) as HTMLButtonElement;
    await fireEvent.input(name, { target: { value: "bad name" } });
    expect(create.disabled).toBe(true);
    await fireEvent.input(name, { target: { value: "barton2026" } });
    expect(create.disabled).toBe(false);
    await fireEvent.click(create);
    expect(book.setups).toEqual([["p", null, "barton2026", null, { kind: "empty" }]]);
  });

  it("first run can start with the Standard categories (UI-085)", async () => {
    book.open = false;
    book.state = "new";
    book.setups = [];
    render(App);
    await fireEvent.click(await screen.findByLabelText("Standard categories"));
    await fireEvent.input(screen.getByLabelText("Passphrase"), { target: { value: "p" } });
    await fireEvent.input(screen.getByLabelText("Again"), { target: { value: "p" } });
    await fireEvent.click(screen.getByRole("button", { name: "Create book" }));
    expect(book.setups).toEqual([["p", null, "kansha", null, { kind: "standard" }]]);
  });

  it("first run can open an existing book instead", async () => {
    book.open = false;
    book.state = "new";
    book.picks = 0;
    render(App);
    await fireEvent.click(
      await screen.findByRole("button", { name: "Open an existing book…" }),
    );
    expect(book.picks).toBe(1);
  });

  it("File offers New, Open, recent books, and Rename Book", async () => {
    render(App);
    await account();
    await fireEvent.click(screen.getByRole("button", { name: "File" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: /New/ }));
    const dialog = await screen.findByRole("dialog", { name: "New book" });
    expect(
      within(dialog).getByRole("button", { name: "Create book" }),
    ).toBeTruthy();
    await fireEvent.click(
      within(dialog).getByRole("button", { name: "Cancel" }),
    );
    await fireEvent.click(screen.getByRole("button", { name: "File" }));
    await fireEvent.click(
      screen.getByRole("menuitem", { name: /Rename Book/ }),
    );
    const rename = await screen.findByRole("dialog", { name: "Rename book" });
    expect(
      (within(rename).getByLabelText("New name") as HTMLInputElement).value,
    ).toBe("kansha");
  });

  it("an unencrypted prototype book is offered for encryption", async () => {
    book.open = false;
    book.state = "unencrypted";
    render(App);
    expect(
      await screen.findByText(/Keep the existing book, which is not encrypted now/),
    ).toBeTruthy();
    expect(screen.getByRole("button", { name: "Encrypt book" })).toBeTruthy();
  });
});

describe("an account's gear (UI-075)", () => {
  it("opens Edit account at once", async () => {
    dialogState.account = undefined;
    render(App);
    await fireEvent.click(await account());
    await fireEvent.click(await screen.findByRole("button", { name: "Edit account details" }));
    expect((dialogState.account as { name: string } | null | undefined)?.name).toBe("Savings");
    dialogState.closeAccount();
  });

  it("File > Export opens the investment transactions export (INV-080)", async () => {
    render(App);
    await account();
    runAction("file.export_investment");
    expect(await screen.findByRole("dialog", { name: "Export investment transactions" })).toBeTruthy();
    dialogState.investmentExport = false;
  });
});

describe("Help > Take a Tour (UI-076)", () => {
  const box = (title: string) => screen.findByRole("dialog", { name: title });
  const press = (name: string) => fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name }));
  async function begin() {
    await fireEvent.click(await screen.findByRole("button", { name: "Help" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Take a Tour" }));
    await box("Welcome to Kansha");
  }
  const where = () => ({ entries: JSON.stringify(viewState.entries), index: viewState.index, windows: windowState.wins.length });
  beforeEach(() => {
    // Dialogs earlier tests left open.
    dialogState.newBook = false;
    dialogState.renameBook = false;
    dialogState.settings = false;
    void tourState.end();
  });

  it("every step finds what it points at, and Done goes back to the start", async () => {
    book.invest = true;
    render(App);
    await account();
    viewState.navigate("manage", { tab: "tags" });
    const before = where();
    await begin();
    await press("Take the tour");
    for (const s of STEPS.slice(1)) {
      await box(s.title);
      expect(screen.getByText(s.text)).toBeTruthy();
      await waitFor(() => expect([s.title, document.querySelectorAll(`[data-tour="${s.target}"]`).length]).toEqual([s.title, 1]));
      await press(tourState.isLast ? "Done" : "Next");
    }
    await waitFor(() => expect(where()).toEqual(before));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it.each(["left", "right"] as const)("points at the Accounts bar while the panel is closed, on the %s", async (side) => {
    settingsState.setAccountPanelSide(side);
    settingsState.setAccountPanelOpen(false);
    render(App);
    await screen.findByTitle("Choose an account");
    await begin();
    await press("Take the tour");
    await box("The account list");
    expect(showing(STEPS[1]).target).toBe("accounts-bar");
    expect(document.querySelectorAll('[data-tour="accounts-bar"]').length).toBe(1);
    expect(screen.getByText(/collapsed at the top of the side of the window/)).toBeTruthy();
    // Opened, the panel itself is what it points at.
    settingsState.setAccountPanelOpen(true);
    await screen.findByText(/or collapsed into a menu at the top of that side/);
    expect(showing(STEPS[1]).target).toBe("accounts");
  });

  it("Esc and Skip end it at every step, on the starting screen", async () => {
    book.invest = true;
    render(App);
    await account();
    const before = where();
    for (let i = 0; i < STEPS.length; i++) {
      await begin();
      for (let k = 0; k < i; k++) await press(k === 0 ? "Take the tour" : "Next");
      await box(STEPS[i].title);
      const skip = i === 0 ? "Cancel" : "Skip";
      if (i % 2 === 0 && !tourState.isLast) await press(skip);
      else await fireEvent.keyDown(document.body, { key: "Escape" });
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      await waitFor(() => expect(where()).toEqual(before));
    }
  });

  it("runs in an empty book, saying what would be there", async () => {
    book.empty = true;
    render(App);
    await screen.findByRole("heading", { name: "No accounts yet" });
    await begin();
    expect(within(screen.getByRole("dialog")).getAllByRole("listitem").map((l) => l.textContent)).toEqual([
      "Cash", "Checking", "Savings", "Credit card", "Investment",
    ]);
    await press("Take the tour");
    for (const s of STEPS.slice(1)) {
      await box(s.title);
      expect(screen.getByText(s.without ?? s.text)).toBeTruthy();
      expect(document.querySelector("[data-tour=accounts-bar]")).toBeNull();
      await press(tourState.isLast ? "Done" : "Next");
    }
    await screen.findByRole("heading", { name: "No accounts yet" });
  });

  it("suggests only the missing accounts; Add accounts first opens the New account dialog", async () => {
    render(App);
    await account();
    await begin();
    expect(within(screen.getByRole("dialog")).queryByText("Savings")).toBeNull();
    await press("Add accounts first");
    await waitFor(() => expect(dialogState.account).toBeNull());
    expect(tourState.isOpen).toBe(false);
  });

  it("the app behind cannot be used, and Undo waits", async () => {
    render(App);
    await account();
    await begin();
    expect(document.querySelector(".app")?.hasAttribute("inert") || (document.querySelector(".app") as HTMLElement).inert).toBeTruthy();
    const key = new KeyboardEvent("keydown", { key: "z", ctrlKey: true, bubbles: true, cancelable: true });
    document.body.dispatchEvent(key);
    expect(key.defaultPrevented).toBe(true);
    expect(tourState.isOpen).toBe(true);
  });

  it("a guide link ends the tour and opens that section", async () => {
    render(App);
    await account();
    await begin();
    await press("Introduction");
    await waitFor(() => expect(viewState.current).toBe("guide"));
    expect(viewState.params.section).toBe("introduction");
    expect(tourState.isOpen).toBe(false);
  });
});
