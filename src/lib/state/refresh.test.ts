// The shared "read it again" calls (FA-65, FA-74): each reads every
// state whose figures the change can move.
import { beforeEach, expect, it, vi } from "vitest";
import { budgetState } from "./budget.svelte";
import { entriesState } from "./entries.svelte";
import { investState } from "./invest.svelte";
import { listsState } from "./lists.svelte";
import { everythingChanged, transactionChanged } from "./refresh";
import { registerState } from "./register.svelte";
import { scheduleState } from "./schedule.svelte";
import { searchState } from "./search.svelte";

const spies = () => ({
  lists: vi.spyOn(listsState, "loadAll").mockResolvedValue(),
  balances: vi.spyOn(listsState, "loadBalances").mockResolvedValue(),
  schedules: vi.spyOn(scheduleState, "load").mockResolvedValue(),
  register: vi.spyOn(registerState, "reload").mockResolvedValue(),
  invest: vi.spyOn(investState, "reload").mockResolvedValue(),
  securities: vi.spyOn(investState, "loadSecurities").mockResolvedValue(),
  waiting: vi.spyOn(entriesState, "refreshCount").mockResolvedValue(),
});

beforeEach(() => {
  vi.restoreAllMocks();
  investState.accountId = null;
});

it("everythingChanged reads the lists, register, securities, schedules, and entries", async () => {
  const s = spies();
  const budgets = budgetState.version;
  const searches = searchState.version;
  await everythingChanged();
  for (const k of ["lists", "schedules", "register", "securities", "waiting"] as const) expect(s[k], k).toHaveBeenCalledOnce();
  expect(budgetState.version).toBe(budgets + 1);
  expect(searchState.version).toBe(searches + 1);
  // With an investment register open, that register too.
  investState.accountId = 2;
  await everythingChanged();
  expect(s.invest).toHaveBeenCalledOnce();
});

it("transactionChanged reads the registers, balances, schedules, and the search", async () => {
  const s = spies();
  const searches = searchState.version;
  await transactionChanged();
  for (const k of ["balances", "schedules", "register", "invest"] as const) expect(s[k], k).toHaveBeenCalledOnce();
  expect(searchState.version).toBe(searches + 1);
  expect(s.lists).not.toHaveBeenCalled();
});
