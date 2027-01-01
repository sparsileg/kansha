import { beforeEach, describe, expect, it, vi } from "vitest";
import { tick } from "svelte";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      entryCreate: vi.fn(),
      entryUpdate: vi.fn(),
      entryWarnings: vi.fn(() => Promise.resolve({ status: "ok", data: [] })),
      entryGet: vi.fn(),
      payeeSearch: vi.fn(),
      schedulePrefill: vi.fn(),
      scheduleNextForPayee: vi.fn(),
      payeeList: vi.fn(),
      splitRemainder: vi.fn(),
      amountEval: vi.fn(),
      fxConvert: vi.fn(),
      registerQuery: vi.fn(),
      registerSummary: vi.fn(),
      accountBar: vi.fn(),
      tagCreate: vi.fn(),
      nextCheckNumber: vi.fn(),
    },
  };
});

import { commands } from "../api";
import { entryDrafts } from "../register/entrydrafts";
import { bookSettings } from "../state/booksettings.svelte";
import { confirmState } from "../state/confirm.svelte";
import { listsState } from "../state/lists.svelte";
import { registerState } from "../state/register.svelte";
import { scheduleState } from "../state/schedule.svelte";
import type { Entry, OccurrenceView } from "../types/bindings";
import EntryEditor from "./EntryEditor.svelte";

const c = vi.mocked(commands, true);
const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });

beforeEach(() => {
  cleanup();
  entryDrafts.reset();
  vi.clearAllMocks();
  listsState.today = "2026-09-24";
  listsState.categories = [
    { id: 5, parent: null, kind: "expense", name: "Food", system: null, tax_related: false, tax_line: null, hidden: false, created_at: "" },
    { id: 6, parent: null, kind: "expense", name: "Fuel", system: null, tax_related: false, tax_line: null, hidden: false, created_at: "" },
  ];
  listsState.accounts = [
    { id: 1, name: "Savings", account_type: "savings", group: "banking", status: "open", investment: null },
    { id: 2, name: "Checking", account_type: "checking", group: "banking", status: "open", investment: null },
  ] as never;
  listsState.payees = [
    { id: 1, name: "Costco", default_category: 5, default_tag: null, default_memo: "bulk", default_amount: "-40.00", hidden: false, created_at: "" },
  ];
  c.entryCreate.mockImplementation(() => ok(1));
  c.payeeSearch.mockImplementation(() => ok([]));
  c.payeeList.mockImplementation(() => ok([]));
  c.registerQuery.mockImplementation(() => ok({ rows: [], total: 0, today: "2026-09-24" }));
  c.registerSummary.mockImplementation(() => ok({ current: "0.00", cleared: "0.00", ending: "0.00", available_credit: null }));
  c.accountBar.mockImplementation(() => ok({ balances: [], section_totals: [], net_worth: "0.00" }));
  c.splitRemainder.mockImplementation(() => ok("0.00"));
  scheduleState.due = [];
  c.scheduleNextForPayee.mockImplementation(() => ok([]));
  scheduleState.rows = [];
  bookSettings.value = { ...bookSettings.value, first_split_category: null };
  confirmState.answer(false);
});

/** Costco's scheduled transaction, as the register gets it. */
const costcoEntry = (memo = "bulk"): Entry => ({
  account: 1, date: "2026-09-24", payee: 1, check_num: "", memo, notes: "",
  amount: "-40.00", cleared: "unmarked", tags: [],
  lines: [{ target: { kind: "category", id: 5 }, amount: "-40.00", memo: "", cleared: "unmarked", tags: [] }],
});

/** Type into a Category box and take the top match with Enter. */
async function pick(label: string, query: string) {
  const box = screen.getByLabelText(label);
  await fireEvent.input(box, { target: { value: query } });
  await fireEvent.keyDown(box, { key: "Enter" });
}

const listed = () =>
  within(screen.getByRole("listbox"))
    .getAllByRole("option")
    .map((o) => o.textContent?.trim());

const field = (name: string) => screen.getByLabelText(name) as HTMLInputElement;

