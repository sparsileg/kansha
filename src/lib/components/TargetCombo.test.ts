import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      categoryCreatePath: vi.fn(),
      categoryList: vi.fn(),
    },
  };
});

import { commands } from "../api";
import { confirmState } from "../state/confirm.svelte";
import { listsState } from "../state/lists.svelte";
import TargetCombo from "./TargetCombo.svelte";

const c = vi.mocked(commands, true);
const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
const cat = (id: number, name: string, parent: number | null = null) => ({
  id, parent, kind: "expense" as const, name, system: null, tax_related: false,
  tax_line: null, hidden: false, created_at: "",
});

const box = () => screen.getByLabelText("Category") as HTMLInputElement;
const listed = () =>
  within(screen.getByRole("listbox")).getAllByRole("option").map((o) => o.textContent?.trim());

beforeEach(() => {
  cleanup();
  vi.restoreAllMocks();
  vi.clearAllMocks();
  listsState.categories = [cat(5, "Food")];
  listsState.accounts = [];
  c.categoryList.mockImplementation(() => ok([cat(5, "Food"), cat(7, "Fuel")]));
  c.categoryCreatePath.mockImplementation((path: string) => ok(cat(7, path)));
});

describe("TargetCombo: built-in Opening Balance", () => {
  it("lists the equity category and offers no duplicate to create", async () => {
    listsState.categories = [
      cat(5, "Food"),
      { ...cat(11, "Opening Balance"), kind: "equity" as const, system: "opening_balance" },
    ] as never;
    render(TargetCombo, { value: "", newKind: "expense" });
    await fireEvent.input(box(), { target: { value: "Opening Balance" } });
    expect(listed()).toEqual(["Opening Balance"]);
    await fireEvent.keyDown(box(), { key: "Enter" });
    expect(box().value).toBe("Opening Balance");
    expect(c.categoryCreatePath).not.toHaveBeenCalled();
  });
});

describe("TargetCombo: an emptied box stays empty (REG-030)", () => {
  it.each(["Tab", "Enter", "blur"])("on %s", async (how) => {
    render(TargetCombo, { value: "c:5", newKind: "expense" });
    expect(box().value).toBe("Food");
    await fireEvent.input(box(), { target: { value: "" } });
    if (how === "blur") await fireEvent.blur(box());
    else await fireEvent.keyDown(box(), { key: how });
    expect(box().value).toBe("");
  });

  it("typed text still takes the top match on Tab", async () => {
    render(TargetCombo, { value: "", newKind: "expense" });
    await fireEvent.input(box(), { target: { value: "fo" } });
    await fireEvent.keyDown(box(), { key: "Tab" });
    expect(box().value).toBe("Food");
  });
});

describe("TargetCombo: entering a new category", () => {
  it("offers to create text that matches nothing, and creates it after a yes", async () => {
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    render(TargetCombo, { value: "", newKind: "expense" });
    await fireEvent.input(box(), { target: { value: "Fuel" } });
    expect(listed()).toEqual(["+ Create new expense category “Fuel”"]);
    await fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(c.categoryCreatePath).toHaveBeenCalledWith("Fuel", "expense"));
    expect(ask).toHaveBeenCalledWith('Create new expense category "Fuel"?');
    await waitFor(() => expect(box().value).toBe("Fuel"));
  });

  it("passes a Parent:Child path through, with the income kind for a deposit", async () => {
    vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    render(TargetCombo, { value: "", newKind: "income" });
    await fireEvent.input(box(), { target: { value: "Charity: Fast Offering" } });
    await fireEvent.keyDown(box(), { key: "Tab" });
    await waitFor(() =>
      expect(c.categoryCreatePath).toHaveBeenCalledWith("Charity:Fast Offering", "income"),
    );
  });

  it("creates nothing when the confirmation is declined", async () => {
    vi.spyOn(confirmState, "ask").mockResolvedValue(false);
    render(TargetCombo, { value: "", newKind: "expense" });
    await fireEvent.input(box(), { target: { value: "Fuel" } });
    await fireEvent.keyDown(box(), { key: "Enter" });
    await waitFor(() => expect(box().value).toBe(""));
    expect(c.categoryCreatePath).not.toHaveBeenCalled();
  });

  it("keeps the best match as the default; creating is a separate row", async () => {
    render(TargetCombo, { value: "", newKind: "expense" });
    await fireEvent.input(box(), { target: { value: "oo" } });
    expect(listed()).toEqual(["Food", "+ Create new expense category “oo”"]);
    await fireEvent.input(box(), { target: { value: "Food" } });
    expect(listed()).toEqual(["Food"]); // exact match: nothing to create
    await fireEvent.keyDown(box(), { key: "Enter" });
    expect(box().value).toBe("Food");
    expect(c.categoryCreatePath).not.toHaveBeenCalled();
  });

  it("shows the reason when Rust refuses", async () => {
    vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    c.categoryCreatePath.mockImplementation(() =>
      Promise.resolve({ status: "error" as const, error: { kind: "invalid", message: "no equity here" } as never }),
    );
    render(TargetCombo, { value: "", newKind: "expense" });
    await fireEvent.input(box(), { target: { value: "Fuel" } });
    await fireEvent.keyDown(box(), { key: "Enter" });
    expect((await screen.findByRole("alert")).textContent).toContain("Could not create it");
  });

  it("offers nothing to create without newKind", async () => {
    render(TargetCombo, { value: "" });
    await fireEvent.input(box(), { target: { value: "Fuel" } });
    expect(listed()).toEqual(["No match"]);
  });
});

