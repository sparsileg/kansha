import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });

const fig = (budget: string, actual: string, balance: string) => ({ budget, actual, balance });
const zero = fig("0.00", "0.00", "0.00");
const SHORT = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const LONG = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

function row(category: number | null, prefix: string, name: string, oct = zero, children: unknown[] = []) {
  const months = Array.from({ length: 12 }, (_, i) => (i === 9 ? oct : zero));
  return {
    category,
    prefix,
    name,
    months,
    to_date: oct,
    year: oct,
    entered: Array.from({ length: 12 }, (_, i) => (i === 9 ? "102.50" : "0.00")),
    counted: category === null ? [9] : [category],
    children,
  };
}

const view = {
  budget: { id: 1, name: "Household", categories: [3], years: [2026] },
  year: 2026,
  held: true,
  current: 10,
  to_date: 10,
  columns: SHORT.map((short, i) => ({
    month: i + 1,
    short,
    long: LONG[i],
    from: `2026-${String(i + 1).padStart(2, "0")}-01`,
    to: `2026-${String(i + 1).padStart(2, "0")}-28`,
    // December has an actual entered ahead.
    detailed: i < 10 || i === 11,
  })),
  summary: { range: "Jan 2026 - Dec 2026", spending: "105.00", budget: "103.00", amount: "2.00", over: true, bar: { end: 666, budgeted: true, used: 666, past: 13, beyond: false } },
  groups: [
    {
      kind: "expense",
      total: row(null, "", "Expenses", fig("103.00", "105.00", "-2.00")),
      rows: [row(3, "Food: ", "Groceries", fig("103.00", "80.00", "23.00"))],
      other: row(null, "", "Everything Else", fig("0.00", "25.00", "-25.00"), [row(9, "", "Fun", fig("0.00", "25.00", "-25.00"))]),
    },
    { kind: "income", total: row(null, "", "Income", zero), rows: [], other: null },
  ],
  total: row(null, "", "Total", fig("-103.00", "-105.00", "2.00")),
};

const budgetAnnual = vi.fn(() => ok(view));
const budgetSet = vi.fn(() => ok(null));
const budgetCopyMonth = vi.fn(() => ok(null));
const budgetYearCreate = vi.fn(() => ok(view.budget));
const openWith = vi.fn();
const budgetSetAverage = vi.fn(() => ok("110.00"));

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      budgetAnnual: (...a: unknown[]) => budgetAnnual(...(a as [])),
      budgetSet: (...a: unknown[]) => budgetSet(...(a as [])),
      budgetCopyMonth: (...a: unknown[]) => budgetCopyMonth(...(a as [])),
      budgetYearCreate: (...a: unknown[]) => budgetYearCreate(...(a as [])),
      budgetSetAverage: (...a: unknown[]) => budgetSetAverage(...(a as [])),
      reportDefaults: (kind: string) => Promise.resolve({ kind, range: { preset: "yearly", from: null, to: null }, interval: "none" }),
      budgetList: () => ok([view.budget]),
    },
  };
});

import BudgetWindow from "./BudgetWindow.svelte";
import { budgetState } from "../../state/budget.svelte";
import { confirmState } from "../../state/confirm.svelte";
import { reportState } from "../../state/reports.svelte";
import { windowState } from "../../state/windows.svelte";

function open(): number {
  budgetState.open(1, 2026);
  return windowState.shown!;
}

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  budgetState.list = [view.budget] as never;
});

