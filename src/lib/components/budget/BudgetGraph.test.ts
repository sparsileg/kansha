import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

/** A bar as Rust gives it. */
const bar = (used: number, past = 0, more = {}) => ({ end: 666, budgeted: true, used, past, beyond: false, ...more });

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });

const fig = (budget: string, actual: string, balance: string) => ({ budget, actual, balance });
function row(category: number | null, prefix: string, name: string, f: ReturnType<typeof fig>, more = {}) {
  return {
    category,
    prefix,
    name,
    figures: f,
    entered: f.budget,
    standing: "left",
    amount: "23.00",
    bar: bar(533),
    counted: category === null ? [9] : [category],
    children: [],
    ...more,
  };
}
const over = row(4, "", "Dining", fig("100.00", "150.00", "-50.00"), { standing: "over", amount: "50.00", bar: bar(666, 333) });
const view = (more = {}) => ({
  budget: { id: 1, name: "Household", categories: [3], years: [2026] },
  period: "monthly",
  at: { year: 2026, index: 10 },
  prev: { year: 2026, index: 9 },
  next: { year: 2026, index: 11 },
  title: "October 2026",
  missing_year: null,
  editable: true,
  from: "2026-10-01",
  to: "2026-10-31",
  summary: { range: "Oct 2026", spending: "230.00", budget: "203.00", amount: "27.00", over: true, bar: bar(666, 88) },
  groups: [
    {
      kind: "expense",
      total: row(null, "", "Expenses", fig("203.00", "230.00", "-27.00")),
      rows: [row(3, "Food: ", "Groceries", fig("103.00", "80.00", "23.00")), over],
      other: null,
    },
  ],
  total: row(null, "", "Total", fig("-203.00", "-230.00", "27.00"), { bar: null }),
  ...more,
});

const budgetGraph = vi.fn((..._a: unknown[]) => ok(view()));
const budgetSetPeriod = vi.fn((..._a: unknown[]) => ok(null));
const budgetYearCreate = vi.fn((..._a: unknown[]) => ok(null));

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      budgetGraph: (...a: unknown[]) => budgetGraph(...a),
      budgetSetPeriod: (...a: unknown[]) => budgetSetPeriod(...a),
      budgetYearCreate: (...a: unknown[]) => budgetYearCreate(...a),
      budgetList: () => ok([]),
    },
  };
});

import BudgetWindow from "./BudgetWindow.svelte";
import { budgetState } from "../../state/budget.svelte";
import { confirmState } from "../../state/confirm.svelte";
import { windowState } from "../../state/windows.svelte";

function open() {
  budgetState.open(1, 2026);
  const id = windowState.shown!;
  const w = budgetState.win(id)!;
  w.view = "graph";
  w.period = "monthly";
  w.at = null;
  render(BudgetWindow, { id });
  return w;
}

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  budgetGraph.mockImplementation(() => ok(view()));
  budgetState.list = [view().budget] as never;
});

