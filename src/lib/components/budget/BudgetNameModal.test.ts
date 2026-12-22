import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });

let years = [2026, 2025, 2023];
const budgetCreate = vi.fn((name: string, year: number, _start: BudgetStart) =>
  ok({ id: 7, name, categories: [], years: [year] }),
);
const budgetBlend = vi.fn((y: number) => ok({ averaged: y === 2026 ? [1, 2] : [1], kept: [3] }));

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      budgetActualYears: () => ok(years),
      budgetCreate: (n: string, y: number, f: BudgetStart) => budgetCreate(n, y, f),
      budgetBlend: (y: number) => budgetBlend(y),
      budgetList: () => ok([]),
    },
  };
});

import type { BudgetStart } from "../../types/bindings";
import { budgetState } from "../../state/budget.svelte";
import { listsState } from "../../state/lists.svelte";
import BudgetNameModal from "./BudgetNameModal.svelte";

const open = vi.spyOn(budgetState, "open").mockImplementation(() => {});
const box = (name: string) => screen.getByRole("combobox", { name }) as HTMLSelectElement;
const pick = (name: string, value: string) => fireEvent.change(box(name), { target: { value } });

async function show() {
  budgetState.naming = { mode: "create", id: null, name: "" };
  render(BudgetNameModal);
  await fireEvent.input(screen.getByRole("textbox", { name: "Name" }), { target: { value: "Plan" } });
  await waitFor(() => expect(box("Year to copy").options.length).toBe(years.length));
}
const save = () => fireEvent.click(screen.getByRole("button", { name: "OK" }));

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  years = [2026, 2025, 2023];
  listsState.today = "2026-12-22";
});

describe("Create Budget… (BUD-020)", () => {
  it("makes this year from the average unless told otherwise", async () => {
    await show();
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2026, { kind: "average" }));
    await waitFor(() => expect(open).toHaveBeenCalledWith(7, 2026));
  });

  it("starts the year to copy on the latest before the budget's", async () => {
    await show();
    expect([...box("Budget for").options].map((o) => o.text)).toEqual(["2026", "2027", "2028"]);
    expect(box("Year to copy").value).toBe("2025");
    await pick("Budget for", "2027");
    expect(box("Year to copy").value).toBe("2026");
    await pick("Budget for", "2028");
    expect(box("Year to copy").value).toBe("2026");
    await fireEvent.click(screen.getByRole("radio", { name: "A year's actuals" }));
    expect(screen.getByText(/2026 isn't over/)).toBeTruthy();
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2028, { kind: "actuals", year: 2026 }));
    await waitFor(() => expect(open).toHaveBeenCalledWith(7, 2028));
  });

  it("keeps a year picked by hand", async () => {
    await show();
    expect(box("Year to copy").disabled).toBe(true);
    await fireEvent.click(screen.getByRole("radio", { name: "A year's actuals" }));
    await pick("Year to copy", "2023");
    await pick("Budget for", "2027");
    expect(box("Year to copy").value).toBe("2023");
    expect(screen.queryByText(/isn't over/)).toBeNull();
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2027, { kind: "actuals", year: 2023 }));
  });

  it("averages the steady categories, and lists which", async () => {
    vi.spyOn(listsState, "categoryPath").mockImplementation((id) => ["", "Groceries", "Phone", "Gifts"][id]!);
    await show();
    await fireEvent.click(screen.getByRole("radio", { name: /steady categories averaged/ }));
    await waitFor(() => expect(screen.getByText("Averaged: 1")).toBeTruthy());
    await pick("Budget for", "2027");
    await waitFor(() => expect(screen.getByText("Averaged: 2")).toBeTruthy());
    expect(screen.getByText("Kept month by month: 1")).toBeTruthy();
    expect(screen.getAllByRole("listitem", { hidden: true }).map((li) => li.textContent)).toEqual([
      "Groceries",
      "Phone",
      "Gifts",
    ]);
    expect(screen.getByText(/averages use its finished months/)).toBeTruthy();
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2027, { kind: "blend", year: 2026 }));
  });

  it("offers only the average with no actuals", async () => {
    years = [];
    await show();
    expect((screen.getByRole("radio", { name: "A year's actuals" }) as HTMLInputElement).disabled).toBe(true);
    await save();
    await waitFor(() => expect(budgetCreate).toHaveBeenCalledWith("Plan", 2026, { kind: "average" }));
  });
});