describe("EntryEditor keyboard entry (REG-030)", () => {
  it("each empty field names what goes in it", () => {
    render(EntryEditor, { account: 1 });
    for (const name of ["Num", "Payee", "Payment", "Deposit", "Category", "Memo"]) {
      expect(screen.getByLabelText(name).getAttribute("placeholder")).toBe(name);
    }
    expect(within(screen.getByLabelText("Tag")).getByRole("option", { name: "Tag" })).toBeTruthy();
  });

  it("+ / - / t adjust the date field", async () => {
    render(EntryEditor, { account: 1 });
    const date = field("Date");
    expect(date.value).toBe("09/24/2026");
    await fireEvent.keyDown(date, { key: "+" });
    expect(date.value).toBe("09/25/2026");
    await fireEvent.keyDown(date, { key: "-" });
    await fireEvent.keyDown(date, { key: "-" });
    expect(date.value).toBe("09/23/2026");
    await fireEvent.keyDown(date, { key: "t" });
    expect(date.value).toBe("09/24/2026");
  });

  // FA-49: the window stays open past midnight.
  it("an untouched new entry moves on with the date; one begun or dated by hand stays", async () => {
    render(EntryEditor, { account: 1 });
    expect(field("Date").value).toBe("09/24/2026");
    listsState.today = "2026-09-25";
    await tick();
    expect(field("Date").value).toBe("09/25/2026");
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    listsState.today = "2026-09-26";
    await tick();
    expect(field("Date").value).toBe("09/25/2026");
    await fireEvent.input(field("Payee"), { target: { value: "" } });
    await fireEvent.input(field("Date"), { target: { value: "09/20/2026" } });
    listsState.today = "2026-09-27";
    await tick();
    expect(field("Date").value).toBe("09/20/2026");
  });

  it("a short date gets its year on leaving the field; bad text is kept", async () => {
    render(EntryEditor, { account: 1 });
    const date = field("Date");
    await fireEvent.input(date, { target: { value: "3/5" } });
    await fireEvent.blur(date);
    expect(date.value).toBe("03/05/2026");
    await fireEvent.input(date, { target: { value: "3/45" } });
    await fireEvent.blur(date);
    expect(date.value).toBe("3/45");
  });

  it("Enter saves a payment and resets for the next entry", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "12.5" } });
    await pick("Category", "fuel");
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    const [entry, name] = c.entryCreate.mock.calls[0];
    expect(name).toBe("Shell");
    expect(entry.amount).toBe("-12.50");
    expect(entry.date).toBe("2026-09-24");
    expect(entry.lines[0].target).toEqual({ kind: "category", id: 6 });
    await waitFor(() => expect(field("Payment").value).toBe(""));
  });

  it("warns about an Uncategorized line and saves only if told to (REG-160)", async () => {
    c.entryWarnings.mockImplementation(() => ok(["uncategorized" as const]));
    const { confirmState } = await import("../state/confirm.svelte");
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    try {
      render(EntryEditor, { account: 1 });
      await fireEvent.input(field("Payment"), { target: { value: "9" } });
      await pick("Category", "food");
      const form = field("Date").closest("form")!;
      await fireEvent.submit(form);
      await waitFor(() => expect(ask).toHaveBeenCalledWith("A line is in Uncategorized. Save anyway?"));
      await new Promise((r) => setTimeout(r, 0)); // the declined save finishes
      expect(c.entryCreate).not.toHaveBeenCalled();
      await fireEvent.submit(form);
      await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    } finally {
      c.entryWarnings.mockImplementation(() => ok([]));
      ask.mockRestore();
    }
  });

  it("saves after picking a category and resets for the next entry", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "9" } });
    await pick("Category", "food");
    const cat = screen.getByLabelText("Category");
    expect((cat as HTMLInputElement).value).toBe("Food");
    await fireEvent.submit(cat.closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    await screen.findByText(/Saved 09\/24\/2026/);
    expect(field("Payment").value).toBe("");
    expect(document.activeElement).toBe(field("Date"));
  });

  it("New tag… typed, then Save: the new tag is made first and saved (#67)", async () => {
    listsState.tags = [{ id: 3, name: "Old", hidden: false }] as never;
    vi.spyOn(listsState, "loadAll").mockResolvedValue(undefined as never);
    // The tag is made slowly: Save must wait for it.
    c.tagCreate.mockImplementation(
      () => new Promise((r) => setTimeout(() => r({ status: "ok", data: { id: 9, name: "X", hidden: false } }), 20)) as never,
    );
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "9" } });
    await pick("Category", "food");
    const tag = screen.getByLabelText("Tag") as HTMLSelectElement;
    tag.value = "3";
    await fireEvent.change(tag);
    tag.value = "__new__";
    await fireEvent.change(tag);
    const box = await screen.findByLabelText("New tag name");
    await fireEvent.input(box, { target: { value: "X" } });
    // Clicking Save: the box loses focus, then the form submits.
    await fireEvent.blur(box);
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.tagCreate).toHaveBeenCalledTimes(1);
    expect(c.entryCreate.mock.calls[0][0].tags).toEqual([9]);
  });

  it("New from Reconcile: Date empty, saved cleared (RCN-080)", async () => {
    render(EntryEditor, { account: 1 });
    registerState.newEntry = { account: 1 };
    await waitFor(() => expect(field("Date").value).toBe(""));
    expect(registerState.newEntry).toBeNull();
    await fireEvent.input(field("Payment"), { target: { value: "9" } });
    await pick("Category", "food");
    await fireEvent.submit(field("Date").closest("form")!);
    expect(await screen.findByText(/Enter a valid date/)).toBeTruthy();
    expect(c.entryCreate).not.toHaveBeenCalled();
    await fireEvent.input(field("Date"), { target: { value: "01/28/2026" } });
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0]).toMatchObject({ date: "2026-01-28", cleared: "cleared" });
  });

  it("New from Reconcile for another account is left alone", async () => {
    render(EntryEditor, { account: 1 });
    registerState.newEntry = { account: 2 };
    await Promise.resolve();
    expect(field("Date").value).toBe("09/24/2026");
    expect(registerState.newEntry).toEqual({ account: 2 });
    registerState.newEntry = null;
  });

  it("shows an error when the command rejects with a bare string", async () => {
    c.entryCreate.mockImplementation(() =>
      Promise.resolve({ status: "error" as const, error: "invalid args `entry`" as never }),
    );
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "9" } });
    await pick("Category", "food");
    await fireEvent.submit(field("Date").closest("form")!);
    expect((await screen.findByRole("alert")).textContent).toContain("invalid args");
  });

  it("typing a deposit clears the payment", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "5" } });
    await fireEvent.input(field("Deposit"), { target: { value: "7" } });
    expect(field("Payment").value).toBe("");
  });

  it("Enter on an empty new row does nothing, not even an error", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.submit(field("Date").closest("form")!);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it("shows a message and does not save without a category", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "5" } });
    await fireEvent.submit(field("Date").closest("form")!);
    expect((await screen.findByRole("alert")).textContent).toContain("category");
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it("Escape cancels and clears the row", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "5" } });
    await fireEvent.keyDown(field("Payment"), { key: "Escape" });
    expect(field("Payment").value).toBe("");
  });

  it("a known payee fills in only its name, in its own spelling (#76, #77)", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "costco" } });
    await fireEvent.change(field("Payee"));
    expect(field("Payee").value).toBe("Costco");
    expect(field("Payment").value).toBe("");
    expect(field("Memo").value).toBe("");
    expect((screen.getByLabelText("Category") as HTMLInputElement).value).toBe("");
    expect(confirmState.message).toBeNull();
  });
});

