import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";

vi.mock("../lib/api", async (orig) => {
  const real = await orig<typeof import("../lib/api")>();
  return { ...real, commands: {} };
});

const jump = vi.hoisted(() => ({ reconcileNew: vi.fn(), reconcileEdit: vi.fn() }));
vi.mock("../lib/reconcile/jump", () => jump);

import Reconcile from "./Reconcile.svelte";
import { dateFormatState } from "../lib/state/dateformat.svelte";
import { selectOnFocus } from "../lib/ui/selectOnFocus";
import { listsState } from "../lib/state/lists.svelte";
import { reconcileState } from "../lib/state/reconcile.svelte";

const item = (id: number, amount: string, checked = false) => ({
  txn_id: id, date: "2026-01-05", check_num: "", payee_name: "Costco", memo: "", amount, checked,
});
const session = (difference: string, over: Record<string, unknown> = {}) =>
  ({
    reconciliation: { id: 5, account: 1, statement_date: "2026-01-31", statement_balance: "900.00", status: "in_progress" },
    payments: [item(10, "-100.00", true)],
    deposits: [item(11, "500.00")],
    opening: "0.00",
    checked_payments: "-100.00",
    checked_payment_count: 1,
    checked_deposits: "0.00",
    checked_deposit_count: 0,
    cleared_balance: "-100.00",
    difference,
    opening_check: { expected: "0.00", actual: "0.00", changed: [], matches: true },
    ...over,
  }) as never;

beforeEach(() => {
  cleanup();
  vi.restoreAllMocks();
  jump.reconcileNew.mockReset();
  jump.reconcileEdit.mockReset();
  vi.spyOn(reconcileState, "refresh").mockResolvedValue();
  listsState.today = "2026-02-10";
  listsState.accounts = [
    { id: 1, name: "Checking", status: "open", account_type: "checking" },
    { id: 2, name: "Brokerage", status: "open", account_type: "brokerage" },
  ] as never;
  listsState.categories = [];
  reconcileState.accountId = 1;
  reconcileState.session = null;
  reconcileState.opening = null;
  reconcileState.history = [];
  reconcileState.error = null;
  reconcileState.inProgress = [];
  reconcileState.offer = null;
});

