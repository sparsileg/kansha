import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const create = vi.fn();
vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  return {
    ...real,
    commands: {
      scheduleCreate: (f: unknown) => {
        create(f);
        return ok({});
      },
      scheduleList: () => ok([]),
      scheduleDueList: () => ok([]),
      scheduleReviewList: () => ok([]),
      accountBar: () => ok({ balances: [], section_totals: [], net_worth: "0.00" }),
    },
  };
});

import ScheduleModal from "./ScheduleModal.svelte";
import { listsState } from "../state/lists.svelte";

describe("ScheduleModal", () => {
  it("shows a validation message and does not save an incomplete form", async () => {
    listsState.today = "2026-09-24";
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    await fireEvent.click(screen.getByRole("button", { name: "Save" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Choose an account");
    expect(create).not.toHaveBeenCalled();
  });

  it("lists investment accounts, except ones whose cash is linked", async () => {
    listsState.today = "2026-09-24";
    const acct = (id: number, name: string, investment: unknown) =>
      ({ id, name, status: "open", investment }) as never;
    const inv = (cash_mode: "internal" | "linked") => ({ cash_mode, linked_cash_account: null });
    listsState.accounts = [
      acct(1, "Checking", null),
      acct(2, "Brokerage 123", inv("internal")),
      acct(3, "Linked IRA", inv("linked")),
    ];
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    const names = within(screen.getByLabelText("Account")).getAllByRole("option").map((o) => o.textContent);
    expect(names).toEqual(["(choose)", "Checking", "Brokerage 123"]);
  });

  it("names the transaction types for the chosen account", async () => {
    listsState.today = "2026-09-24";
    const acct = (id: number, name: string, account_type: string, investment: unknown = null) =>
      ({ id, name, status: "open", account_type, investment }) as never;
    listsState.accounts = [
      acct(1, "Checking", "checking"),
      acct(2, "Visa", "credit_card"),
      acct(3, "Mortgage", "loan"),
      acct(4, "Brokerage", "brokerage", { cash_mode: "internal", linked_cash_account: null }),
      acct(5, "House", "other_asset"),
      acct(6, "Wallet", "cash"),
    ];
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    const type = screen.getByLabelText("Transaction type") as HTMLSelectElement;
    const names = () => Array.from(type.options).map((o) => o.textContent);
    expect(names()).toEqual(["Payment", "Deposit"]);
    const account = screen.getByLabelText("Account");
    const average = () => (screen.getByLabelText("Amount") as HTMLSelectElement).options[1].textContent;
    for (const [id, want, avg] of [
      ["1", ["Payment", "Deposit"], "Average of past payments"],
      ["2", ["Charge", "Payment"], "Average of past charges"],
      ["3", ["Increase", "Decrease"], "Average of past increases"],
      ["5", ["Decrease", "Increase"], "Average of past decreases"],
      ["4", ["Cash out", "Cash in"], "Average of past cash outs"],
      ["6", ["Spend", "Receive"], "Average of past amounts spent"],
    ] as const) {
      await fireEvent.change(account, { target: { value: id } });
      expect(names()).toEqual(want);
      expect(average()).toBe(avg);
    }
    // The other type: a deposit to checking averages past deposits.
    await fireEvent.change(account, { target: { value: "1" } });
    await fireEvent.change(type, { target: { value: "deposit" } });
    expect(average()).toBe("Average of past deposits");
  });

  it("the amount is fixed or the average of past payments (REC-065)", async () => {
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    expect(screen.queryByLabelText("Amount is an estimate (confirm each time)")).toBeNull();
    const kind = screen.getByLabelText("Amount") as HTMLSelectElement;
    expect(Array.from(kind.options).map((o) => o.textContent)).toEqual(["Fixed", "Average of past payments"]);
    expect(screen.queryByLabelText("Payments to average")).toBeNull();
    await fireEvent.change(kind, { target: { value: "average" } });
    const count = (await screen.findByLabelText("Payments to average")) as HTMLInputElement;
    expect(count.value).toBe("3");
    const amount = screen.getByLabelText("Line 1 amount") as HTMLInputElement;
    expect(amount.readOnly).toBe(true);
    expect(amount.placeholder).toBe("Average");
    // An average is entered by the user, on one line.
    const auto = within(screen.getByLabelText("Mode")).getByRole("option", { name: /automatically/ }) as HTMLOptionElement;
    expect(auto.disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Split" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("a short start or end date gets its year on leaving the field", async () => {
    listsState.today = "2026-09-24";
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    const start = screen.getByLabelText("First due on or after") as HTMLInputElement;
    await fireEvent.input(start, { target: { value: "11/2" } });
    await fireEvent.blur(start);
    expect(start.value).toBe("11/02/2026");
    await fireEvent.change(screen.getByLabelText("End"), { target: { value: "on_date" } });
    const end = screen.getByLabelText("End date") as HTMLInputElement;
    await fireEvent.input(end, { target: { value: "12/31/27" } });
    await fireEvent.blur(end);
    expect(end.value).toBe("12/31/2027");
    await fireEvent.input(end, { target: { value: "abc" } });
    await fireEvent.blur(end);
    expect(end.value).toBe("abc");
  });

  it("has one Scheduling section and no weekend choice", () => {
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    const legends = screen.getAllByRole("group").map((g) => g.querySelector("legend")?.textContent);
    expect(legends).toContain("Scheduling");
    for (const gone of ["How often", "Ends", "Entering"]) expect(legends).not.toContain(gone);
    expect(screen.queryByLabelText("On a weekend")).toBeNull();
  });

  it("offers the frequency choices and extra fields for Nth weekday", async () => {
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    const freq = screen.getByLabelText("Frequency") as HTMLSelectElement;
    expect(Array.from(freq.options).map((o) => o.textContent)).toContain("Quarterly");
    await fireEvent.change(freq, { target: { value: "nth_weekday" } });
    await waitFor(() => expect(screen.getByLabelText("Weekday")).toBeTruthy());
    expect(screen.getByLabelText("Week")).toBeTruthy();
  });

  it("a split line's amount is kept as typed", async () => {
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    await fireEvent.click(screen.getByRole("button", { name: "Split" }));
    const amount = screen.getByLabelText("Line 2 amount") as HTMLInputElement;
    await fireEvent.input(amount, { target: { value: "-5-00" } });
    expect(amount.value).toBe("-5-00");
  });

  it.each([
    ["one left", "safew", "Safeway"],
    ["several left", "she", "she"],
    ["none left", "Corner Shop", "Corner Shop"],
    ["an exact name beside a longer one", "shell", "Shell"],
    ["an empty field", "", ""],
  ])("Tab in Payee: %s (#178)", async (_, typed, want) => {
    listsState.today = "2026-09-24";
    listsState.payees = ["Safeway", "Shell", "Shell Oil"].map((name, i) => ({ id: i + 1, name, hidden: false, default_category: null })) as never;
    render(ScheduleModal, { id: null, fields: null, start: "2026-10-01" });
    const payee = screen.getByLabelText("Payee") as HTMLInputElement;
    await fireEvent.input(payee, { target: { value: typed }, inputType: "insertText" });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe(want);
    // After a deletion the text stays.
    await fireEvent.input(payee, { target: { value: "Safe" }, inputType: "deleteContentBackward" });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("Safe");
  });
});