describe("Payee completion (PAY-020)", () => {
  it("Tab on a unique match takes its name and nothing else", async () => {
    render(EntryEditor, { account: 1 });
    const payee = field("Payee");
    await fireEvent.input(payee, { target: { value: "cost" } });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("Costco");
    expect(field("Payment").value).toBe("");
    expect((screen.getByLabelText("Category") as HTMLInputElement).value).toBe("");
  });

  it("an exact match wins over longer names, ignoring case (#76)", async () => {
    listsState.payees = [
      ...listsState.payees,
      { id: 2, name: "Costco Gas", default_category: null, default_tag: null, default_memo: "", default_amount: null, hidden: false, created_at: "" },
    ];
    render(EntryEditor, { account: 1 });
    const payee = field("Payee");
    await fireEvent.input(payee, { target: { value: "COSTCO" } });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("Costco");
  });

  it("typing completes the name, the rest selected; deleting does not (#76)", async () => {
    c.payeeSearch.mockImplementation(() => ok(listsState.payees));
    render(EntryEditor, { account: 1 });
    const payee = field("Payee");
    payee.focus();
    await fireEvent.input(payee, { target: { value: "cos" }, inputType: "insertText" });
    await waitFor(() => expect(payee.value).toBe("Costco"));
    expect([payee.selectionStart, payee.selectionEnd]).toEqual([3, 6]);
    await fireEvent.input(payee, { target: { value: "co" }, inputType: "deleteContentBackward" });
    await waitFor(() => expect(c.payeeSearch).toHaveBeenLastCalledWith("co", 10));
    expect(payee.value).toBe("co");
  });

  it("Enter takes it and moves to Payment without saving", async () => {
    render(EntryEditor, { account: 1 });
    const payee = field("Payee");
    await fireEvent.input(payee, { target: { value: "cos" } });
    await fireEvent.keyDown(payee, { key: "Enter" });
    expect(payee.value).toBe("Costco");
    expect(document.activeElement).toBe(field("Payment"));
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it.each(["Tab", "Enter"])("%s keeps the text after a deletion, until more is typed (#178)", async (key) => {
    render(EntryEditor, { account: 1 });
    const payee = field("Payee");
    const type = (value: string, inputType: string) => fireEvent.input(payee, { target: { value }, inputType });
    await type("cost", "insertText");
    await type("cos", "deleteContentBackward");
    await fireEvent.keyDown(payee, { key });
    expect(payee.value).toBe("cos");
    await type("cost", "insertText");
    await fireEvent.keyDown(payee, { key });
    expect(payee.value).toBe("Costco");
  });

  it("does nothing when nothing, or more than one payee, matches", async () => {
    listsState.payees = [
      ...listsState.payees,
      { id: 2, name: "Costa Rica Trip", default_category: null, default_tag: null, default_memo: "", default_amount: null, hidden: false, created_at: "" },
    ];
    render(EntryEditor, { account: 1 });
    const payee = field("Payee");
    await fireEvent.input(payee, { target: { value: "cost" } });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("cost");
    await fireEvent.input(payee, { target: { value: "zzz" } });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("zzz");
  });
});

describe("editing an existing transaction", () => {
  const entry = {
    account: 1, date: "2026-09-23", payee: 1, check_num: "", memo: "m", notes: "",
    amount: "-3500.00", cleared: "unmarked" as const, tags: [],
    lines: [{ target: { kind: "account" as const, id: 2 }, amount: "-3500.00", memo: "", cleared: "unmarked" as const, tags: [] }],
  };

  it("Save calls entryUpdate and then closes the editor", async () => {
    c.entryGet.mockImplementation(() => ok(entry));
    c.entryUpdate.mockImplementation(() => ok(null));
    const ondone = vi.fn();
    render(EntryEditor, { account: 1, txn: 7, ondone });
    await waitFor(() => expect(field("Payment").value).toBe("3,500.00"));
    await fireEvent.input(field("Memo"), { target: { value: "changed" } });
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryUpdate).toHaveBeenCalledTimes(1));
    const [id, e, name, confirmed] = c.entryUpdate.mock.calls[0];
    expect([id, name, confirmed]).toEqual([7, "Costco", false]);
    expect(e.memo).toBe("changed");
    await waitFor(() => expect(ondone).toHaveBeenCalled());
  });

  it("a foreign amount typed over a saved one saves the dollars (REG-036)", async () => {
    c.entryGet.mockImplementation(() => ok(entry));
    c.entryUpdate.mockReset();
    c.entryUpdate.mockImplementation(() => ok(null));
    c.fxConvert.mockReset();
    c.fxConvert.mockImplementation(() => ok({ amount: "12.15", memo: "CHF 10.00 @ 1.2151" }) as never);
    const ondone = vi.fn();
    render(EntryEditor, { account: 1, txn: 7, ondone });
    await waitFor(() => expect(field("Payment").value).toBe("3,500.00"));
    await fireEvent.input(field("Payment"), { target: { value: "10CHF" } });
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryUpdate).toHaveBeenCalledTimes(1));
    const e = c.entryUpdate.mock.calls[0][1];
    expect(e.amount).toBe("-12.15");
    expect(e.memo).toContain("CHF 10.00 @ 1.2151");
    await waitFor(() => expect(ondone).toHaveBeenCalled());
  });

  it("Enter on an untouched edit writes nothing and closes as saved", async () => {
    c.entryGet.mockImplementation(() => ok(entry));
    const ondone = vi.fn();
    render(EntryEditor, { account: 1, txn: 7, ondone });
    await waitFor(() => expect(field("Payment").value).toBe("3,500.00"));
    await fireEvent.submit(field("Date").closest("form")!);
    expect(c.entryUpdate).not.toHaveBeenCalled();
    expect(ondone).toHaveBeenCalledWith(true);
  });

  it("asks to confirm when Rust requires it, then repeats", async () => {
    c.entryGet.mockImplementation(() => ok(entry));
    c.entryUpdate
      .mockImplementationOnce(() => Promise.resolve({ status: "error" as const, error: { kind: "confirmation_required" as const, message: "Reconciled. Change it?" } }))
      .mockImplementation(() => ok(null));
    const { confirmState } = await import("../state/confirm.svelte");
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    const ondone = vi.fn();
    render(EntryEditor, { account: 1, txn: 7, ondone });
    await waitFor(() => expect(field("Payment").value).toBe("3,500.00"));
    await fireEvent.input(field("Memo"), { target: { value: "changed" } });
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryUpdate).toHaveBeenCalledTimes(2));
    expect(ask).toHaveBeenCalledWith("Reconciled. Change it?");
    expect(c.entryUpdate.mock.calls[1][3]).toBe(true);
    await waitFor(() => expect(ondone).toHaveBeenCalled());
  });
});

describe("mixed-sign splits (TXN-020)", () => {
  const paycheck = {
    account: 1, date: "2026-09-23", payee: 1, check_num: "", memo: "", notes: "",
    amount: "2000.00", cleared: "unmarked" as const, tags: [],
    lines: [
      { target: { kind: "category" as const, id: 5 }, amount: "2500.00", memo: "", cleared: "unmarked" as const, tags: [] },
      { target: { kind: "category" as const, id: 6 }, amount: "-500.00", memo: "", cleared: "unmarked" as const, tags: [] },
    ],
  };

  it("an opened split scrolls into view with its lines drawn", async () => {
    const seen: boolean[] = [];
    const spy = vi.fn(function (this: HTMLElement) {
      seen.push(this.querySelector('[aria-label="Split 2 amount"]') !== null);
    });
    Object.defineProperty(HTMLElement.prototype, "scrollIntoView", { value: spy, configurable: true });
    c.entryGet.mockImplementation(() => ok(paycheck));
    registerState.editSplit = true;
    render(EntryEditor, { account: 1, txn: 7, split: true, ondone: vi.fn() });
    await waitFor(() => expect(field("Split 2 amount").value).toBe("-500.00"));
    await waitFor(() => expect(seen).toContain(true));
    delete (HTMLElement.prototype as { scrollIntoView?: unknown }).scrollIntoView;
  });

  it("marks the split line a search matched, and only that one (#82)", async () => {
    c.entryGet.mockImplementation(() => ok(paycheck));
    registerState.editLine = 1;
    render(EntryEditor, { account: 1, txn: 7, line: 1, ondone: vi.fn() });
    await waitFor(() => expect(screen.getByLabelText("Split line 2").getAttribute("aria-current")).toBe("true"));
    expect(screen.getByLabelText("Split line 1").getAttribute("aria-current")).toBeNull();
    expect(registerState.editLine).toBeNull();
    // Removing the line above keeps the mark on the matched line.
    await fireEvent.click(screen.getByRole("button", { name: "Remove split 1" }));
    await waitFor(() => expect(screen.getByLabelText("Split line 1").getAttribute("aria-current")).toBe("true"));
  });

  it("an edit shows the opposite line with '-' and saves it unchanged", async () => {
    c.entryGet.mockImplementation(() => ok(paycheck));
    c.entryUpdate.mockImplementation(() => ok(null));
    render(EntryEditor, { account: 1, txn: 7, ondone: vi.fn() });
    await waitFor(() => expect(field("Split 2 amount").value).toBe("-500.00"));
    expect(field("Split 1 amount").value).toBe("2500.00");
    await fireEvent.input(field("Memo"), { target: { value: "pay" } });
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryUpdate).toHaveBeenCalledTimes(1));
    expect(c.entryUpdate.mock.calls[0][1].lines.map((l: { amount: string }) => l.amount))
      .toEqual(["2500.00", "-500.00"]);
  });

  it("a split amount is kept as typed and refused when it is no amount", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Deposit"), { target: { value: "2000" } });
    await pick("Category", "split");
    await fireEvent.input(field("Split 2 amount"), { target: { value: "-5a00" } });
    await fireEvent.blur(field("Split 2 amount"));
    expect(field("Split 2 amount").value).toBe("-5a00");
    await waitFor(() => expect(screen.getByText(/-5a00.*is not an amount/)).toBeTruthy());
  });
});

