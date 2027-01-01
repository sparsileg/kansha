import { expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/svelte";

import CardFilterModal from "./CardFilterModal.svelte";
import { listsState } from "../../state/lists.svelte";

it("Select all takes only the categories Contains leaves (FA-66)", async () => {
  const cat = (id: number, name: string) => ({ id, name, parent: null, kind: "expense", hidden: false });
  listsState.categories = [cat(3, "Food"), cat(4, "Fuel"), cat(5, "Pet food")] as never;
  const onsave = vi.fn(() => Promise.resolve());
  render(CardFilterModal, {
    title: "New spending card",
    name: "Eating",
    accounts: [],
    categories: [],
    tags: [],
    columns: ["ytd"] as never,
    onsave,
    onclose: () => {},
  });
  await fireEvent.click(screen.getByRole("tab", { name: "Categories" }));
  await fireEvent.input(screen.getByLabelText("Contains"), { target: { value: "food" } });
  await fireEvent.click(screen.getByRole("button", { name: "Select all" }));
  await fireEvent.click(screen.getByRole("button", { name: "OK" }));
  await waitFor(() => expect(onsave).toHaveBeenCalled());
  const [, , chosen] = onsave.mock.calls[0] as unknown as [string, number[], number[]];
  expect([...chosen].sort()).toEqual([3, 5]);
});
