import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import type { EntryEdit, InboxReport, PendingList, PendingView, RuleMatch, RuleOffer } from "../../types/bindings";

const ok = (n: string) => ({ given: n.toLowerCase(), resolved: n, error: null });

const plain: PendingView = {
  id: 1,
  sender: "Pat's laptop",
  source: "file",
  file_name: "a.txt",
  received_at: "2026-10-12T10:00:00Z",
  date: "2026-10-12",
  payee: "Kroger",
  amount: "45.20",
  account: ok("Checking"),
  category: { given: "Grocries", resolved: null, error: "no category “Grocries”; did you mean Food:Groceries?" },
  splits: [],
  memo: "week",
  fitid: null,
  bank_name: null,
  check_num: "",
  ready: false,
};

const split: PendingView = {
  ...plain,
  id: 2,
  payee: "Target",
  amount: "107.00",
  category: null,
  splits: [
    { amount: "7.00", category: ok("Taxes:Sales"), memo: "" },
    { amount: "100.00", category: ok("Household"), memo: "" },
  ],
  ready: true,
};

let list: PendingList = { entries: [], accounts: [], categories: [], income: [], money_market: [] };
let inbox: InboxReport = { received: [], refused: [] };
let picked: string | null = null;
let droppedFile: { name: string; bytes: number[] } | null = null;
let inboxReads = 0;
const approved: number[][] = [];
let joined = 0;
const rejected: number[][] = [];
const edits: { id: number; edit: EntryEdit }[] = [];
let offer: RuleOffer | null = null;
const offersAsked: [string, string][] = [];
const rulesSaved: [number | null, RuleMatch, string, string][] = [];

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      entriesPending: () => Promise.resolve({ status: "ok", data: list }),
      entriesCount: () => Promise.resolve({ status: "ok", data: list.entries.length }),
      entriesApprove: (ids: number[]) => {
        approved.push(ids);
        list = { ...list, entries: list.entries.filter((e) => !ids.includes(e.id)) };
        return Promise.resolve({ status: "ok", data: { txns: ids.map((i) => 100 + i), account: 7, joined } });
      },
      entriesReject: (ids: number[]) => {
        rejected.push(ids);
        list = { ...list, entries: list.entries.filter((e) => !ids.includes(e.id)) };
        return Promise.resolve({ status: "ok", data: null });
      },
      entriesEdit: (id: number, edit: EntryEdit) => {
        edits.push({ id, edit });
        return Promise.resolve({ status: "ok", data: plain });
      },
      // Rust does this; the tests' amounts are few and small.
      splitRemainder: (total: string, parts: string[]) => {
        const cents = (m: string) => Math.round(Number(m) * 100);
        const left = parts.reduce((n, p) => n - cents(p), cents(total));
        return Promise.resolve({ status: "ok", data: (left / 100).toFixed(2) });
      },
      amountEval: (text: string) =>
        Promise.resolve(
          text === "3.00+0.20" ? { status: "ok", data: "3.20" } : { status: "error", error: { message: "not a sum" } },
        ),
      payeeSearch: (text: string) =>
        Promise.resolve({
          status: "ok",
          data: listsState.payees.filter((p) => p.name.toLowerCase().includes(text.toLowerCase())),
        }),
      payeeRuleOffer: (bank: string, payee: string) => {
        offersAsked.push([bank, payee]);
        return Promise.resolve({ status: "ok", data: offer });
      },
      payeeRuleSave: (id: number | null, kind: RuleMatch, pattern: string, payee: string) => {
        rulesSaved.push([id, kind, pattern, payee]);
        return Promise.resolve({ status: "ok", data: { id: 1, kind, pattern, payee: 9, created_at: "" } });
      },
      entriesInboxRead: () => {
        inboxReads++;
        return Promise.resolve({ status: "ok", data: inbox });
      },
      entriesImport: () => Promise.resolve({ status: "ok", data: inbox }),
      entriesImportDropped: (f: { name: string; bytes: number[] }) => {
        droppedFile = f;
        return Promise.resolve({ status: "ok", data: inbox });
      },
      pickEntriesFile: () => Promise.resolve(picked),
      accountBar: () => Promise.resolve({ status: "ok", data: { balances: [], section_totals: [], net_worth: "0.00" } }),
    },
  };
});