describe("amount sums (REG-035)", () => {
  const sums: Record<string, string> = { "2.99+3.39": "6.38", "3-10": "-7.00", "-5+2": "-3.00", "1000+234": "1234.00" };
  beforeEach(() => {
    c.amountEval.mockImplementation((text: string) =>
      text in sums
        ? ok(sums[text])
        : (Promise.resolve({ status: "error", error: { message: "cannot divide by zero" } }) as never),
    );
  });

  it("leaving Payment works the sum out in Rust", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "2.99+3.39" } });
    expect(field("Payment").value).toBe("2.99+3.39");
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("6.38"));
    expect(c.amountEval).toHaveBeenCalledWith("2.99+3.39");
  });

  it("= works it out at once and is not typed", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Deposit"), { target: { value: "1000+234" } });
    const ev = new InputEvent("beforeinput", { data: "=", cancelable: true, bubbles: true });
    field("Deposit").dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(true);
    await waitFor(() => expect(field("Deposit").value).toBe("1,234.00"));
  });

  it("brackets reach Rust as typed", async () => {
    sums["(10+5)/4"] = "3.75";
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "(10+5)/4" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("3.75"));
    expect(c.amountEval).toHaveBeenCalledWith("(10+5)/4");
  });

  it("a negative Payment sum is an error and is kept as typed", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "3-10" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(screen.getByText(/Payment 3-10 = -7\.00: it cannot be negative/)).toBeTruthy());
    expect(field("Payment").value).toBe("3-10");
  });

  it("Enter works a sum out before saving", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "2.99+3.39" } });
    await pick("Category", "fuel");
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0].amount).toBe("-6.38");
  });

  it("a sum Rust cannot work out blocks the save with its message", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "5/0" } });
    await pick("Category", "fuel");
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(screen.getByText(/cannot divide by zero/)).toBeTruthy());
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it("a split line sum may come out negative: the line goes the other way", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Deposit"), { target: { value: "2000" } });
    await pick("Category", "split");
    await fireEvent.input(field("Split 2 amount"), { target: { value: "-5+2" } });
    await fireEvent.blur(field("Split 2 amount"));
    await waitFor(() => expect(field("Split 2 amount").value).toBe("-3.00"));
  });
});

describe("foreign amounts (REG-036)", () => {
  beforeEach(() => {
    c.amountEval.mockClear();
    c.fxConvert.mockReset();
    c.fxConvert.mockImplementation(() => ok({ amount: "95.14", memo: "EUR 85.00 @ 1.1193" }) as never);
  });

  const date = () => expect.stringMatching(/^\d{4}-\d{2}-\d{2}$/);

  it("letters can be typed; leaving Payment fills in dollars and the memo note", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "85 eur" } });
    expect(field("Payment").value).toBe("85 eur");
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("95.14"));
    expect(c.fxConvert).toHaveBeenCalledWith("85 eur", date());
    expect(field("Memo").value).toBe("EUR 85.00 @ 1.1193");
    expect(c.amountEval).not.toHaveBeenCalled();
  });

  const costco = async () => {
    registerState.prefill = { entry: costcoEntry(), schedule: 9, due: "2026-09-24" };
    await waitFor(() => expect(field("Memo").value).toBe("bulk"));
  };

  it("the note replaces a memo a scheduled transaction filled in", async () => {
    render(EntryEditor, { account: 1 });
    await costco();
    await fireEvent.input(field("Payment"), { target: { value: "85 eur" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("95.14"));
    expect(field("Memo").value).toBe("EUR 85.00 @ 1.1193");
  });

  it("a filled-in memo that was changed stays, with the note after it", async () => {
    render(EntryEditor, { account: 1 });
    await costco();
    await fireEvent.input(field("Memo"), { target: { value: "bulk paper" } });
    await fireEvent.input(field("Payment"), { target: { value: "85 eur" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("95.14"));
    expect(field("Memo").value).toBe("bulk paper; EUR 85.00 @ 1.1193");
  });

  it("dollars leave a filled-in memo alone", async () => {
    c.fxConvert.mockImplementation(() => ok({ amount: "85.00", memo: "" }) as never);
    render(EntryEditor, { account: 1 });
    await costco();
    await fireEvent.input(field("Payment"), { target: { value: "85 usd" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("85.00"));
    expect(field("Memo").value).toBe("bulk");
  });

  it("a memo already typed stays, with the note after it", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Memo"), { target: { value: "Zurich lunch" } });
    await fireEvent.input(field("Deposit"), { target: { value: "85 eur" } });
    await fireEvent.blur(field("Deposit"));
    await waitFor(() => expect(field("Deposit").value).toBe("95.14"));
    expect(field("Memo").value).toBe("Zurich lunch; EUR 85.00 @ 1.1193");
  });

  it("a failed lookup keeps the text, shows why, and does not save", async () => {
    c.fxConvert.mockImplementation(
      () => Promise.resolve({ status: "error", error: { message: "rate lookup failed: no connection" } }) as never,
    );
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "85 eur" } });
    await pick("Category", "fuel");
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(screen.getByText(/no connection/)).toBeTruthy());
    expect(field("Payment").value).toBe("85 eur");
    expect(field("Memo").value).toBe("");
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it("changing the date afterwards leaves the amount and memo alone", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "85 eur" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("95.14"));
    await fireEvent.input(field("Date"), { target: { value: "10/01/2026" } });
    await fireEvent.blur(field("Date"));
    await fireEvent.blur(field("Payment"));
    expect(c.fxConvert).toHaveBeenCalledTimes(1);
    expect(field("Payment").value).toBe("95.14");
    expect(field("Memo").value).toBe("EUR 85.00 @ 1.1193");
  });

  it("a split line converts on its own, with the note in its memo", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "200" } });
    await pick("Category", "split");
    await fireEvent.input(field("Split 1 amount"), { target: { value: "85 eur" } });
    await fireEvent.blur(field("Split 1 amount"));
    await waitFor(() => expect(field("Split 1 amount").value).toBe("95.14"));
    expect(field("Split 1 memo").value).toBe("EUR 85.00 @ 1.1193");
    expect(field("Memo").value).toBe("");
  });

  it("a plain amount or a sum makes no lookup", async () => {
    c.amountEval.mockImplementation(() => ok("6.38") as never);
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "2.99+3.39" } });
    await fireEvent.blur(field("Payment"));
    await waitFor(() => expect(field("Payment").value).toBe("6.38"));
    await fireEvent.input(field("Payment"), { target: { value: "12.50" } });
    await fireEvent.blur(field("Payment"));
    expect(c.fxConvert).not.toHaveBeenCalled();
  });
});

