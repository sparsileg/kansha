import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { FindQuery, FoundKey, FoundRow, ReplaceSpec } from "../types/bindings";

const found: FoundRow[] = [
  {
    key: { txn: 3, account: 1, line: null },
    date: "2026-04-10",
    account_name: "Checking",
    check_num: "",
    payee: "Netflix.com",
    category: "Entertainment",
    tags: "",
    memo: "",
    cleared: "cleared",
    amount: "-17.99",
  },
  {
    key: { txn: 2, account: 4, line: null },
    date: "2026-03-10",
    account_name: "Visa",
    check_num: "",
    payee: "Netflix.com",
    category: "Entertainment",
    tags: "Business",
    memo: "",
    cleared: "unmarked",
    amount: "-16.46",
  },
];

const finds: FindQuery[] = [];
const replaces: { rows: FoundKey[]; spec: ReplaceSpec; confirmed: boolean }[] = [];
let askFirst = false;

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      findTransactions: (query: FindQuery) => {
        finds.push(query);
        return Promise.resolve({ status: "ok", data: { rows: found, txns: 2 } });
      },
      replaceTransactions: (rows: FoundKey[], spec: ReplaceSpec, confirmed: boolean) => {
        replaces.push({ rows, spec, confirmed });
        if (askFirst && !confirmed) {
          return Promise.resolve({
            status: "error",
            error: { kind: "confirmation_required", message: "1 of the checked transactions are reconciled. Replace anyway?" },
          });
        }
        return Promise.resolve({
          status: "ok",
          data: { changed: rows.length, unchanged: 0, skipped_split: 0, skipped_transfer: 0, skipped_closed: 0, skipped_gone: 0 },
        });
      },
    },
  };
});

import FindReplaceModal from "./FindReplaceModal.svelte";
import { confirmState } from "../state/confirm.svelte";
import { dialogState } from "../state/dialogs.svelte";
import { listsState } from "../state/lists.svelte";
import { scheduleState } from "../state/schedule.svelte";
import { runAction } from "../shell/actions";

beforeEach(() => {
  cleanup();
  finds.length = 0;
  replaces.length = 0;
  askFirst = false;
  listsState.today = "2026-10-11";
  vi.spyOn(listsState, "loadAll").mockResolvedValue();
  vi.spyOn(scheduleState, "changed").mockResolvedValue();
});

async function findNetflix() {
  render(FindReplaceModal, { onclose: () => {} });
  await fireEvent.input(screen.getByLabelText("Find value 1"), { target: { value: "netflix" } });
  await fireEvent.click(screen.getByRole("button", { name: "Find" }));
  await screen.findByText("Visa");
}