vi.mock("../../shell/nav", () => ({ openAccount: vi.fn(() => Promise.resolve()) }));

import ReviewEntries from "./ReviewEntries.svelte";
import Dock from "../shell/Dock.svelte";
import { confirmState } from "../../state/confirm.svelte";
import { viewState } from "../../state/view.svelte";
import { windowState } from "../../state/windows.svelte";
import { entriesState, reviewLabel } from "../../state/entries.svelte";
import { bookSettings } from "../../state/booksettings.svelte";
import { listsState } from "../../state/lists.svelte";
import { registerState } from "../../state/register.svelte";
import { statusState } from "../../state/status.svelte";
import { openAccount } from "../../shell/nav";

beforeEach(() => {
  cleanup();
  list = { entries: [plain, split], accounts: ["Checking"], categories: ["Food:Groceries", "Household"], income: ["Salary"], money_market: [] };
  approved.length = 0;
  joined = 0;
  rejected.length = 0;
  edits.length = 0;
  offer = null;
  offersAsked.length = 0;
  rulesSaved.length = 0;
  windowState.reset();
  viewState.reset();
  entriesState.open();
  statusState.clear();
});

const tick = () => new Promise((r) => setTimeout(r, 0));
/** The Review entries window is on top. */
const showing = () => windowState.shownKind === "review";

