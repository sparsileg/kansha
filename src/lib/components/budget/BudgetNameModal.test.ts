import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });

const row = (category: number, average: string, largest: string, largest_month: number, spike = false) => ({
  category,
  average,
  largest,
  largest_month,
  spike,
});
// Largest month first, as Rust sends them.
let recent = [row(4, "5000.00", "5000.00", 1), row(3, "100.00", "1200.00", 3), row(1, "400.00", "450.00", 7), row(2, "50.00", "50.00", 1)];
const budgetCreate = vi.fn((name: string, year: number, _source: BudgetSource, _spikes: number[]) =>
  ok({ id: 7, name, categories: [], years: [year] }),
);
const budgetChoices = vi.fn((s: BudgetSource) =>
  ok(
    s.kind === "recent"
      ? { from: "2025-12-01", to: "2026-11-30", rows: recent }
      : { from: `${s.year}-01-01`, to: s.year === 2026 ? "2026-11-30" : `${s.year}-12-31`, rows: recent.slice(1, 3) },
  ),
);

const budgetCopyToYear = vi.fn((..._a: unknown[]) => ok({ id: 8, name: "2027", categories: [], years: [2027] }));

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      budgetSourceYears: () => ok([2026, 2025]),
      budgetChoices: (s: BudgetSource) => budgetChoices(s),
      budgetCreate: (n: string, y: number, s: BudgetSource, c: number[]) => budgetCreate(n, y, s, c),
      budgetCopyToYear: (...a: unknown[]) => budgetCopyToYear(...a),
      budgetList: () => ok([]),
    },
  };
});

import type { BudgetSource, Category } from "../../types/bindings";
import { budgetState, nameFor } from "../../state/budget.svelte";
import { listsState } from "../../state/lists.svelte";
import BudgetNameModal from "./BudgetNameModal.svelte";

const open = vi.spyOn(budgetState, "open").mockImplementation(() => {});
const box = (name: string) => screen.getByRole("combobox", { name }) as HTMLSelectElement;
const pick = (name: string, text: string) => {
  const s = box(name);
  s.selectedIndex = [...s.options].findIndex((o) => o.text === text);
  return fireEvent.change(s);
};
const side = (name: RegExp) => screen.getByRole("region", { name });
const names = (name: RegExp) =>
  within(side(name))
    .queryAllByRole("listitem")
    .map((li) => li.querySelector(".name")!.textContent);
const click = (on: RegExp, name: RegExp) => fireEvent.click(within(side(on)).getByRole("button", { name }));
const LEFT = /^Averaged/;
const RIGHT = /^Spikes/;

async function show() {
  budgetState.naming = { mode: "create", id: null, name: "" };
  render(BudgetNameModal);
  await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Plan" } });
  await waitFor(() => expect(box("Amounts from").options.length).toBe(3));
  await waitFor(() => expect(side(LEFT)).toBeTruthy());
}
const save = () => fireEvent.click(screen.getByRole("button", { name: "OK" }));

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  recent = recent.map((r) => ({ ...r, spike: false }));
  listsState.today = "2026-12-22";
  listsState.categories = ["Groceries", "Phone", "Insurance", "Salary"].map(
    (name, i) => ({ id: i + 1, name, parent: null, kind: name === "Salary" ? "income" : "expense", hidden: false }) as unknown as Category,
  );
});