describe("saving twice", () => {
  it("Enter on the Tag field while a save is running saves once", async () => {
    let finish: (v: unknown) => void = () => {};
    c.entryCreate.mockImplementation(() => new Promise((r) => (finish = r)) as never);
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "5" } });
    await pick("Category", "food");
    const tag = screen.getByLabelText("Tag");
    await fireEvent.keyDown(tag, { key: "Enter" });
    await fireEvent.keyDown(tag, { key: "Enter" });
    finish({ status: "ok", data: 1 });
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalled());
    expect(c.entryCreate).toHaveBeenCalledTimes(1);
  });
});

describe("Category type-ahead (REG-030)", () => {
  it("finds an account by typing its name without brackets", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "50" } });
    const box = screen.getByLabelText("Category");
    await fireEvent.input(box, { target: { value: "check" } });
    expect(listed()).toContain("[Checking]");
    await fireEvent.keyDown(box, { key: "Enter" });
    expect((box as HTMLInputElement).value).toBe("[Checking]");
    await fireEvent.submit(box.closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0].lines[0].target).toEqual({ kind: "account", id: 2 });
  });

  it("lists categories and accounts together and never the account being edited", async () => {
    render(EntryEditor, { account: 1 });
    const box = screen.getByLabelText("Category");
    await fireEvent.input(box, { target: { value: "f" } });
    expect(listed()).toEqual(expect.arrayContaining(["Food", "Fuel"]));
    await fireEvent.input(box, { target: { value: "savings" } });
    // Nothing matches, so the only row offers to create it.
    expect(listed()).toEqual(["+ Create new expense category “savings”"]);
  });

  it("Tab takes the highlighted match; Esc closes the list without cancelling the entry", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "5" } });
    const box = screen.getByLabelText("Category") as HTMLInputElement;
    await fireEvent.input(box, { target: { value: "fu" } });
    await fireEvent.keyDown(box, { key: "Escape" });
    expect(screen.queryByRole("listbox")).toBeNull();
    expect(field("Payment").value).toBe("5");
    await fireEvent.input(box, { target: { value: "fu" } });
    await fireEvent.keyDown(box, { key: "Tab" });
    expect(box.value).toBe("Fuel");
  });
});

describe("an amount is kept as typed; a wrong one is refused (REG-035)", () => {
  const save = () => fireEvent.submit(field("Date").closest("form")!);

  it.each(["12..5", "12a.5", "-5", "2#3"])("%j is not changed and not saved", async (text) => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: text } });
    await pick("Category", "fuel");
    await save();
    await waitFor(() => expect(screen.getByRole("alert").textContent).toContain(text));
    expect(field("Payment").value).toBe(text);
    expect(c.entryCreate).not.toHaveBeenCalled();
    // Typing over it takes the message away.
    await fireEvent.input(field("Payment"), { target: { value: "5" } });
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("a stored entry is let go of (REG-030)", () => {
  it("a payee list that cannot be read does not store it twice", async () => {
    c.payeeList.mockImplementation(() => Promise.resolve({ status: "error", error: { message: "disk error" } }) as never);
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "12.5" } });
    await pick("Category", "fuel");
    const form = field("Date").closest("form")!;
    await fireEvent.submit(form);
    await waitFor(() => expect(screen.getByText(/^Saved, but the payee list could not be read: disk error/)).toBeTruthy());
    expect(field("Payment").value).toBe("");
    await fireEvent.submit(form);
    expect(c.entryCreate).toHaveBeenCalledTimes(1);
  });
});

describe("typing not saved is kept (REG-030)", () => {
  it("a new entry is back when its row is drawn again, for its account only", async () => {
    const first = render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "12.5" } });
    expect(entryDrafts.question()).toContain("an entry in Savings");
    first.unmount();
    const other = render(EntryEditor, { account: 2 });
    expect(field("Payee").value).toBe("");
    other.unmount();
    render(EntryEditor, { account: 1 });
    expect(field("Payee").value).toBe("Shell");
    expect(field("Payment").value).toBe("12.5");
  });

  it("an untouched row leaves nothing to ask about", () => {
    render(EntryEditor, { account: 1 }).unmount();
    expect(entryDrafts.question()).toBeNull();
  });

  it("a row edit is back; one whose transaction changed is dropped with a message", async () => {
    c.entryGet.mockImplementation(() => ok(costcoEntry()));
    const edit = async () => {
      const r = render(EntryEditor, { account: 1, txn: 7, ondone: vi.fn() });
      await waitFor(() => expect(field("Payment").value).not.toBe(""));
      return r;
    };
    const first = await edit();
    await fireEvent.input(field("Memo"), { target: { value: "mine" } });
    first.unmount();
    expect(entryDrafts.keptEdits(1)).toEqual([7]);
    const second = await edit();
    expect(field("Memo").value).toBe("mine");
    second.unmount();
    c.entryGet.mockImplementation(() => ok(costcoEntry("stored since")));
    await edit();
    expect(field("Memo").value).toBe("stored since");
    expect(screen.getByRole("alert").textContent).toContain("has changed since");
  });

  it("a save that fails after the row went away keeps the entry", async () => {
    let fail: () => void = () => {};
    c.entryCreate.mockImplementation(
      () => new Promise((r) => (fail = () => r({ status: "error", error: { message: "locked" } } as never))),
    );
    const first = render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "12.5" } });
    await pick("Category", "fuel");
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    first.unmount();
    expect(entryDrafts.question()).toBeNull();
    fail();
    await waitFor(() => expect(entryDrafts.question()).toContain("an entry in Savings"));
  });

  it("a new date format rewrites the date and keeps its day (SET-030)", async () => {
    const was = bookSettings.value;
    try {
      render(EntryEditor, { account: 1 });
      await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
      await fireEvent.input(field("Date"), { target: { value: "03/04/2026" } });
      bookSettings.value = { ...was, date_format: "dmy" };
      await waitFor(() => expect(field("Date").value).toBe("04/03/2026"));
    } finally {
      bookSettings.value = was;
    }
  });
});