describe("ReviewEntries", () => {
  it("a read asked for while one runs runs after it, once", async () => {
    inboxReads = 0;
    const first = entriesState.readInbox();
    void entriesState.readInbox();
    void entriesState.readInbox();
    await first;
    await tick();
    await tick();
    expect(inboxReads).toBe(2);
  });

  it("is a window: it waits in the dock and comes back from it or from File > Review Entries", async () => {
    render(Dock);
    expect(showing()).toBe(true);
    windowState.minimize();
    expect(showing()).toBe(false);
    expect(entriesState.isOpen).toBe(true);
    const dock = screen.getByRole("navigation", { name: "Open windows" });
    await fireEvent.click(within(dock).getByRole("button", { name: "Review entries" }));
    expect(showing()).toBe(true);
    windowState.minimize();
    entriesState.open();
    expect(showing()).toBe(true);
    expect(windowState.wins.filter((w) => w.kind === "review")).toHaveLength(1);
  });

  it("Later closes the window", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Later" }));
    await tick();
    expect(entriesState.isOpen).toBe(false);
  });

  it("marks unresolved names with ⚠ and the reason, not colour alone", async () => {
    render(ReviewEntries);
    await tick();
    expect(screen.getByText("⚠ Grocries")).toBeTruthy();
    expect(screen.getByText(/did you mean Food:Groceries/)).toBeTruthy();
    expect(screen.getByText("Split (2)")).toBeTruthy();
  });

  it("heads each account's rows and marks a download row with no category (MIG-207)", async () => {
    const card: PendingView = {
      ...plain,
      id: 3,
      sender: "Activity.QFX",
      payee: "CORNER GROCERY",
      account: ok("Sapphire"),
      category: { given: "", resolved: null, error: "no category yet: Edit to choose one" },
      fitid: "F1",
    };
    list = { ...list, entries: [plain, split, card] };
    render(ReviewEntries);
    await tick();
    const heads = screen.getAllByRole("columnheader").filter((h) => h.getAttribute("scope") === "colgroup");
    expect(heads.map((h) => h.textContent)).toEqual(["Checking", "Sapphire"]);
    expect(screen.getByText("⚠ No category yet")).toBeTruthy();
    expect(screen.getByText("Activity.QFX")).toBeTruthy();
  });

  it("offers Approve only when ready, and Approve and open for a split", async () => {
    render(ReviewEntries);
    await tick();
    const [approve, second] = screen.getAllByRole("button", { name: "Approve" }) as HTMLButtonElement[];
    expect(approve.disabled).toBe(true);
    expect(approve.title).toMatch(/Fix what is marked/);
    expect(second.disabled).toBe(false);
    expect(screen.getAllByRole("button", { name: "Approve and open" })).toHaveLength(1);
    const all = screen.getByRole("button", { name: "Approve all ready (1)" });
    await fireEvent.click(all);
    await tick();
    expect(approved).toEqual([[2]]);
    expect(statusState.message?.text).toMatch(/Edit > Undo takes it back/);
  });

  it("Approve and open approves the split and opens it in the register", async () => {
    const go = vi.spyOn(registerState, "goToTransaction").mockResolvedValue();
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Approve and open" }));
    await tick();
    expect(approved).toEqual([[2]]);
    expect(openAccount).toHaveBeenCalledWith(7);
    expect(go).toHaveBeenCalledWith(7, 102);
    expect(registerState.editing).toBe(102);
    expect(registerState.editSplit).toBe(true);
    // The register is on top (openAccount is mocked here).
    windowState.minimize();
    // The edit ends with entries still waiting: the list comes back.
    await entriesState.editEnded(102);
    expect(showing()).toBe(true);
    registerState.editing = null;
    registerState.editSplit = false;
  });

  it("does not come back when nothing waits, or after leaving the register", async () => {
    vi.spyOn(registerState, "goToTransaction").mockResolvedValue();
    list = { ...list, entries: [split] };
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Approve and open" }));
    await tick();
    windowState.minimize();
    await entriesState.editEnded(102);
    expect(showing()).toBe(false);

    list = { ...list, entries: [plain] };
    entriesState.reopenAfter = 102;
    registerState.close();
    await entriesState.editEnded(102);
    expect(showing()).toBe(false);
    registerState.editing = null;
    registerState.editSplit = false;
  });

  it("writes a short date out in full, in the entry's year, on leaving the field", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
    const date = screen.getByLabelText("Date") as HTMLInputElement;
    await fireEvent.input(date, { target: { value: "3/5" } });
    await fireEvent.blur(date);
    expect(date.value).toBe("03/05/2026");
  });

  it("edits a plain entry", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
    const cat = screen.getByLabelText("Category") as HTMLInputElement;
    await fireEvent.input(cat, { target: { value: "Food:Groceries" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    expect(edits).toHaveLength(1);
    expect(edits[0].edit).toMatchObject({
      date: "2026-10-12",
      payee: "Kroger",
      amount: "45.20",
      account: "Checking",
      category: "Food:Groceries",
      memo: "week",
    });
  });

  const box = (label: string) => screen.getByLabelText(label) as HTMLInputElement;
  const type = (label: string, value: string) => fireEvent.input(box(label), { target: { value } });

  it("splits a plain entry: each line is offered what is left", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
    await type("Category", "Food:Groceries");
    await fireEvent.click(screen.getByRole("button", { name: "Split" }));
    await tick();
    // The category chosen so far starts the split, with the whole amount.
    expect(box("Split 1 category").value).toBe("Food:Groceries");
    expect(box("Split 1 amount").value).toBe("45.20");
    await type("Split 1 amount", "40");
    await fireEvent.focusIn(box("Split 2 category"));
    await tick();
    expect(box("Split 2 amount").value).toBe("5.20");
    // The filled-in line follows the others.
    await type("Split 1 amount", "42");
    await tick();
    expect(box("Split 2 amount").value).toBe("3.20");
    await type("Split 2 category", "Household");
    await type("Split 2 memo", "soap");
    // Tab out of the last line opens no line: nothing is left.
    await fireEvent.keyDown(box("Split 2 memo"), { key: "Tab" });
    expect(screen.queryByLabelText("Split 3 category")).toBeNull();
    expect(screen.getByText(/Remainder:/).textContent).toContain("✓ 0.00");
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    expect(edits[0].edit).toMatchObject({
      amount: "45.20",
      category: null,
      splits: [
        { amount: "42.00", category: "Food:Groceries", memo: "" },
        { amount: "3.20", category: "Household", memo: "soap" },
      ],
    });
  });

  it("works out a sum in a split line, opens another line on Tab, and leaves out a blank one", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
    await fireEvent.click(screen.getByRole("button", { name: "Split" }));
    await tick();
    await type("Split 1 category", "Household");
    await type("Split 1 amount", "3.00+0.20");
    await fireEvent.blur(box("Split 1 amount"));
    await tick();
    expect(box("Split 1 amount").value).toBe("3.20");
    await fireEvent.keyDown(box("Split 2 memo"), { key: "Tab" });
    await tick();
    await tick();
    expect(document.activeElement).toBe(box("Split 3 category"));
    expect(box("Split 3 amount").value).toBe("42.00");
    await type("Split 3 category", "Food:Groceries");
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    expect(edits[0].edit.splits.map((s) => [s.amount, s.category])).toEqual([
      ["3.20", "Household"],
      ["42.00", "Food:Groceries"],
    ]);
  });

  it("starts a split with the first split line category, cursor on its amount (REG-050)", async () => {
    const was = bookSettings.value;
    listsState.categories = [{ id: 6, name: "Household", parent: null, kind: "expense", hidden: false }] as never;
    bookSettings.value = { ...was, first_split_category: 6 };
    try {
      render(ReviewEntries);
      await tick();
      await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
      await type("Category", "Food:Groceries");
      await fireEvent.click(screen.getByRole("button", { name: "Split" }));
      await tick();
      expect(box("Split 1 category").value).toBe("Household");
      expect(box("Split 2 category").value).toBe("Food:Groceries");
      expect(document.activeElement).toBe(box("Split 1 amount"));
    } finally {
      bookSettings.value = was;
      listsState.categories = [];
    }
  });

  it("changes a split's lines and amount, or puts it back to one category", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[1]);
    expect(box("Split 2 amount").value).toBe("100.00");
    await type("Amount", "90.00");
    await type("Split 2 amount", "83.00");
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    expect(edits[0].edit).toMatchObject({ amount: "90.00", category: null });
    expect(edits[0].edit.splits.map((s) => s.amount)).toEqual(["7.00", "83.00"]);

    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[1]);
    await fireEvent.click(screen.getByRole("button", { name: "Remove split 2" }));
    await fireEvent.click(screen.getByRole("button", { name: "Remove split 1" }));
    await type("Category", "Household");
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    expect(edits[1].edit).toMatchObject({ category: "Household", splits: [] });
  });

  it("does not save a split line without an amount", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[1]);
    await type("Split 2 amount", "");
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    expect(edits).toHaveLength(0);
    expect(screen.getByRole("alert").textContent).toMatch(/Split line 2/);
  });

  it("refreshes an open register after approving", async () => {
    const refresh = vi.spyOn(registerState, "reload").mockResolvedValue();
    // A payee made by approving shows in Tools > Payees (FA-65).
    const payees = vi.spyOn(listsState, "refreshPayees").mockResolvedValue(null);
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Approve all ready (1)" }));
    await tick();
    expect(refresh).toHaveBeenCalled();
    expect(payees).toHaveBeenCalled();
    refresh.mockRestore();
    payees.mockRestore();
  });

  it("focuses the first ready entry's approve button, not the close button", async () => {
    render(ReviewEntries);
    await tick();
    await tick();
    expect(document.activeElement).toBe(screen.getAllByRole("button", { name: "Approve" })[1]);
  });

  it("focuses the next ready entry after an approve", async () => {
    const third: PendingView = { ...plain, id: 3, payee: "Shell", category: ok("Auto:Fuel"), ready: true };
    list = { ...list, entries: [plain, third, { ...third, id: 4, payee: "BP" }] };
    vi.spyOn(registerState, "refresh").mockResolvedValue();
    render(ReviewEntries);
    await tick();
    await tick();
    const first = screen.getAllByRole("button", { name: "Approve" });
    expect(document.activeElement).toBe(first[1]);
    await fireEvent.click(first[1]);
    await tick();
    await tick();
    expect(approved).toEqual([[3]]);
    const next = screen.getAllByRole("button", { name: "Approve" });
    expect(next).toHaveLength(2);
    expect(document.activeElement).toBe(next[1]);
  });

  it("focuses Edit on the first entry when none is ready", async () => {
    list = { ...list, entries: [plain] };
    render(ReviewEntries);
    await tick();
    await tick();
    expect(document.activeElement).toBe(screen.getByRole("button", { name: "Edit" }));
  });

  it("completes category and account names while editing", async () => {
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
    const cat = screen.getByLabelText("Category") as HTMLInputElement;
    await fireEvent.input(cat, { target: { value: "groc" } });
    expect(within(screen.getByRole("listbox")).getAllByRole("option").map((o) => o.textContent?.trim()))
      .toEqual(["Food:Groceries"]);
    await fireEvent.keyDown(cat, { key: "Enter" });
    expect(cat.value).toBe("Food:Groceries");
    // A path level fills in as in the register: "H" → "Household".
    await fireEvent.input(cat, { target: { value: "H" } });
    expect(cat.value).toBe("Household");
    const acct = screen.getByLabelText("Account") as HTMLInputElement;
    await fireEvent.input(acct, { target: { value: "che" } });
    await fireEvent.keyDown(acct, { key: "Tab" });
    expect(acct.value).toBe("Checking");
    // A name not in the list stays as typed; review checks it.
    await fireEvent.input(cat, { target: { value: "Zzz" } });
    await fireEvent.blur(cat);
    expect(cat.value).toBe("Zzz");
  });

  it("completes the payee as the register does, and keeps a new name", async () => {
    listsState.payees = ["Walgreens", "Walmart"].map((name, i) => ({ id: i + 1, name, hidden: false })) as never;
    try {
      render(ReviewEntries);
      await tick();
      await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[0]);
      const payee = screen.getByLabelText("Payee") as HTMLInputElement;
      payee.focus();
      const type = (value: string, inputType = "insertText") =>
        fireEvent.input(payee, { target: { value }, inputType });
      await type("walm");
      await vi.waitFor(() => expect(payee.value).toBe("Walmart"));
      await vi.waitFor(() => expect([payee.selectionStart, payee.selectionEnd]).toEqual([4, 7]));
      // Deleting does not bring the completion back.
      await type("walm", "deleteContentBackward");
      await new Promise((r) => setTimeout(r, 10));
      expect(payee.value).toBe("walm");
      // Nor does Tab, until more is typed (#178).
      await fireEvent.keyDown(payee, { key: "Tab" });
      await tick();
      expect(payee.value).toBe("walm");
      // Tab takes the only payee that starts so; not when two do.
      await fireEvent.input(payee, { target: { value: "walma" } });
      await fireEvent.keyDown(payee, { key: "Tab" });
      await tick();
      expect(payee.value).toBe("Walmart");
      await fireEvent.input(payee, { target: { value: "wal" } });
      await fireEvent.keyDown(payee, { key: "Tab" });
      await tick();
      expect(payee.value).toBe("wal");
      await type("Corner Shop");
      await fireEvent.keyDown(payee, { key: "Tab" });
      await fireEvent.click(screen.getByRole("button", { name: "Save" }));
      await tick();
      expect(edits[0].edit.payee).toBe("Corner Shop");
    } finally {
      listsState.payees = [];
    }
  });

  it("Later becomes Close, focused, once nothing waits", async () => {
    list = { ...list, entries: [split] };
    vi.spyOn(registerState, "refresh").mockResolvedValue();
    vi.spyOn(registerState, "goToTransaction").mockResolvedValue();
    render(ReviewEntries);
    await tick();
    expect(screen.getByRole("button", { name: "Later" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Approve all ready (1)" }));
    await tick();
    await tick();
    expect(screen.queryByRole("button", { name: "Later" })).toBeNull();
    expect(screen.queryByRole("button", { name: /Approve all ready/ })).toBeNull();
    // The footer's Close, not the window frame's.
    const close = screen.getAllByRole("button", { name: "Close" }).find((b) => b.closest("footer"))!;
    expect(document.activeElement).toBe(close);
    await fireEvent.click(close);
    await tick();
    expect(entriesState.isOpen).toBe(false);
  });

  it("a bank download's row: money in, its check number, income categories, a joined transfer (#131)", async () => {
    const pay: PendingView = { ...plain, id: 3, payee: "Payroll", amount: "-1500.00", fitid: "F1", check_num: "", category: ok("Salary"), ready: true };
    const rent: PendingView = { ...plain, id: 4, payee: "Landlord", fitid: "F2", check_num: "1041", category: ok("Household"), ready: true };
    list = { ...list, entries: [plain, pay, rent], money_market: ["Reserve"] };
    joined = 1;
    render(ReviewEntries);
    const row = (await screen.findByText("Payroll")).closest("tr")!;
    expect(row.textContent).toContain("Money in");
    expect(screen.getByText("Landlord").closest("tr")!.textContent).toContain("Check 1041");
    expect(screen.getAllByText("Money in").length).toBe(1);

    const offers = async (i: number, label: string, typed: string, name: string) => {
      await fireEvent.click(screen.getAllByRole("button", { name: "Edit" })[i]);
      const box = screen.getByLabelText(label);
      await fireEvent.focus(box);
      await fireEvent.input(box, { target: { value: typed } });
      await tick();
      const found = screen.queryAllByRole("option").some((o) => o.textContent?.includes(name));
      await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
      return found;
    };
    for (const [label, typed, name] of [
      ["Category", "Sal", "Salary"],
      ["Category", "[Res", "[Reserve]"],
      ["Account", "Res", "Reserve"],
    ]) {
      expect(await offers(0, label, typed, name)).toBe(false);
      expect(await offers(1, label, typed, name)).toBe(true);
    }

    await fireEvent.click(within(screen.getByText("Payroll").closest("tr")!).getByRole("button", { name: "Approve" }));
    await vi.waitFor(() => expect(statusState.message?.text).toMatch(/1 matched a transfer already entered/));
  });

  it("asks before rejecting", async () => {
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getAllByRole("button", { name: "Reject" })[0]);
    await tick();
    expect(ask).toHaveBeenCalled();
    expect(rejected).toEqual([[1]]);
  });
});