describe("Reconcile view", () => {
  it("offers only accounts that can be reconciled", () => {
    render(Reconcile);
    const options = within(screen.getByLabelText("Account")).getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["Checking"]);
  });

  it("with no session, shows the statement form and the history", () => {
    reconcileState.opening = { expected: "1400.00", actual: "1400.00", changed: [], matches: true };
    reconcileState.history = [
      {
        reconciliation: { id: 4, account: 1, statement_date: "2025-12-31", statement_balance: "1400.00", opening_balance: "0.00", status: "finished" },
        item_count: 3,
        items_total: "1400.00",
      },
    ] as never;
    render(Reconcile);
    expect(screen.getByRole("button", { name: "Start reconciling" })).toBeTruthy();
    expect(screen.getByText("Opening balance: 1,400.00")).toBeTruthy();
    expect(screen.getByText("12/31/2025")).toBeTruthy();
    expect(screen.getByText("Finished")).toBeTruthy();
  });

  it("Finish waits for a zero difference", () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    expect((screen.getByRole("button", { name: "Finish" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: /Balance Adjustment/ }) as HTMLButtonElement).disabled).toBe(false);
    expect(screen.getByText("≠ Not yet zero")).toBeTruthy();
  });

  it("the session buttons run Abandon, Balance Adjustment, New, Finish (#72)", () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    const actions = screen.getByRole("button", { name: "Finish" }).parentElement as HTMLElement;
    const names = within(actions).getAllByRole("button").map((b) => b.textContent?.trim());
    expect(names).toEqual(["Abandon", "Balance Adjustment…", "New", "Finish"]);
  });

  it("a statement date left as month and day gets the year (#71)", async () => {
    reconcileState.opening = { expected: "0.00", actual: "0.00", changed: [], matches: true };
    render(Reconcile);
    const date = screen.getByLabelText("Statement date") as HTMLInputElement;
    await fireEvent.input(date, { target: { value: "1/31" } });
    await fireEvent.blur(date);
    expect(date.value).toBe("01/31/2026");
    const [interest, service] = screen.getAllByLabelText("Date") as HTMLInputElement[];
    await fireEvent.blur(interest);
    expect(interest.value).toBe("");
    await fireEvent.input(service, { target: { value: "nope" } });
    await fireEvent.blur(service);
    expect(service.value).toBe("nope");
  });

  it("a download's balance shows beside an empty form (#107)", async () => {
    listsState.accounts = [
      { id: 1, name: "Checking", status: "open", account_type: "checking" },
      { id: 3, name: "Sapphire", status: "open", account_type: "credit_card" },
    ] as never;
    reconcileState.opening = { expected: "0.00", actual: "0.00", changed: [], matches: true };
    reconcileState.offer = { account: 3, statement_date: "2026-01-28", statement_balance: "1234.56", in_review: 4 };
    render(Reconcile);
    const date = () => screen.getByLabelText("Statement date") as HTMLInputElement;
    // Another account's form is left alone.
    expect(date().value).toBe("");
    reconcileState.accountId = 3;
    // The statement's own date and balance are typed; the file's show.
    expect(await screen.findByText(/The download's balance on 01\/28\/2026 was\s+1,234\.56/)).toBeTruthy();
    const balance = () => screen.getByLabelText(/Ending balance/) as HTMLInputElement;
    expect(date().value).toBe("");
    expect(balance().value).toBe("");
    expect(screen.getByText(/4 rows of the download wait in Review entries/)).toBeTruthy();
    expect(reconcileState.offer).toBeNull();
    // Without a statement, one button takes both.
    await fireEvent.click(screen.getByRole("button", { name: "Use this balance" }));
    expect(date().value).toBe("01/28/2026");
    expect(balance().value).toBe("1,234.56");
  });

  it("the session's statement date gets the year too (#71)", async () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    const date = screen.getByLabelText("Statement date") as HTMLInputElement;
    await fireEvent.input(date, { target: { value: "2/5" } });
    await fireEvent.blur(date);
    expect(date.value).toBe("02/05/2026");
  });

  it("a zero difference is ready to finish and has nothing to adjust", () => {
    reconcileState.session = session("0.00");
    render(Reconcile);
    expect((screen.getByRole("button", { name: "Finish" }) as HTMLButtonElement).disabled).toBe(false);
    expect((screen.getByRole("button", { name: /Balance Adjustment/ }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText("✓ Ready to finish")).toBeTruthy();
  });

  it("lists items with their check state", () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    const boxes = screen.getAllByRole("checkbox") as HTMLInputElement[];
    // Two header check-alls, then one box per item.
    expect(boxes.map((b) => b.checked)).toEqual([true, true, false, false]);
  });

  // The download beside the register (RCN-090).
  const bank = (date: string, name: string, amount: string) => ({ date, name, check_num: "", amount });
  const download = (over: Record<string, unknown> = {}) => ({
    rows: [
      { bank: bank("2026-01-06", "COSTCO WHSE", "-100.00"), txn_id: 10, state: "matched" },
      { bank: bank("2026-01-07", "PAYROLL", "500.00"), txn_id: 11, state: "matched" },
      { bank: null, txn_id: 12, state: "not_in_download" },
      { bank: bank("2026-01-09", "KIOSK", "-5.00"), txn_id: null, state: "in_review" },
    ],
    first: "2026-01-02",
    last: "2026-01-31",
    starts_after: null,
    ends_early: false,
    ...over,
  });
  const compared = (over: Record<string, unknown> = {}) =>
    session("500.00", {
      payments: [item(10, "-100.00", true), { ...item(12, "-12.34"), payee_name: "Mistyped" }],
      download: download(over),
    });

  it("shows the download beside the register, only the register's rows to check", () => {
    reconcileState.session = compared();
    render(Reconcile);
    expect(screen.queryByRole("heading", { name: "Deposits" })).toBeNull();
    const [, both, , mine, theirs] = screen.getAllByRole("row");
    expect(within(both).getByText("COSTCO WHSE")).toBeTruthy();
    expect(within(both).getByText("Costco")).toBeTruthy();
    expect((within(both).getByRole("checkbox") as HTMLInputElement).checked).toBe(true);
    expect(within(mine).getByText("⚠ Not in download")).toBeTruthy();
    expect((within(mine).getByRole("checkbox") as HTMLInputElement).checked).toBe(false);
    expect(within(theirs).getByText("⚠ In Review entries")).toBeTruthy();
    expect(within(theirs).queryByRole("checkbox")).toBeNull();
    expect(screen.getByText(/2 in both; 2 to look at/)).toBeTruthy();
    expect(screen.queryByText(/downloaded row is dated/)).toBeNull();
  });

  it("checks all that agree with the download, and no other", async () => {
    reconcileState.session = compared();
    const check = vi.spyOn(reconcileState, "check").mockResolvedValue();
    render(Reconcile);
    await fireEvent.click(screen.getByRole("button", { name: "Check all in both" }));
    expect(check).toHaveBeenCalledWith([11], true);
  });

  it("warns when the download leaves days of the statement out", () => {
    reconcileState.session = compared({ starts_after: "2025-12-26", ends_early: true, last: "2026-01-20" });
    render(Reconcile);
    expect(screen.getByText(/first downloaded row is dated 01\/02\/2026, and the last statement ended 12\/26\/2025/)).toBeTruthy();
    expect(screen.getByText(/last downloaded row is dated 01\/20\/2026/)).toBeTruthy();
  });

  it("names the lists as Quicken does: checks for a bank, charges for a card", () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    const heads = () => screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(heads()).toEqual(expect.arrayContaining(["Payments and checks", "Deposits"]));
    expect(screen.getByText(/Checked payments and checks/)).toBeTruthy();
    cleanup();
    listsState.accounts = [{ id: 1, name: "Visa", status: "open", account_type: "credit_card" }] as never;
    render(Reconcile);
    expect(heads()).toEqual(expect.arrayContaining(["Charges and cash advances", "Payments and credits"]));
  });

  it("names a cash account's lists Amounts spent and Amounts received", () => {
    listsState.accounts = [{ id: 1, name: "Wallet", status: "open", account_type: "cash", investment: null }] as never;
    reconcileState.session = session("500.00");
    render(Reconcile);
    const heads = screen.getAllByRole("heading", { level: 2 }).map((h) => h.textContent);
    expect(heads).toEqual(expect.arrayContaining(["Amounts spent", "Amounts received"]));
    expect(screen.getByText(/Checked amounts spent/)).toBeTruthy();
  });

  it("calls a card's interest Finance charges", () => {
    listsState.accounts = [{ id: 1, name: "Visa", status: "open", account_type: "credit_card" }] as never;
    render(Reconcile);
    expect(screen.getByText(/Finance charges/)).toBeTruthy();
  });

  it("focusing a field selects what is in it, to type over", () => {
    // App.svelte installs this for the whole app.
    const stop = selectOnFocus(document);
    reconcileState.session = session("500.00");
    render(Reconcile);
    const balance = screen.getByLabelText("Ending balance") as HTMLInputElement;
    balance.focus();
    expect(balance.value).toBe("900.00");
    expect([balance.selectionStart, balance.selectionEnd]).toEqual([0, balance.value.length]);
    stop();
  });

  it("shows dates in the chosen format", () => {
    reconcileState.session = session("500.00");
    dateFormatState.set("ymd");
    try {
      render(Reconcile);
      expect((screen.getByLabelText("Statement date") as HTMLInputElement).value).toBe("2026-01-31");
      expect(screen.getAllByText("2026-01-05").length).toBe(2);
    } finally {
      dateFormatState.set("mdy");
    }
  });

  it("puts each checkbox by the amount", () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    const row = screen.getByRole("checkbox", { name: /Check Costco/, checked: false }).closest("tr")!;
    const cells = [...row.querySelectorAll("td")];
    expect(cells.at(-2)!.textContent).toBe("500.00");
    expect(cells.at(-1)!.querySelector("input[type=checkbox]")).toBeTruthy();
  });

  it("a click anywhere on a row toggles it", async () => {
    vi.useFakeTimers();
    try {
      reconcileState.session = session("500.00");
      const check = vi.spyOn(reconcileState, "check").mockResolvedValue(true as never);
      render(Reconcile);
      const unchecked = screen.getByRole("checkbox", { name: /Check Costco/, checked: false });
      (within(unchecked.closest("tr")!).getByText("500.00") as HTMLElement).click();
      // It shows at once, and waits to see whether a second click makes
      // a double click before it saves.
      await vi.advanceTimersByTimeAsync(0);
      expect((unchecked as HTMLInputElement).checked).toBe(true);
      expect(check).not.toHaveBeenCalled();
      vi.advanceTimersByTime(300);
      expect(check).toHaveBeenCalledWith([11], true);
      check.mockClear();
      const checked = screen.getAllByRole("checkbox", { name: /Check Costco/, checked: true })[0];
      (within(checked.closest("tr")!).getByText("Costco") as HTMLElement).click();
      vi.advanceTimersByTime(300);
      expect(check).toHaveBeenCalledWith([10], false);
      check.mockClear();
      // The checkbox itself toggles once, at once, not twice (11 shows
      // checked from the first click: this unchecks it).
      unchecked.click();
      expect(check).toHaveBeenCalledTimes(1);
      expect(check).toHaveBeenCalledWith([11], false);
      vi.advanceTimersByTime(300);
      expect(check).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });

  it("a double click opens the row in the register and checks nothing (RCN-080)", async () => {
    vi.useFakeTimers();
    try {
      reconcileState.session = session("500.00");
      const check = vi.spyOn(reconcileState, "check").mockResolvedValue(true as never);
      render(Reconcile);
      for (const [name, id] of [[/Check Costco/, 11]] as const) {
        const row = screen.getByRole("checkbox", { name, checked: false }).closest("tr")!;
        const cell = within(row).getByText("500.00");
        await fireEvent.click(cell, { detail: 1 });
        await fireEvent.click(cell, { detail: 2 });
        await fireEvent.dblClick(cell);
        vi.advanceTimersByTime(300);
        expect(jump.reconcileEdit).toHaveBeenCalledWith(id);
        // The first click's mark is taken back.
        expect(screen.getByRole("checkbox", { name, checked: false })).toBeTruthy();
      }
      // Either list: the checked payment too.
      const paid = screen.getAllByRole("checkbox", { name: /Check Costco/, checked: true })[0];
      await fireEvent.dblClick(within(paid.closest("tr")!).getByText("Costco"));
      expect(jump.reconcileEdit).toHaveBeenLastCalledWith(10);
      vi.advanceTimersByTime(300);
      expect(check).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("Enter on a row's checkbox opens it; Space is left to check", async () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    const box = screen.getByRole("checkbox", { name: /Check Costco/, checked: false });
    await fireEvent.keyDown(box, { key: " " });
    expect(jump.reconcileEdit).not.toHaveBeenCalled();
    await fireEvent.keyDown(box, { key: "Enter" });
    expect(jump.reconcileEdit).toHaveBeenCalledWith(11);
  });

  it("New opens the register to enter a transaction", async () => {
    reconcileState.session = session("500.00");
    render(Reconcile);
    await fireEvent.click(screen.getByRole("button", { name: "New" }));
    expect(jump.reconcileNew).toHaveBeenCalledTimes(1);
  });

  it("shown again with a session, it reads the session again", () => {
    const refresh = vi.mocked(reconcileState.refresh);
    render(Reconcile);
    expect(refresh).not.toHaveBeenCalled();
    cleanup();
    reconcileState.session = session("500.00");
    render(Reconcile);
    expect(refresh).toHaveBeenCalledTimes(1);
  });

  it("warns when reconciled transactions changed since the last statement", () => {
    reconcileState.session = session("0.00", {
      opening_check: {
        expected: "1400.00",
        actual: "1380.00",
        matches: false,
        changed: [{ txn_id: 9, date: "2026-01-05", was: "-100.00", now: "-120.00", action: "update" }],
      },
    });
    render(Reconcile);
    expect(screen.getByText(/Opening balance changed/)).toBeTruthy();
    expect(screen.getByText(/01\/05\/2026: was -100.00, now/)).toBeTruthy();
  });

  it("in a session, still lets another account be chosen, marking those in progress", () => {
    listsState.accounts = [
      { id: 1, name: "Checking", status: "open", account_type: "checking" },
      { id: 3, name: "Savings", status: "open", account_type: "savings" },
    ] as never;
    reconcileState.session = session("500.00");
    reconcileState.inProgress = [1];
    const select = vi.spyOn(reconcileState, "select").mockResolvedValue();
    render(Reconcile);
    const box = screen.getByLabelText("Account") as HTMLSelectElement;
    expect(box.disabled).toBe(false);
    expect(within(box).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Checking (in progress)",
      "Savings",
    ]);
    box.value = "3";
    box.dispatchEvent(new Event("change", { bubbles: true }));
    expect(select).toHaveBeenCalledWith(3);
    select.mockRestore();
  });
});