// A stand-in for Rust: total minus parts, in cents (test-only arithmetic).
const cents = (m: string) => Math.round(parseFloat(m) * 100);
const fmt = (n: number) => `${n < 0 ? "-" : ""}${Math.floor(Math.abs(n) / 100)}.${String(Math.abs(n) % 100).padStart(2, "0")}`;
const rustRemainder = (total: string, parts: string[]) =>
  ok(fmt(cents(total) - parts.reduce((a, p) => a + cents(p), 0)));

describe("split amounts offer what is left", () => {
  beforeEach(() => {
    c.splitRemainder.mockImplementation(rustRemainder);
  });

  it("entering Split mode puts the whole amount on line 1 and focuses it", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    expect(field("Split 2 amount").value).toBe("");
    expect(document.activeElement).toBe(screen.getByLabelText("Split 1 category"));
  });

  it("moving to the next line offers the updated balance", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    await fireEvent.input(field("Split 1 amount"), { target: { value: "60" } });
    await fireEvent.focusIn(screen.getByLabelText("Split line 2"));
    await waitFor(() => expect(field("Split 2 amount").value).toBe("40.00"));
  });

  it("offers nothing once the split is complete", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    await fireEvent.focusIn(screen.getByLabelText("Split line 2"));
    await new Promise((r) => setTimeout(r, 20));
    expect(field("Split 2 amount").value).toBe("");
  });

  it("Tab out of the last line with an amount left opens a new line", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    await fireEvent.input(field("Split 1 amount"), { target: { value: "60" } });
    await fireEvent.input(field("Split 2 amount"), { target: { value: "10" } });
    await screen.findByText(/Remainder: ✗ -?30\.00/);
    await fireEvent.keyDown(field("Split 2 memo"), { key: "Tab" });
    await waitFor(() => expect(field("Split 3 amount").value).toBe("30.00"));
  });
});

describe("the filled-in split line follows the others (#74)", () => {
  beforeEach(() => {
    c.splitRemainder.mockImplementation(rustRemainder);
  });

  async function thirtySeventy() {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    await fireEvent.input(field("Split 1 amount"), { target: { value: "30" } });
    await fireEvent.focusIn(screen.getByLabelText("Split line 2"));
    await waitFor(() => expect(field("Split 2 amount").value).toBe("70.00"));
  }

  it("changing an earlier line refills it", async () => {
    await thirtySeventy();
    await fireEvent.input(field("Split 1 amount"), { target: { value: "40" } });
    await waitFor(() => expect(field("Split 2 amount").value).toBe("60.00"));
    await screen.findByText(/Remainder: ✓ 0\.00/);
  });

  it("changing the total refills it", async () => {
    await thirtySeventy();
    await fireEvent.input(field("Payment"), { target: { value: "120" } });
    await waitFor(() => expect(field("Split 2 amount").value).toBe("90.00"));
  });

  it("an earlier line taking it all leaves it empty", async () => {
    await thirtySeventy();
    await fireEvent.input(field("Split 1 amount"), { target: { value: "100" } });
    await waitFor(() => expect(field("Split 2 amount").value).toBe(""));
  });

  it("a line the user typed in is never refilled", async () => {
    await thirtySeventy();
    await fireEvent.input(field("Split 2 amount"), { target: { value: "50" } });
    await fireEvent.input(field("Split 1 amount"), { target: { value: "40" } });
    await screen.findByText(/Remainder: ✗ -10\.00/);
    expect(field("Split 2 amount").value).toBe("50");
  });

  it("works for a deposit too", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Deposit"), { target: { value: "100" } });
    await pick("Category", "split");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    await fireEvent.input(field("Split 1 amount"), { target: { value: "25" } });
    await fireEvent.focusIn(screen.getByLabelText("Split line 2"));
    await waitFor(() => expect(field("Split 2 amount").value).toBe("75.00"));
    await fireEvent.input(field("Split 1 amount"), { target: { value: "35" } });
    await waitFor(() => expect(field("Split 2 amount").value).toBe("65.00"));
  });
});

describe("split panel placement", () => {
  async function open() {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    const panel = await screen.findByRole("group", { name: "Split lines" });
    const cells = field("Date").parentElement!;
    return { panel, cells };
  }
  const before = (a: Element, b: Element) =>
    !!(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING);

  it("is above the entry line when the register sorts ascending", async () => {
    registerState.descending = false;
    const { panel, cells } = await open();
    expect(before(panel, cells)).toBe(true);
  });

  it("is below the entry line when the register sorts descending", async () => {
    registerState.descending = true;
    const { panel, cells } = await open();
    expect(before(cells, panel)).toBe(true);
    registerState.descending = false;
  });
});

describe("saving does not change the entry row's height", () => {
  it("keeps one message line whether or not there is a message", async () => {
    const { container } = render(EntryEditor, { account: 1 });
    expect(container.querySelector(".msg")).toBeTruthy();
    await fireEvent.input(field("Payment"), { target: { value: "9" } });
    await pick("Category", "food");
    await fireEvent.submit(field("Date").closest("form")!);
    await screen.findByText(/Saved 09\/24\/2026/);
    expect(container.querySelectorAll(".msg")).toHaveLength(1);
  });
});

describe("Split button", () => {
  it("opens two split lines, the first keeping the category chosen so far, and is off while split", async () => {
    c.splitRemainder.mockImplementation(rustRemainder);
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "fuel");
    const btn = screen.getByRole("button", { name: "Split" }) as HTMLButtonElement;
    expect(btn.disabled).toBe(false);
    await fireEvent.click(btn);
    await screen.findByLabelText("Split 2 amount");
    expect((screen.getByLabelText("Split 1 category") as HTMLInputElement).value).toBe("Fuel");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    expect(btn.disabled).toBe(true);
    // Its place: just before Enter.
    const buttons = [...btn.parentElement!.querySelectorAll("button")].map((b) => b.getAttribute("aria-label") ?? b.textContent);
    expect(buttons).toEqual(["Split", "Enter", "Cancel"]);
  });
});