describe("Graph View (BUD-060)", () => {
  it("says each row's standing in words, not color alone", async () => {
    open();
    expect((await screen.findAllByText("23 left")).length).toBeGreaterThan(0);
    expect(screen.getByText("⚠ 50 over")).toBeTruthy();
    expect(screen.getByLabelText("Spending summary")).toBeTruthy();
  });

  const cells = (name: RegExp) => within(screen.getByRole("rowheader", { name }).closest("tr")!);
  const parts = (name: RegExp) =>
    [...screen.getByRole("rowheader", { name }).closest("tr")!.querySelectorAll<HTMLElement>(".bar i")].map((i) =>
      [...i.classList].filter((c) => !c.startsWith("s-") && !c.startsWith("svelte")).join(" "),
    );

  it("draws the budget, the actual over it, and stripes only past the budget", async () => {
    open();
    await screen.findByText("⚠ 50 over");
    expect(parts(/Groceries/)).toEqual(["left", "actual", "end"]);
    expect(parts(/Dining/)).toEqual(["left", "actual", "past over", "end"]);
    expect(screen.getByRole("list", { name: "Key to the bars" }).textContent).toContain("Budget left");
    // The actual is beside the bar, not on it, and opens its transactions.
    expect(cells(/Dining/).getByRole("button", { name: "150" }).closest(".bar")).toBeNull();
  });

  it("shows extra income solid, with no warning", async () => {
    const interest = row(5, "", "Interest", fig("100.00", "200.00", "-100.00"), {
      standing: "more",
      amount: "100.00",
      bar: bar(666, 334, { beyond: true }),
    });
    const salary = row(6, "", "Salary", fig("100.00", "80.00", "20.00"), { standing: "to_come", amount: "20.00" });
    const total = row(null, "", "Income", fig("200.00", "280.00", "-80.00"), { standing: "more", amount: "80.00", bar: bar(666, 266) });
    budgetGraph.mockImplementation(() => ok(view({ groups: [{ kind: "income", total, rows: [interest, salary], other: null }] }) as never));
    open();
    expect(await screen.findByText("100 more than budgeted")).toBeTruthy();
    expect(screen.getByText("20 to come")).toBeTruthy();
    expect(parts(/Interest/)).toEqual(["left", "actual", "past actual beyond", "arrow extra", "end"]);
    expect(cells(/Interest/).queryByText(/⚠/)).toBeNull();
  });

  it("says No budget where nothing is budgeted, spent or not", async () => {
    const none = (past: number) => bar(0, past, { budgeted: false });
    const v = view();
    v.groups[0].rows.push(
      row(5, "", "Pets", fig("0.00", "0.00", "0.00"), { bar: none(0) }),
      row(6, "", "Toys", fig("0.00", "9.00", "-9.00"), { standing: "over", bar: none(334) }),
      row(7, "", "Refunds", fig("-9.00", "-9.00", "0.00"), { bar: none(0) }),
    );
    budgetGraph.mockImplementationOnce(() => ok(v));
    open();
    const says = async (name: RegExp) => within(await screen.findByRole("row", { name })).queryByText("No budget") !== null;
    expect(await says(/Pets/)).toBe(true);
    expect(await says(/Toys/)).toBe(true);
    // A negative budget is a budget.
    expect(await says(/Refunds/)).toBe(false);
    expect(await says(/Groceries/)).toBe(false);
  });

  it("moves between periods, and a new period starts on the current one", async () => {
    const w = open();
    fireEvent.click(await screen.findByRole("button", { name: "Previous period" }));
    await waitFor(() => expect(w.at).toEqual({ year: 2026, index: 9 }));
    const select = screen.getByLabelText("Period") as HTMLSelectElement;
    await fireEvent.change(select, { target: { value: "quarterly" } });
    expect(w.period).toBe("quarterly");
    expect(w.at).toBeNull();
  });

  it("spreads an edited amount over the period", async () => {
    open();
    const box = (await screen.findByLabelText("Food: Groceries budget for the period")) as HTMLInputElement;
    await fireEvent.focus(box);
    await fireEvent.input(box, { target: { value: "300" } });
    await fireEvent.blur(box);
    await waitFor(() => expect(budgetSetPeriod).toHaveBeenCalled());
    expect(budgetSetPeriod.mock.calls[0]).toEqual([1, 3, "monthly", { year: 2026, index: 10 }, "300.00"]);
  });

  it("leaves the budget alone when nothing was typed", async () => {
    open();
    const box = await screen.findByLabelText("Food: Groceries budget for the period");
    await fireEvent.focus(box);
    await fireEvent.blur(box);
    expect(budgetSetPeriod).not.toHaveBeenCalled();
  });

  it("asks before moving to a year the budget lacks, and stays on cancel (BUD-050)", async () => {
    budgetGraph.mockImplementation(() => ok(view({ prev: { year: 2025, index: 12 } })));
    const choose = vi.spyOn(confirmState, "choose").mockResolvedValue(null);
    const w = open();
    fireEvent.click(await screen.findByRole("button", { name: "Previous period" }));
    await waitFor(() => expect(choose).toHaveBeenCalled());
    expect(w.at).toBeNull();
    expect(budgetYearCreate).not.toHaveBeenCalled();
  });

  it("offers the other budget that holds a missing year (BUD-050)", async () => {
    budgetGraph.mockImplementation(() => ok(view({ missing_year: 2025, at: { year: 2025, index: 12 } })));
    const w = open();
    w.at = { year: 2025, index: 12 };
    expect(await screen.findByRole("button", { name: "Create 2025…" })).toBeTruthy();
    budgetState.list = [view().budget, { ...view().budget, id: 2, name: "Older", years: [2025] }] as never;
    await fireEvent.click(await screen.findByRole("button", { name: "Open “Older”" }));
    await waitFor(() =>
      expect(budgetState.win(windowState.shown!)).toMatchObject({ budget: 2, view: "graph", period: "monthly", at: { year: 2025, index: 12 } }),
    );
    expect(budgetYearCreate).not.toHaveBeenCalled();
    await budgetState.closeBudget(2);
  });

  it("shows budgets as text when the period can't be edited", async () => {
    budgetGraph.mockImplementation(() => ok(view({ editable: false, at: null, title: "" })));
    open();
    await screen.findAllByText("23 left");
    expect(screen.queryByLabelText("Food: Groceries budget for the period")).toBeNull();
    expect(screen.queryByRole("button", { name: "Previous period" })).toBeNull();
  });
});
