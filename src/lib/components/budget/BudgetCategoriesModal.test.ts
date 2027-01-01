import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });

const check = vi.fn((): Promise<{ status: "ok"; data: string[] }> => ok([]));
const set = vi.fn(() => ok({ id: 1, name: "Household", categories: [], years: [2026] }));

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      budgetCategoriesCheck: (...a: unknown[]) => check(...(a as [])),
      budgetCategoriesSet: (...a: unknown[]) => set(...(a as [])),
      budgetList: () => ok([{ id: 1, name: "Household", categories: [3, 4], years: [2026] }]),
    },
  };
});

import BudgetCategoriesModal from "./BudgetCategoriesModal.svelte";
import { budgetState } from "../../state/budget.svelte";
import { confirmState } from "../../state/confirm.svelte";
import { listsState } from "../../state/lists.svelte";

const cat = (id: number, name: string) => ({ id, name, parent: null, kind: "expense", hidden: false });

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  budgetState.list = [{ id: 1, name: "Household", categories: [3, 4], years: [2026] }] as never;
  budgetState.choosing = 1;
  listsState.categories = [cat(3, "Groceries"), cat(4, "Dining")] as never;
});

async function untickDiningAndSave() {
  render(BudgetCategoriesModal, { onsaved: vi.fn() });
  await fireEvent.click(screen.getByLabelText("Dining"));
  await fireEvent.click(screen.getByRole("button", { name: "OK" }));
}

describe("Select categories to budget (#115)", () => {
  it("asks nothing when the categories taken off hold no amounts", async () => {
    await untickDiningAndSave();
    await waitFor(() => expect(set).toHaveBeenCalledWith(1, [3]));
    expect(confirmState.message).toBeNull();
  });

  it("names the categories whose amounts would go, and Cancel changes nothing", async () => {
    check.mockImplementationOnce(() => ok(["Dining"]));
    await untickDiningAndSave();
    await waitFor(() =>
      expect(confirmState.message).toBe("Remove 1 category from the budget? Its amounts (all years) are deleted: Dining."),
    );
    confirmState.answer(false);
    await waitFor(() => expect(confirmState.message).toBeNull());
    expect(set).not.toHaveBeenCalled();
  });

  it("Select all and Clear all act on the rows Contains leaves, and on all without it (FA-66)", async () => {
    render(BudgetCategoriesModal, { onsaved: vi.fn() });
    const ticked = () => ["Groceries", "Dining"].filter((n) => (screen.queryByLabelText(n) as HTMLInputElement | null)?.checked);
    const contains = screen.getByLabelText("Contains");
    await fireEvent.input(contains, { target: { value: "din" } });
    await fireEvent.click(screen.getByRole("button", { name: "Clear all" }));
    await fireEvent.input(contains, { target: { value: "" } });
    expect(ticked()).toEqual(["Groceries"]);
    await fireEvent.click(screen.getByRole("button", { name: "Clear all" }));
    await fireEvent.input(contains, { target: { value: "din" } });
    await fireEvent.click(screen.getByRole("button", { name: "Select all" }));
    await fireEvent.input(contains, { target: { value: "" } });
    expect(ticked()).toEqual(["Dining"]);
  });
});