describe("split remainder validation (TXN-020)", () => {
  async function toSplit() {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await pick("Split 1 category", "food");
    await pick("Split 2 category", "fuel");
    await fireEvent.input(field("Split 1 amount"), { target: { value: "60" } });
    await fireEvent.input(field("Split 2 amount"), { target: { value: "30" } });
  }

  beforeEach(() => {
    c.splitRemainder.mockImplementation(rustRemainder);
  });

  it("asks Rust for the remainder with signed amounts and blocks a non-zero one", async () => {
    await toSplit();
    await waitFor(() =>
      expect(c.splitRemainder).toHaveBeenLastCalledWith("-100.00", ["-60.00", "-30.00"]),
    );
    await screen.findByText(/Remainder: ✗ -10\.00/);
    await fireEvent.submit(field("Date").closest("form")!);
    expect((await screen.findByRole("alert")).textContent).toContain("add up");
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it("Add line becomes Enter while the remainder is zero, and back when it isn't (#79)", async () => {
    await toSplit();
    const panel = screen.getByRole("group", { name: "Split lines" });
    await screen.findByText(/Remainder: ✗ -10\.00/);
    expect(within(panel).getByRole("button", { name: "Add line" })).toBeTruthy();
    expect(within(panel).queryByRole("button", { name: "Enter" })).toBeNull();

    await fireEvent.input(field("Split 2 amount"), { target: { value: "40" } });
    await screen.findByText(/Remainder: ✓/);
    expect(within(panel).queryByRole("button", { name: "Add line" })).toBeNull();
    // The entry row keeps its own Enter.
    expect(screen.getAllByRole("button", { name: "Enter" })).toHaveLength(2);

    await fireEvent.input(field("Split 2 amount"), { target: { value: "45" } });
    await screen.findByText(/Remainder: ✗ 5\.00/);
    expect(within(panel).getByRole("button", { name: "Add line" })).toBeTruthy();
    expect(within(panel).queryByRole("button", { name: "Enter" })).toBeNull();
  });

  it("stays Add line while a line with an amount has no category (#79)", async () => {
    await toSplit();
    const panel = screen.getByRole("group", { name: "Split lines" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Add line" }));
    await fireEvent.input(field("Split 3 amount"), { target: { value: "10" } });
    await screen.findByText(/Remainder: ✓/);
    expect(within(panel).getByRole("button", { name: "Add line" })).toBeTruthy();
    expect(within(panel).queryByRole("button", { name: "Enter" })).toBeNull();

    await pick("Split 3 category", "food");
    await waitFor(() => expect(within(panel).getByRole("button", { name: "Enter" })).toBeTruthy());
  });

  it("the split panel's Enter enters the transaction (#79)", async () => {
    await toSplit();
    await fireEvent.input(field("Split 2 amount"), { target: { value: "40" } });
    await screen.findByText(/Remainder: ✓/);
    const panel = screen.getByRole("group", { name: "Split lines" });
    await fireEvent.click(within(panel).getByRole("button", { name: "Enter" }));
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0].lines.map((l) => l.amount)).toEqual(["-60.00", "-40.00"]);
  });

  it("a second Enter while the remainder is checked does not save twice", async () => {
    await toSplit();
    await fireEvent.input(field("Split 2 amount"), { target: { value: "40" } });
    await screen.findByText(/Remainder: ✓/);
    // Hold every remainder answer until released.
    const held: (() => void)[] = [];
    c.splitRemainder.mockImplementation(
      () =>
        new Promise((r) => held.push(() => r({ status: "ok", data: "0.00" }))),
    );
    const form = field("Date").closest("form")!;
    await fireEvent.submit(form);
    await waitFor(() => expect(held.length).toBeGreaterThan(0));
    await fireEvent.submit(form);
    await new Promise((r) => setTimeout(r, 10));
    for (const release of held.splice(0)) release();
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 20));
    for (const release of held.splice(0)) release();
    await new Promise((r) => setTimeout(r, 20));
    expect(c.entryCreate).toHaveBeenCalledTimes(1);
  });

  it("lines that add up to more than the amount are refused, and the amount stays", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "184.23" } });
    await pick("Category", "split");
    await pick("Split 1 category", "food");
    await pick("Split 2 category", "fuel");
    await fireEvent.input(field("Split 1 amount"), { target: { value: "1.33" } });
    await fireEvent.input(field("Split 2 amount"), { target: { value: "189.90" } });
    await screen.findByText(/Remainder: ✗ 7\.00/);
    expect(field("Payment").value).toBe("184.23");
    await fireEvent.submit(field("Date").closest("form")!);
    expect((await screen.findByRole("alert")).textContent).toContain("add up");
    expect(c.entryCreate).not.toHaveBeenCalled();
  });

  it("saves when the remainder is zero", async () => {
    c.splitRemainder.mockImplementation(() => ok("0.00"));
    await toSplit();
    await screen.findByText(/Remainder: ✓ 0\.00/);
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0].lines).toHaveLength(2);
  });

  it("each split line takes its own tag; hidden tags are not offered", async () => {
    listsState.tags = [
      { id: 3, name: "Trip", hidden: false },
      { id: 4, name: "Old", hidden: true },
    ] as never;
    c.splitRemainder.mockImplementation(() => ok("0.00"));
    await toSplit();
    const tag2 = screen.getByLabelText("Split 2 tag") as HTMLSelectElement;
    expect([...tag2.options].map((o) => o.textContent)).toEqual(["—", "Trip"]);
    await fireEvent.change(tag2, { target: { value: "3" } });
    await screen.findByText(/Remainder: ✓ 0\.00/);
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0].lines.map((l) => l.tags)).toEqual([[], [3]]);
  });
});