describe("TargetCombo: filling in a path level", () => {
  beforeEach(() => {
    listsState.categories = [
      cat(1, "Car"),
      cat(2, "BlueWagon", 1),
      cat(3, "Gas", 2),
      cat(4, "Repairs", 2),
      cat(5, "Charity"),
    ] as never;
    listsState.accounts = [{ id: 9, name: "Checking", investment: null, status: "open" }] as never;
  });
  const type = (value: string, inputType = "insertText") =>
    fireEvent.input(box(), { target: { value }, inputType });

  it("fills in the one fitting name, selected, and Tab takes it", async () => {
    render(TargetCombo, { value: "", newKind: "expense" });
    await type("Car:B");
    expect(box().value).toBe("Car:BlueWagon");
    await waitFor(() => expect([box().selectionStart, box().selectionEnd]).toEqual([5, 13]));
    expect(listed()).not.toContain("+ Create new expense category “Car:B”");
    await fireEvent.keyDown(box(), { key: "Tab" });
    expect(box().value).toBe("Car:BlueWagon");
  });

  it("':' keeps the filled-in name and the next level fills in too", async () => {
    render(TargetCombo, { value: "", newKind: "expense" });
    await type("Car:B");
    await waitFor(() => expect(box().selectionStart).toBe(5));
    await fireEvent.keyDown(box(), { key: ":" });
    expect([box().selectionStart, box().selectionEnd]).toEqual([13, 13]);
    await type("Car:BlueWagon:G");
    expect(box().value).toBe("Car:BlueWagon:Gas");
    await fireEvent.keyDown(box(), { key: "Enter" });
    expect(box().value).toBe("Car:BlueWagon:Gas");
  });

  it("Backspace removes the filled-in part and does not fill it again", async () => {
    render(TargetCombo, { value: "", newKind: "expense" });
    await type("Car:B");
    await type("Car:B", "deleteContentBackward");
    expect(box().value).toBe("Car:B");
    expect(listed()).toContain("+ Create new expense category “Car:B”");
  });

  it("after a deletion Tab keeps a new name, and asks to create it (#178)", async () => {
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(false);
    render(TargetCombo, { value: "", newKind: "expense" });
    await type("Charit");
    expect(box().value).toBe("Charity");
    await type("Chari", "deleteContentForward");
    await fireEvent.keyDown(box(), { key: "Tab" });
    await waitFor(() => expect(ask).toHaveBeenCalledWith('Create new expense category "Chari"?'));
    // Typing more turns the filling in back on; an existing name is taken.
    await type("Charit");
    await fireEvent.keyDown(box(), { key: "Tab" });
    expect(box().value).toBe("Charity");
    await type("Car", "deleteContentBackward");
    await fireEvent.keyDown(box(), { key: "Tab" });
    expect(box().value).toBe("Car");
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("after a deletion Tab still takes the match where nothing can be created", async () => {
    render(TargetCombo, { value: "" });
    await type("Chari", "deleteContentBackward");
    await fireEvent.keyDown(box(), { key: "Tab" });
    expect(box().value).toBe("Charity");
  });

  it("the top level fills in; the list still shows accounts typed for", async () => {
    render(TargetCombo, { value: "", newKind: "expense" });
    await type("Ch");
    expect(box().value).toBe("Charity");
    expect(listed()).toEqual(["Charity", "[Checking]"]);
    await type("C");
    expect(box().value).toBe("C"); // Car, Charity
  });
});