describe("Edit > Find/Replace (REG-170)", () => {
  it("Replace starts as Payee and follows the Find field, not the other way (#81)", async () => {
    render(FindReplaceModal, { onclose: () => {} });
    const sel = (name: string) => screen.getByLabelText(name) as HTMLSelectElement;
    expect(sel("Find field 1").value).toBe("payee");
    expect(sel("Replace field").value).toBe("payee");

    await fireEvent.input(screen.getByLabelText("Replace with"), { target: { value: "Kroger" } });
    await fireEvent.change(sel("Find field 1"), { target: { value: "category" } });
    expect(sel("Replace field").value).toBe("category");
    expect((screen.getByLabelText("Replace with") as HTMLInputElement).value).toBe("");

    // Adding a row is not a change.
    await fireEvent.click(screen.getByRole("button", { name: "Add row" }));
    expect(sel("Replace field").value).toBe("category");
    await fireEvent.change(sel("Find field 2"), { target: { value: "memo" } });
    expect(sel("Replace field").value).toBe("memo");

    await fireEvent.change(sel("Replace field"), { target: { value: "tag" } });
    expect(sel("Find field 1").value).toBe("category");
    expect(sel("Find field 2").value).toBe("memo");

    await fireEvent.change(sel("Find field 1"), { target: { value: "cleared" } });
    expect(sel("Replace field").value).toBe("cleared");
    expect((screen.getByLabelText("Replace with") as HTMLSelectElement).value).toBe("Cleared");
  });

  it("the File menu item opens it", () => {
    dialogState.findReplace = false;
    runAction("edit.find_replace");
    expect(dialogState.findReplace).toBe(true);
    dialogState.findReplace = false;
  });

  it("Find sends the row and checks every found row", async () => {
    await findNetflix();
    expect(finds[0]).toEqual({
      conditions: [{ field: "payee", comparison: "contains", value: "netflix" }],
      join: "or",
      within_splits: true,
      sort: "date",
      descending: true,
    });
    const boxes = screen.getAllByRole("checkbox", { name: /^Select / }) as HTMLInputElement[];
    expect(boxes).toHaveLength(2);
    expect(boxes.every((b) => b.checked)).toBe(true);
    expect(screen.getByText(/Found in 2 transactions/)).toBeTruthy();
    // Amounts as the register shows them; Clr as c / R.
    expect(screen.getByText("-17.99")).toBeTruthy();
    expect(screen.getByText("c")).toBeTruthy();
  });

  it("Add Row adds query rows with one Or/And for all of them", async () => {
    render(FindReplaceModal, { onclose: () => {} });
    expect(screen.queryByLabelText("Join rows")).toBeNull();
    await fireEvent.click(screen.getByText("Add row"));
    await fireEvent.click(screen.getByText("Add row"));
    expect(screen.getByLabelText("Find value 3")).toBeTruthy();
    expect(screen.getAllByLabelText("Join rows")).toHaveLength(1);
    await fireEvent.change(screen.getByLabelText("Join rows"), { target: { value: "and" } });
    await fireEvent.input(screen.getByLabelText("Find value 1"), { target: { value: "netflix" } });
    await fireEvent.click(screen.getByRole("button", { name: "Find" }));
    await screen.findByText("Visa");
    expect(finds[0].join).toBe("and");
    expect(finds[0].conditions).toHaveLength(3);
    await fireEvent.click(screen.getByLabelText("Remove row 3"));
    expect(screen.queryByLabelText("Find value 3")).toBeNull();
  });

  it("Replace All changes only the checked rows and says what it did", async () => {
    await findNetflix();
    const boxes = screen.getAllByRole("checkbox", { name: /^Select / }) as HTMLInputElement[];
    await fireEvent.click(boxes[0]);
    expect(screen.getByText(/1 of 2 rows checked/)).toBeTruthy();
    await fireEvent.change(screen.getByLabelText("Replace field"), { target: { value: "tag" } });
    await fireEvent.input(screen.getByLabelText("Replace with"), { target: { value: "Subscription" } });
    await fireEvent.click(screen.getByText("Replace all"));
    expect(await screen.findByText("Changed 1 transaction.")).toBeTruthy();
    expect(replaces).toEqual([
      { rows: [{ txn: 2, account: 4, line: null }], spec: { field: "tag", with: "Subscription" }, confirmed: false },
    ]);
  });

  it("Clear All unchecks every row and Replace All is off", async () => {
    await findNetflix();
    await fireEvent.click(screen.getByText("Clear all"));
    const boxes = screen.getAllByRole("checkbox", { name: /^Select / }) as HTMLInputElement[];
    expect(boxes.some((b) => b.checked)).toBe(false);
    expect((screen.getByText("Replace all") as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByText("Select all"));
    expect((screen.getByText("Replace all") as HTMLButtonElement).disabled).toBe(false);
  });

  it("asks once for the batch, then replaces confirmed", async () => {
    askFirst = true;
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    await findNetflix();
    await fireEvent.input(screen.getByLabelText("Replace with"), { target: { value: "Streaming" } });
    await fireEvent.click(screen.getByText("Replace all"));
    expect(await screen.findByText("Changed 2 transactions.")).toBeTruthy();
    expect(ask).toHaveBeenCalledTimes(1);
    expect(replaces.map((r) => r.confirmed)).toEqual([false, true]);
  });

  it("a Date replacement is sent as ISO", async () => {
    vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    await findNetflix();
    await fireEvent.change(screen.getByLabelText("Replace field"), { target: { value: "date" } });
    await fireEvent.input(screen.getByLabelText("Replace with"), { target: { value: "6/15/2026" } });
    await fireEvent.click(screen.getByText("Replace all"));
    await screen.findByText("Changed 2 transactions.");
    expect(replaces[0].spec).toEqual({ field: "date", with: "2026-06-15" });
  });

  it("sorting by a column finds again with that sort", async () => {
    await findNetflix();
    await fireEvent.click(screen.getByRole("button", { name: "Amount" }));
    await screen.findByText("Visa");
    expect(finds.at(-1)).toMatchObject({ sort: "amount", descending: false });
  });

  it("writes a short date out in full on leaving the box, but not text to look for", async () => {
    render(FindReplaceModal, { onclose: () => {} });
    const type = async (label: string, value: string) => {
      const box = screen.getByLabelText(label) as HTMLInputElement;
      await fireEvent.input(box, { target: { value } });
      await fireEvent.blur(box);
      return box.value;
    };
    expect(await type("Replace with", "3/5")).toBe("3/5");
    await fireEvent.change(screen.getByLabelText("Find field 1"), { target: { value: "date" } });
    expect(await type("Find value 1", "3/5")).toBe("3/5");
    await fireEvent.change(screen.getByLabelText("Comparison 1"), { target: { value: "greater" } });
    expect(await type("Find value 1", "3/5")).toBe("03/05/2026");
    expect(await type("Replace with", "3/5")).toBe("03/05/2026");
  });

  describe("payees and categories complete as you type (#132)", () => {
    beforeEach(() => {
      listsState.payees = [
        { id: 1, name: "Kroger", hidden: false },
        { id: 2, name: "Netflix.com", hidden: false },
        { id: 3, name: "Netflix Gifts", hidden: true },
      ] as never;
      listsState.categories = [
        { id: 1, parent: null, name: "Food", kind: "expense", hidden: false },
        { id: 2, parent: 1, name: "Groceries", kind: "expense", hidden: false },
      ] as never;
      listsState.accounts = [{ id: 7, name: "Savings", status: "open" }] as never;
    });
    const box = (label: string) => screen.getByLabelText(label) as HTMLInputElement;
    const type = (label: string, value: string) =>
      fireEvent.input(box(label), { target: { value }, inputType: "insertText" });
    const listed = () => screen.queryAllByRole("option").filter((o) => o.tagName === "LI").map((o) => o.textContent?.trim());

    it("Find lists the names but leaves partial text as typed", async () => {
      render(FindReplaceModal, { onclose: () => {} });
      await type("Find value 1", "netf");
      expect(listed()).toEqual(["Netflix.com", "Netflix Gifts"]);
      expect(box("Find value 1").value).toBe("netf");
      await fireEvent.keyDown(box("Find value 1"), { key: "Tab" });
      await fireEvent.blur(box("Find value 1"));
      expect(box("Find value 1").value).toBe("netf");
      // Enter finds with it.
      await type("Find value 1", "netfl");
      await fireEvent.keyDown(box("Find value 1"), { key: "Enter" });
      await screen.findByText("Visa");
      expect(finds[0].conditions[0].value).toBe("netfl");
    });

    it("Find takes a name by arrow and Enter, or by mouse", async () => {
      render(FindReplaceModal, { onclose: () => {} });
      await type("Find value 1", "netf");
      await fireEvent.keyDown(box("Find value 1"), { key: "ArrowDown" });
      await fireEvent.keyDown(box("Find value 1"), { key: "Enter" });
      expect(box("Find value 1").value).toBe("Netflix.com");
      expect(finds).toHaveLength(0);
      await fireEvent.change(screen.getByLabelText("Find field 1"), { target: { value: "category" } });
      await type("Find value 1", "sav");
      expect(listed()).toEqual(["[Savings]"]);
      await fireEvent.mouseDown(screen.getByText("[Savings]"));
      expect(box("Find value 1").value).toBe("[Savings]");
    });

    it("Replace with fills the name in; a new one stays as typed", async () => {
      render(FindReplaceModal, { onclose: () => {} });
      await type("Replace with", "kro");
      expect(box("Replace with").value).toBe("Kroger");
      await type("Replace with", "Kroma Foods");
      await fireEvent.keyDown(box("Replace with"), { key: "Tab" });
      expect(box("Replace with").value).toBe("Kroma Foods");
      await fireEvent.change(screen.getByLabelText("Replace field"), { target: { value: "category" } });
      await type("Replace with", "Food:G");
      expect(box("Replace with").value).toBe("Food:Groceries");
    });

    const tab = async (label: string, value: string, inputType = "insertText") => {
      await fireEvent.input(box(label), { target: { value }, inputType });
      await fireEvent.keyDown(box(label), { key: "Tab" });
      return box(label).value;
    };
    const choose = (label: string, value: string) =>
      fireEvent.change(screen.getByLabelText(label), { target: { value } });

    it("Tab in Replace with takes the only payee or category listed (#178)", async () => {
      listsState.payees = [
        { id: 1, name: "Kroger", hidden: false },
        { id: 2, name: "Netflix.com", hidden: false },
        { id: 4, name: "Shell", hidden: false },
        { id: 5, name: "Bob's Shell", hidden: false },
      ] as never;
      render(FindReplaceModal, { onclose: () => {} });
      expect(await tab("Replace with", "flix")).toBe("Netflix.com");
      expect(await tab("Replace with", "el")).toBe("el"); // both Shells
      expect(await tab("Replace with", "SHELL")).toBe("Shell");
      expect(await tab("Replace with", "Corner Shop")).toBe("Corner Shop");
      expect(await tab("Replace with", "")).toBe("");
      expect(await tab("Replace with", "flix", "deleteContentBackward")).toBe("flix");
      await choose("Replace field", "category");
      expect(await tab("Replace with", "groc")).toBe("Food:Groceries");
      expect(await tab("Replace with", "oo")).toBe("oo"); // Food, Food:Groceries
      expect(await tab("Replace with", "groc", "deleteContentBackward")).toBe("groc");
    });

    it("Tab in Replace with takes the only tag listed (#178)", async () => {
      listsState.tags = ["Business", "Trip", "Trip 2026"].map((name, i) => ({ id: i + 1, name })) as never;
      render(FindReplaceModal, { onclose: () => {} });
      await choose("Replace field", "tag");
      expect(await tab("Replace with", "bus")).toBe("Business");
      expect(await tab("Replace with", "tri")).toBe("tri");
      expect(await tab("Replace with", "trip")).toBe("Trip");
      expect(await tab("Replace with", "New")).toBe("New");
      expect(await tab("Replace with", "")).toBe("");
      expect(await tab("Replace with", "bus", "deleteContentBackward")).toBe("bus");
      // Other fields are not names.
      await choose("Replace field", "memo");
      expect(await tab("Replace with", "bus")).toBe("bus");
    });

    it("Tab in a Find row fills in only for Exactly (#178)", async () => {
      listsState.tags = [{ id: 1, name: "Business" }] as never;
      render(FindReplaceModal, { onclose: () => {} });
      for (const [field, typed, full] of [
        ["payee", "krog", "Kroger"],
        ["category", "groc", "Food:Groceries"],
        ["category", "sav", "[Savings]"],
        ["tag", "bus", "Business"],
      ]) {
        await choose("Find field 1", field);
        for (const c of ["contains", "starts_with", "ends_with", "greater"]) {
          await choose("Comparison 1", c);
          expect(await tab("Find value 1", typed)).toBe(typed);
        }
        await choose("Comparison 1", "exactly");
        expect(await tab("Find value 1", typed)).toBe(full);
      }
      await choose("Find field 1", "payee");
      expect(await tab("Find value 1", "netf")).toBe("netf"); // two left
    });
  });
});