describe("ReviewEntries payee rules (#110)", () => {
  const card: PendingView = {
    ...plain,
    id: 3,
    sender: "Activity.QFX",
    payee: "COSTCO WHSE #1234",
    account: ok("Sapphire"),
    category: { given: "", resolved: null, error: "no category yet: Edit to choose one" },
    fitid: "F1",
    bank_name: "COSTCO WHSE #1234",
  };

  async function renamePayee(v: PendingView, to: string) {
    list = { ...list, entries: [v] };
    render(ReviewEntries);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    await fireEvent.input(screen.getByLabelText("Payee"), { target: { value: to } });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await tick();
    await tick();
  }

  it("shows the bank's name under a payee a rule changed", async () => {
    list = { ...list, entries: [{ ...card, payee: "Costco" }] };
    render(ReviewEntries);
    await tick();
    expect(screen.getByText("Bank: COSTCO WHSE #1234")).toBeTruthy();
  });

  it("offers a rule after a payee edit and saves it only when accepted", async () => {
    offer = { rule: null, kind: "contains", pattern: "COSTCO WHSE", payee: "Costco" };
    await renamePayee(card, "Costco");
    expect(offersAsked).toEqual([["COSTCO WHSE #1234", "Costco"]]);
    const form = screen.getByRole("form", { name: "Payee rule" });
    const text = within(form).getByLabelText("Text") as HTMLInputElement;
    expect(text.value).toBe("COSTCO WHSE");
    await fireEvent.input(text, { target: { value: "COSTCO" } });
    await fireEvent.change(within(form).getByLabelText("Match"), { target: { value: "starts_with" } });
    await fireEvent.click(within(form).getByRole("button", { name: "Save rule" }));
    await tick();
    expect(rulesSaved).toEqual([[null, "starts_with", "COSTCO", "Costco"]]);
    expect(screen.queryByRole("form", { name: "Payee rule" })).toBeNull();
  });

  it("No saves nothing", async () => {
    offer = { rule: null, kind: "contains", pattern: "COSTCO WHSE", payee: "Costco" };
    await renamePayee(card, "Costco");
    await fireEvent.click(screen.getByRole("button", { name: "No" }));
    expect(screen.queryByRole("form", { name: "Payee rule" })).toBeNull();
    expect(rulesSaved).toEqual([]);
  });

  it("asks nothing when the payee is unchanged or the row is not a download", async () => {
    await renamePayee(card, "COSTCO WHSE #1234");
    cleanup();
    await renamePayee({ ...plain, category: ok("Food:Groceries") }, "Kroger 2");
    expect(offersAsked).toEqual([]);
  });
});

