import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return { ...real, commands: { loanGet: () => Promise.resolve({ status: "ok" as const, data: null }) } };
});

import LoanModal from "./LoanModal.svelte";
import { listsState } from "../state/lists.svelte";

describe("LoanModal", () => {
  it.each([
    ["one left", "safew", "Safeway"],
    ["several left", "she", "she"],
    ["none left", "Corner Shop", "Corner Shop"],
    ["an exact name beside a longer one", "shell", "Shell"],
    ["an empty field", "", ""],
  ])("Tab in Lender: %s (#178)", async (_, typed, want) => {
    listsState.today = "2026-09-24";
    listsState.payees = ["Safeway", "Shell", "Shell Oil"].map((name, i) => ({ id: i + 1, name, hidden: false, default_category: null })) as never;
    render(LoanModal, { account: 1 });
    const lender = (await screen.findByLabelText("Lender")) as HTMLInputElement;
    await fireEvent.input(lender, { target: { value: typed }, inputType: "insertText" });
    await fireEvent.keyDown(lender, { key: "Tab" });
    expect(lender.value).toBe(want);
    // After a deletion the text stays.
    await fireEvent.input(lender, { target: { value: "Safe" }, inputType: "deleteContentBackward" });
    await fireEvent.keyDown(lender, { key: "Tab" });
    expect(lender.value).toBe("Safe");
  });
});