describe("Create Budget… (BUD-020)", () => {
  it("averages every category over the last 12 whole months unless told otherwise", async () => {
    await show();
    expect(names(LEFT)).toEqual(["Groceries", "Insurance", "Phone", "Salary"]);
    expect(names(RIGHT)).toEqual([]);
    expect(screen.getByText(/December 2025 to November 2026/)).toBeTruthy();
    expect(within(side(LEFT)).getByRole("button", { name: /Insurance 100 1,200 Mar/ })).toBeTruthy();
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2026, { kind: "recent" }, []));
    await waitFor(() => expect(open).toHaveBeenCalledWith(7, 2026));
  });

  it("a click moves a category to the spikes, another moves it back", async () => {
    await show();
    await click(LEFT, /^Insurance/);
    await click(LEFT, /^Phone/);
    expect(names(LEFT)).toEqual(["Groceries", "Salary"]);
    expect(names(RIGHT)).toEqual(["Insurance", "Phone"]);
    await click(RIGHT, /^Phone/);
    expect(names(RIGHT)).toEqual(["Insurance"]);
    await pick("Budget for", "2027");
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2027, { kind: "recent" }, [3]));
  });

  it("is for the year in its name, until another is picked", async () => {
    await show();
    const type = (value: string) => fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value } });
    expect(box("Budget for").value).toBe("2026");
    await type("2027");
    expect(box("Budget for").value).toBe("2027");
    await pick("Budget for", "2028");
    await type("2027 plan");
    expect(box("Budget for").value).toBe("2028");
    await type("Plan 1999");
    expect(box("Budget for").value).toBe("2028");
    await type("2026");
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("2026", 2026, { kind: "recent" }, []));
  });

  it("moves all, either way", async () => {
    await show();
    await click(LEFT, /Move all/);
    expect(names(LEFT)).toEqual([]);
    expect(names(RIGHT)).toHaveLength(4);
    await click(RIGHT, /Move all/);
    expect(names(RIGHT)).toEqual([]);
  });

  it("starts with the last budget's spikes on the right", async () => {
    recent = recent.map((r) => ({ ...r, spike: r.category === 3 }));
    await show();
    expect(names(RIGHT)).toEqual(["Insurance"]);
    await click(RIGHT, /^Insurance/);
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2026, { kind: "recent" }, []));
  });

  it("takes a year instead, keeping what was moved", async () => {
    await show();
    await click(LEFT, /^Insurance/);
    await pick("Amounts from", "2026");
    await waitFor(() => expect(names(LEFT)).toEqual(["Groceries"]));
    expect(names(RIGHT)).toEqual(["Insurance"]);
    expect(screen.getByText(/2026 isn't over/)).toBeTruthy();
    await pick("Amounts from", "2025");
    await waitFor(() => expect(screen.getByText(/January 2025 to December 2025/)).toBeTruthy());
    expect(screen.queryByText(/isn't over/)).toBeNull();
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2026, { kind: "year", year: 2025 }, [3]));
  });

  it("sorts by the largest month", async () => {
    await show();
    await pick("Sort by", "Largest month");
    expect(names(LEFT)).toEqual(["Insurance", "Groceries", "Phone", "Salary"]);
  });
});

describe("a separate budget for a new year (BUD-050)", () => {
  it("suggests a name from the old one", () => {
    expect(nameFor("2026", 2026, 2027)).toBe("2027");
    expect(nameFor("Lean 2026", 2026, 2025)).toBe("Lean 2025");
    expect(nameFor("Household", 2026, 2027)).toBe("Household 2027");
    expect(nameFor("Plan 12026", 2026, 2027)).toBe("Plan 12026 2027");
  });

  it("copies the year to a new budget and goes on to it", async () => {
    const goOn = vi.spyOn(budgetState, "goOn").mockImplementation(() => {});
    const win = { budget: 1, view: "annual", year: 2026, show: "budget", closed: [], period: "monthly", at: null } as const;
    budgetState.list = [{ id: 1, name: "2026", categories: [], years: [2026] }];
    budgetState.naming = { mode: "year", id: 1, name: "2027", to: { from: 2026, year: 2027, at: null, win: { ...win, closed: [] } } };
    render(BudgetNameModal);
    expect(screen.getByText("Create budget for 2027")).toBeTruthy();
    const name = screen.getByRole("textbox", { name: "Name" }) as HTMLInputElement;
    expect(name.value).toBe("2027");
    await fireEvent.input(name, { target: { value: "Next" } });
    await save();
    await waitFor(() => expect(budgetCopyToYear).toHaveBeenCalledWith(1, "Next", 2026, 2027));
    await waitFor(() => expect(goOn).toHaveBeenCalledWith(expect.objectContaining({ budget: 1, show: "budget" }), 8, 2027, null));
    expect(budgetState.naming).toBeNull();
  });
});