describe("a payee's due scheduled transaction (#77, REC-110)", () => {
  const due = (over: Partial<OccurrenceView> = {}): OccurrenceView => ({
    schedule: 9, nominal: "2026-09-24", date: "2026-09-24", amount: "-40.00", direction: "outflow",
    status: "pending", account: 1, payee: 1, estimated: false, mode: "remind", overridden: false,
    txn: null, needs_review: false, overdue: false, actionable: true, ...over,
  }) as OccurrenceView;

  async function typeCostco() {
    await fireEvent.input(field("Payee"), { target: { value: "costco" } });
    await fireEvent.change(field("Payee"));
  }

  it("asks; Yes fills the entry from the schedule with the cursor on the amount", async () => {
    c.scheduleNextForPayee.mockImplementation(() => ok([due()]));
    c.schedulePrefill.mockImplementation(() => ok(costcoEntry()));
    render(EntryEditor, { account: 1 });
    await typeCostco();
    await waitFor(() => expect(confirmState.message).toBe("Is this the scheduled payment to Costco due 09/24/2026 for 40.00?"));
    expect(confirmState.choices).toEqual(["Yes", "No"]);
    confirmState.answer("Yes");
    await waitFor(() => expect(field("Payment").value).toBe("40.00"));
    expect(c.schedulePrefill).toHaveBeenCalledWith(9, "2026-09-24");
    expect(field("Memo").value).toBe("bulk");
    await waitFor(() => expect(document.activeElement).toBe(field("Payment")));
  });

  it("No keeps just the name", async () => {
    c.scheduleNextForPayee.mockImplementation(() => ok([due()]));
    render(EntryEditor, { account: 1 });
    await typeCostco();
    await waitFor(() => expect(confirmState.message).not.toBeNull());
    confirmState.answer("No");
    await Promise.resolve();
    expect(c.schedulePrefill).not.toHaveBeenCalled();
    expect(field("Payee").value).toBe("Costco");
    expect(field("Payment").value).toBe("");
  });

  it("several due: a list to choose from, with None of these", async () => {
    c.scheduleNextForPayee.mockImplementation(() => ok([due(), due({ schedule: 10, nominal: "2026-09-30", date: "2026-09-30", amount: "-55.00" })]));
    c.schedulePrefill.mockImplementation(() => ok(costcoEntry()));
    render(EntryEditor, { account: 1 });
    await typeCostco();
    await waitFor(() => expect(confirmState.message).toBe("Is this one of the scheduled payments to Costco?"));
    expect(confirmState.choices).toEqual(["Due 09/24/2026 for 40.00", "Due 09/30/2026 for 55.00", "None of these"]);
    confirmState.answer("Due 09/30/2026 for 55.00");
    await waitFor(() => expect(c.schedulePrefill).toHaveBeenCalledWith(10, "2026-09-30"));
  });

  it("asks however far ahead the occurrence is, not only inside the due list's window", async () => {
    // Nothing in the due list; Rust gives the schedule's next one for this
    // payee and account.
    c.scheduleNextForPayee.mockImplementation(() => ok([due({ nominal: "2027-01-25", date: "2027-01-25" })]));
    render(EntryEditor, { account: 1 });
    await typeCostco();
    await waitFor(() => expect(confirmState.message).toBe("Is this the scheduled payment to Costco due 01/25/2027 for 40.00?"));
    expect(c.scheduleNextForPayee).toHaveBeenCalledWith(1, 1);
  });

  it("no question for an occurrence that can't be entered yet", async () => {
    c.scheduleNextForPayee.mockImplementation(() => ok([due({ actionable: false })]));
    render(EntryEditor, { account: 1 });
    await typeCostco();
    await waitFor(() => expect(c.scheduleNextForPayee).toHaveBeenCalled());
    await Promise.resolve();
    expect(confirmState.message).toBeNull();
  });
});

describe("first split line category (#75)", () => {
  beforeEach(() => {
    bookSettings.value = { ...bookSettings.value, first_split_category: 6 };
    c.splitRemainder.mockImplementation(rustRemainder);
  });

  it("--Split-- starts line 1 with it, the cursor on its amount", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "split");
    await screen.findByLabelText("Split 2 amount");
    expect(field("Split 1 category").value).toBe("Fuel");
    expect(field("Split 2 category").value).toBe("");
    await waitFor(() => expect(document.activeElement).toBe(field("Split 1 amount")));
  });

  it("the Split button moves the chosen category to line 2", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Payment"), { target: { value: "100" } });
    await pick("Category", "food");
    await fireEvent.click(screen.getByRole("button", { name: "Split" }));
    await screen.findByLabelText("Split 2 amount");
    expect(field("Split 1 category").value).toBe("Fuel");
    expect(field("Split 2 category").value).toBe("Food");
    await waitFor(() => expect(field("Split 1 amount").value).toBe("100.00"));
    const a = field("Split 1 amount");
    expect(document.activeElement).toBe(a);
    expect([a.selectionStart, a.selectionEnd]).toEqual([0, 6]);
  });

  it("a hidden or missing category is left out", async () => {
    bookSettings.value = { ...bookSettings.value, first_split_category: 99 };
    render(EntryEditor, { account: 1 });
    await pick("Category", "split");
    await screen.findByLabelText("Split 2 amount");
    expect(field("Split 1 category").value).toBe("");
  });
});

describe("EntryEditor n in Num (#111)", () => {
  it("n and N become the next check number as soon as typed", async () => {
    c.nextCheckNumber.mockImplementation(() => ok("1043"));
    render(EntryEditor, { account: 2 });
    for (const key of ["n", "N"]) {
      await fireEvent.input(field("Num"), { target: { value: key } });
      await waitFor(() => expect(field("Num").value).toBe("1043"));
    }
    expect(c.nextCheckNumber).toHaveBeenCalledWith(2);
  });

  it("n inside other text is left as typed", async () => {
    render(EntryEditor, { account: 2 });
    for (const text of ["n12", "none"]) {
      await fireEvent.input(field("Num"), { target: { value: text } });
      await fireEvent.blur(field("Num"));
      expect(field("Num").value).toBe(text);
    }
    expect(c.nextCheckNumber).not.toHaveBeenCalled();
  });

  it("no number yet empties the cell with a note", async () => {
    c.nextCheckNumber.mockImplementation(() => ok(null));
    render(EntryEditor, { account: 2 });
    await fireEvent.input(field("Num"), { target: { value: "n" } });
    await waitFor(() => expect(field("Num").value).toBe(""));
    expect(screen.getByRole("status").textContent).toMatch(/No check number yet: type the first one/);
  });

  it("saving with n still in the cell saves the number", async () => {
    // The lookup on typing failed; the save looks again.
    c.nextCheckNumber.mockImplementationOnce(() => Promise.reject(new Error("busy")));
    c.nextCheckNumber.mockImplementation(() => ok("0107"));
    render(EntryEditor, { account: 2 });
    await fireEvent.input(field("Num"), { target: { value: "n" } });
    expect(field("Num").value).toBe("n");
    await fireEvent.input(field("Payee"), { target: { value: "Shell" } });
    await fireEvent.input(field("Payment"), { target: { value: "12.5" } });
    await pick("Category", "fuel");
    await fireEvent.submit(field("Date").closest("form")!);
    await waitFor(() => expect(c.entryCreate).toHaveBeenCalledTimes(1));
    expect(c.entryCreate.mock.calls[0][0].check_num).toBe("0107");
  });

  it("is not applied outside a checking register", async () => {
    render(EntryEditor, { account: 1 });
    await fireEvent.input(field("Num"), { target: { value: "n" } });
    await fireEvent.blur(field("Num"));
    expect(field("Num").value).toBe("n");
    expect(c.nextCheckNumber).not.toHaveBeenCalled();
  });
});