describe("BudgetWindow, Annual View", () => {
  it("shows whole dollars, the path with the name bold, and Everything Else actual only", async () => {
    render(BudgetWindow, { id: open() });
    await screen.findByText("Groceries");
    expect(screen.getByText("Groceries").tagName).toBe("B");
    expect(screen.getByText("Food:")).toBeTruthy();
    const cell = screen.getByLabelText("Food: Groceries October budget") as HTMLInputElement;
    expect(cell.value).toBe("103");
    // Over budget says so in words, not only color.
    expect(screen.getByText(/⚠ \$2 OVER/)).toBeTruthy();
    const other = screen.getByText("Everything Else").closest("tr")!;
    expect(other.querySelectorAll("input")).toHaveLength(0);
    expect(other.textContent).toContain("25");
    expect(other.textContent).not.toContain("-25");
  });

  it("names the figure in the to-date and year headings (BUD-070)", async () => {
    const id = open();
    const w = budgetState.win(id)!;
    w.year = 2026;
    render(BudgetWindow, { id });
    for (const [show, name] of [
      ["details", "Balance"],
      ["budget", "Budget"],
      ["balance", "Balance"],
      ["actual", "Actual"],
    ] as const) {
      w.show = show;
      await screen.findByRole("columnheader", { name: `${name} to date` });
      expect(screen.getByRole("columnheader", { name: `2026 ${name}` })).toBeTruthy();
    }
  });

  it("Details shows three columns for a coming month with an actual (BUD-070)", async () => {
    const id = open();
    Object.assign(budgetState.win(id)!, { show: "details", year: 2026 });
    render(BudgetWindow, { id });
    await screen.findByText("Groceries");
    const span = (month: string) => (screen.getByText(month, { selector: "th.month" }) as HTMLTableCellElement).colSpan;
    expect(["Oct", "Nov", "Dec"].map(span)).toEqual([3, 1, 3]);
  });

  it("collapses a month to its name, in every Show choice, and opens it again (BUD-070)", async () => {
    render(BudgetWindow, { id: open() });
    await screen.findByRole("button", { name: "Collapse March" });
    const heads = () => screen.getAllByRole("columnheader", { name: "Actual" }).length;
    const before = heads();
    const total = () => screen.getByRole("columnheader", { name: "Balance to date" });
    await fireEvent.click(screen.getByRole("button", { name: "Collapse March" }));
    expect(heads()).toBe(before - 1);
    expect(screen.queryByRole("button", { name: "March budget copy options" })).toBeNull();
    expect(total()).toBeTruthy();
    // Every body row keeps one cell for it.
    const widths = [...document.querySelectorAll("tbody tr")].map((r) => [...r.children].reduce((n, c) => n + (c as HTMLTableCellElement).colSpan, 0));
    expect(new Set(widths).size).toBe(1);

    await fireEvent.change(screen.getByRole("combobox", { name: "Show" }), { target: { value: "budget" } });
    expect(screen.getByRole("button", { name: "Expand March" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Expand March" }));
    expect(screen.getByRole("button", { name: "March budget copy options" })).toBeTruthy();
  });

  it("Collapse months and Expand months do all twelve, greyed when there is nothing to do (BUD-070)", async () => {
    render(BudgetWindow, { id: open() });
    await screen.findByRole("button", { name: "Collapse March" });
    const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
    expect(button("Expand months").disabled).toBe(true);
    await fireEvent.click(button("Collapse months"));
    expect(screen.getAllByRole("button", { name: /^Expand (?!months)/ })).toHaveLength(12);
    expect(button("Collapse months").disabled).toBe(true);
    await fireEvent.click(button("Expand months"));
    expect(screen.getAllByRole("button", { name: /^Collapse (?!months)/ })).toHaveLength(12);
  });

  it("gives figure cells no class the window itself carries", async () => {
    // A shared class pulled the window's flex layout onto every budget
    // cell, stacking a row's months in one column.
    const { container } = render(BudgetWindow, { id: open() });
    const cell = await screen.findByLabelText("Food: Groceries October budget");
    const root = container.firstElementChild!;
    const td = cell.closest("td")!;
    const shared = [...td.classList].filter((c) => !c.startsWith("svelte-") && root.classList.contains(c));
    expect(shared).toEqual([]);
  });

  it("offers a row's copy icon only where budgets are shown", async () => {
    const id = open();
    render(BudgetWindow, { id });
    await screen.findByText("Groceries");
    expect(screen.getByRole("button", { name: "Copy a month across this row" })).toBeTruthy();
    budgetState.win(id)!.show = "actual";
    await waitFor(() => expect(screen.queryByRole("button", { name: "Copy a month across this row" })).toBeNull());
    budgetState.win(id)!.show = "details";
  });

  it("edits a month's budget as entered and saves it on blur", async () => {
    render(BudgetWindow, { id: open() });
    const cell = (await screen.findByLabelText("Food: Groceries October budget")) as HTMLInputElement;
    await fireEvent.focus(cell);
    expect(cell.value).toBe("102.50");
    await fireEvent.input(cell, { target: { value: "120" } });
    await fireEvent.blur(cell);
    await waitFor(() => expect(budgetSet).toHaveBeenCalledWith(1, 3, 2026, 10, "120.00"));
  });

  it("copies a month from its Budget heading's menu", async () => {
    render(BudgetWindow, { id: open() });
    await fireEvent.click(await screen.findByRole("button", { name: "March budget copy options" }));
    await fireEvent.click(screen.getByRole("menuitem", { name: "Copy March budgets to all future months in 2026" }));
    await waitFor(() => expect(budgetCopyMonth).toHaveBeenCalledWith(1, 2026, 3, "future", null));
  });

  it("names the category in a row's copy menu", async () => {
    render(BudgetWindow, { id: open() });
    await screen.findByText("Groceries");
    await fireEvent.click(screen.getByRole("button", { name: "Copy a month across this row" }));
    expect(screen.getByRole("menuitem", { name: /^Copy October Food: Groceries budget to all future months in 2026$/ })).toBeTruthy();
  });

  it("a Budget cell's menu applies forward, to all, or sets the average", async () => {
    render(BudgetWindow, { id: open() });
    const opts = () => screen.findByRole("button", { name: "Food: Groceries October budget options" });
    await fireEvent.click(await opts());
    await fireEvent.click(screen.getByRole("menuitem", { name: "Apply forward to the end of 2026" }));
    await waitFor(() => expect(budgetCopyMonth).toHaveBeenCalledWith(1, 2026, 10, "future", 3));
    await fireEvent.click(await opts());
    await fireEvent.click(screen.getByRole("menuitem", { name: "Apply to all 2026" }));
    await waitFor(() => expect(budgetCopyMonth).toHaveBeenCalledWith(1, 2026, 10, "all", 3));
    await fireEvent.click(await opts());
    await fireEvent.click(
      screen.getByRole("menuitem", { name: "Set October budget based on average monthly values in this category" }),
    );
    await waitFor(() => expect(budgetSetAverage).toHaveBeenCalledWith(1, 3, 2026, 10));
  });

  it("shows the figure header row in every Show choice", async () => {
    const id = open();
    render(BudgetWindow, { id });
    await screen.findByText("Groceries");
    budgetState.win(id)!.show = "actual";
    await waitFor(() => expect(screen.getAllByRole("columnheader", { name: "Actual" }).length).toBe(12));
    budgetState.win(id)!.show = "details";
  });

  it("the ☰ menu opens the report on this budget: this year, or its years side by side (BUD-090)", async () => {
    vi.spyOn(reportState, "openWith").mockImplementation((s) => openWith(s));
    render(BudgetWindow, { id: open() });
    await screen.findByText("Groceries");
    await fireEvent.click(screen.getByRole("button", { name: "Budget actions" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Budget reports: Current budget" }));
    await waitFor(() =>
      expect(openWith).toHaveBeenCalledWith(
        expect.objectContaining({ kind: "budget_actual", budget: 1, interval: "none", range: { preset: "yearly", from: null, to: null } }),
      ),
    );
    await fireEvent.click(screen.getByRole("button", { name: "Budget actions" }));
    await fireEvent.click(await screen.findByRole("menuitem", { name: "Budget reports: Historical budgets" }));
    await waitFor(() =>
      expect(openWith).toHaveBeenLastCalledWith(
        expect.objectContaining({ budget: 1, interval: "year", range: { preset: "all_dates", from: null, to: null } }),
      ),
    );
  });

  const CHOICES = [
    "Create a separate budget for 2027…",
    "Add 2027 to this budget, with 2026's amounts",
    "Add 2027 to this budget, categories only",
  ];
  it("a separate budget for a new year asks its name (BUD-050)", async () => {
    budgetYearCreate.mockClear();
    const id = open();
    render(BudgetWindow, { id });
    await screen.findByText("Groceries");
    vi.spyOn(confirmState, "choose").mockResolvedValue(CHOICES[0]);
    await fireEvent.click(screen.getByRole("button", { name: "Next year" }));
    await waitFor(() => expect(budgetState.naming).toMatchObject({ mode: "year", id: 1, name: "Household 2027", to: { from: 2026, year: 2027, at: null } }));
    expect(budgetState.win(id)!.year).toBe(2026);
    expect(budgetYearCreate).not.toHaveBeenCalled();
    budgetState.naming = null;
  });

  it("asks before moving to a year the budget lacks", async () => {
    render(BudgetWindow, { id: open() });
    await screen.findByText("Groceries");
    const choose = vi.spyOn(confirmState, "choose").mockResolvedValue("Add 2027 to this budget, with 2026's amounts");
    await fireEvent.click(screen.getByRole("button", { name: "Next year" }));
    await waitFor(() => expect(budgetYearCreate).toHaveBeenCalledWith(1, 2027, 2026));
    expect(choose).toHaveBeenCalledWith("“Household” has no budget for 2027.", CHOICES);
    choose.mockResolvedValue(null);
    budgetYearCreate.mockClear();
    await fireEvent.click(screen.getByRole("button", { name: "Previous year" }));
    expect(budgetYearCreate).not.toHaveBeenCalled();
  });
  it("◀ ▶ go on to the budget that holds the year, looking the same (BUD-050)", async () => {
    budgetState.list = [view.budget, { ...view.budget, id: 2, name: "Next", years: [2027] }] as never;
    const choose = vi.spyOn(confirmState, "choose").mockResolvedValue(null);
    const id = open();
    Object.assign(budgetState.win(id)!, { show: "budget", year: 2026 });
    render(BudgetWindow, { id });
    await screen.findByText("Groceries");
    await fireEvent.click(screen.getByRole("button", { name: "Next year" }));
    await waitFor(() => expect(windowState.shown).not.toBe(id));
    expect(budgetState.win(windowState.shown!)).toMatchObject({ budget: 2, year: 2027, show: "budget" });
    expect(budgetState.win(id)!.year).toBe(2026);
    expect(choose).not.toHaveBeenCalled();
    await budgetState.closeBudget(2);
  });

  it("asks when two budgets hold the year, offering each (BUD-050)", async () => {
    const next = (id: number, name: string) => ({ ...view.budget, id, name, years: [2027] });
    budgetState.list = [view.budget, next(2, "Next"), next(3, "Lean")] as never;
    const choose = vi.spyOn(confirmState, "choose").mockResolvedValue("Open “Lean”");
    const id = open();
    budgetState.win(id)!.year = 2026;
    render(BudgetWindow, { id });
    await screen.findByText("Groceries");
    await fireEvent.click(screen.getByRole("button", { name: "Next year" }));
    await waitFor(() => expect(budgetState.win(windowState.shown!)).toMatchObject({ budget: 3, year: 2027 }));
    expect(choose.mock.calls[0][1]).toEqual(["Open “Next”", "Open “Lean”", ...CHOICES]);
    expect(budgetYearCreate).not.toHaveBeenCalled();
    await budgetState.closeBudget(3);
  });

});
