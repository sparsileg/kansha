// Merging takes a backup first, and the window stays usable meanwhile
// (FA-57): a second click must not merge again.
import { beforeEach, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const merge = vi.hoisted(() => vi.fn());
const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return { ...real, commands: { payeeMerge: merge, payeeList: () => ok([]), payeeUsage: () => ok([]), payeeRules: () => ok([]) } };
});

import PayeeManager from "./PayeeManager.svelte";
import { confirmState } from "../state/confirm.svelte";
import { listsState } from "../state/lists.svelte";

const payee = (id: number, name: string) =>
  ({ id, name, hidden: false, created_at: "", default_category: null, default_tag: null, default_memo: "", default_amount: null }) as never;

beforeEach(() => {
  cleanup();
  listsState.payees = [payee(1, "Kroger"), payee(2, "Krogr")];
});

it("a merge runs once, and says it is working", async () => {
  let done = () => {};
  merge.mockImplementation(() => new Promise((r) => (done = () => r({ status: "ok", data: {} }))));
  render(PayeeManager);
  await fireEvent.click(screen.getByRole("cell", { name: "Krogr" }));
  await fireEvent.change(screen.getByLabelText(/Merge into/), { target: { value: "1" } });
  const button = screen.getByRole("button", { name: "Merge" }) as HTMLButtonElement;
  await fireEvent.click(button);
  await waitFor(() => expect(confirmState.message).not.toBeNull());
  confirmState.answer(true);
  await screen.findByText("Working…");
  expect(button.disabled).toBe(true);
  done();
  await waitFor(() => expect(screen.queryByText("Working…")).toBeNull());
  expect(merge).toHaveBeenCalledTimes(1);
});
