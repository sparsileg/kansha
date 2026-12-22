import { expect, it, vi } from "vitest";

vi.mock("../api", () => ({ call: vi.fn(), commands: {} }));

import { budgetState } from "./budget.svelte";
import { windowState } from "./windows.svelte";

it("a window's title says it is a budget, once (BUD-040)", () => {
  budgetState.list = ["2026", "Lean budget", "Budgeting"].map((name, i) => ({ id: i + 1, name, categories: [], years: [2026] }));
  expect([1, 2, 3].map((id) => budgetState.title(id))).toEqual(["2026 Budget", "Lean budget", "Budgeting Budget"]);
});

it("opens a budget on this year, or the nearest it holds (BUD-020)", () => {
  budgetState.list = [
    { id: 11, name: "Next", categories: [], years: [2027] },
    { id: 12, name: "Both", categories: [], years: [2025, 2026] },
  ];
  budgetState.open(11, 2026);
  budgetState.open(12, 2026);
  const wins = windowState.wins.map((w) => budgetState.win(w.id)).filter((w) => w && w.budget > 10);
  expect(wins.map((w) => [w!.budget, w!.year])).toEqual([[11, 2027], [12, 2026]]);
});