describe("entriesState", () => {
  it("opens the list at startup only when entries wait", async () => {
    windowState.reset();
    list = { ...list, entries: [] };
    await entriesState.startup();
    expect(entriesState.isOpen).toBe(false);
    list = { ...list, entries: [plain] };
    await entriesState.startup();
    expect(entriesState.isOpen).toBe(true);
  });

  it("entries arriving later post a note and never open the list", async () => {
    windowState.reset();
    await entriesState.arrived(2);
    expect(entriesState.isOpen).toBe(false);
    expect(entriesState.count).toBe(2);
    expect(statusState.message?.text).toBe("2 new entries to review (File > Review Entries…).");
  });

  it("an inbox file that fails is reported once, not on every focus", async () => {
    inbox = {
      received: [],
      refused: [{ file_name: "x.txt", errors: [{ line: 2, message: "“ten” is not an amount" }] }],
    };
    await entriesState.readInbox();
    expect(statusState.message).toEqual({ text: "x.txt stays in the inbox: line 2: “ten” is not an amount.", kind: "alert" });
    statusState.clear();
    await entriesState.readInbox();
    expect(statusState.message).toBeNull();
    inbox = { received: [], refused: [] };
  });

  it("entries read on focus post a note", async () => {
    windowState.reset();
    inbox = { received: [{ file_name: "a.txt", added: 1, skipped: 0 }], refused: [] };
    await entriesState.readInbox();
    expect(statusState.message?.text).toBe("1 new entry to review (File > Review Entries…).");
    expect(entriesState.isOpen).toBe(false);
    inbox = { received: [], refused: [] };
  });

  it("Import Entries… opens the list after importing", async () => {
    windowState.reset();
    picked = "/home/u/Downloads/from-signal.txt";
    inbox = { received: [{ file_name: "from-signal.txt", added: 2, skipped: 1 }], refused: [] };
    await entriesState.importFile();
    expect(statusState.message?.text).toBe("Imported 2 entries for review; 1 seen before were skipped.");
    expect(entriesState.isOpen).toBe(true);
    picked = null;
    inbox = { received: [], refused: [] };
  });

  it("a file dropped on Import entries goes to Rust as its name and bytes", async () => {
    windowState.reset();
    inbox = { received: [{ file_name: "from-signal.txt", added: 1, skipped: 0 }], refused: [] };
    const f = new File(["ab"], "from-signal.txt");
    Object.defineProperty(f, "arrayBuffer", { value: () => Promise.resolve(new Uint8Array([97, 98]).buffer) });
    expect(await entriesState.importDropped(f)).toBe(true);
    expect(droppedFile).toEqual({ name: "from-signal.txt", bytes: [97, 98] });
    expect(entriesState.isOpen).toBe(true);
    inbox = { received: [], refused: [] };
  });

  it("the menu label carries the count", () => {
    expect(reviewLabel(0)).toBe("Review Entries…");
    expect(reviewLabel(3)).toBe("Review Entries… (3)");
  });
});
