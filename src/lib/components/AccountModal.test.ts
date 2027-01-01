import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });
const brokerage = {
  name: "", account_type: "brokerage", group: "investments", tax_treatment: "taxable", description: "", institution: "",
  account_number: "", contact_phone: "", home_url: "", notes: "", opening_date: null, show_in_bar: true, show_in_list: true,
  sort_order: 0, interest_rate: null, credit_limit: null,
  investment: { subtype: null, cash_mode: "internal", linked_cash_account: null, mmf_mode: "cash", default_lot_method: "hifo" },
  other_asset: null, tax_line_out: null, tax_line_in: null,
};

const { accountUpdate, accountClose } = vi.hoisted(() => ({ accountUpdate: vi.fn(), accountClose: vi.fn() }));

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      accountUpdate,
      accountClose,
      accountNumberMasked: () => Promise.resolve(""),
      accountDefaults: vi.fn((name: string, t: string) => ok({ ...brokerage, name, account_type: t, investment: t === "checking" ? null : brokerage.investment })),
    },
  };
});

import AccountModal from "./AccountModal.svelte";
import { dialogState } from "../state/dialogs.svelte";
import { listsState } from "../state/lists.svelte";

const checking = {
  ...brokerage, id: 7, name: "Checking", account_type: "checking", group: "banking", investment: null,
  status: "open", closed_date: null, created_at: "2026-01-01T00:00:00Z",
} as never;

beforeEach(() => {
  cleanup();
  listsState.today = "2026-06-30";
  listsState.accounts = [];
  dialogState.history = null;
});

describe("AccountModal", () => {
  it("has no icon bar checkbox (ACCT-100)", () => {
    render(AccountModal, { account: checking });
    expect(screen.getByLabelText(/Show in account list/)).toBeTruthy();
    expect(screen.queryByLabelText(/icon bar/)).toBeNull();
  });

  it("History… shows the account's audit history (AUD-020)", async () => {
    render(AccountModal, { account: checking });
    await fireEvent.click(screen.getByRole("button", { name: "History…" }));
    expect(dialogState.history).toEqual({ entity: "account", id: 7 });
  });

  it("an existing account switches between Checking and Savings only (ACCT-010)", async () => {
    accountUpdate.mockReset().mockReturnValue(Promise.resolve({ status: "error", error: { kind: "invalid", message: "stop here" } }));
    render(AccountModal, { account: { ...(checking as object), notes: "keep" } as never });
    const type = screen.getByLabelText(/^Type/) as HTMLSelectElement;
    expect(type.disabled).toBe(false);
    expect([...type.options].map((o) => o.value)).toEqual(["checking", "savings"]);
    await fireEvent.change(type, { target: { value: "savings" } });
    await fireEvent.submit(type.closest("form")!);
    await waitFor(() => expect(accountUpdate).toHaveBeenCalled());
    expect(accountUpdate.mock.calls[0]).toEqual([7, expect.objectContaining({ account_type: "savings", name: "Checking", group: "banking", notes: "keep" })]);
  });

  it("any other type stays locked", () => {
    render(AccountModal, { account: { ...(checking as object), account_type: "money_market" } as never });
    expect((screen.getByLabelText(/^Type/) as HTMLSelectElement).disabled).toBe(true);
  });

  it("a new investment account starts with the book's lot method (SET-040)", async () => {
    render(AccountModal, { account: null });
    const type = await screen.findByLabelText(/^Type/);
    await fireEvent.change(type, { target: { value: "brokerage" } });
    await waitFor(() => expect((screen.getByLabelText(/Default lot method/) as HTMLSelectElement).value).toBe("hifo"));
  });

  it("writes a short date out in full on leaving the field", async () => {
    render(AccountModal, { account: checking });
    const date = screen.getByLabelText(/Opening date/) as HTMLInputElement;
    await fireEvent.input(date, { target: { value: "3/5" } });
    await fireEvent.blur(date);
    expect(date.value).toBe("03/05/2026");
  });

  it("Close account saves the other changes first, then closes (FA-76)", async () => {
    const steps: string[] = [];
    accountUpdate.mockReset().mockImplementation(() => (steps.push("update"), ok(checking)));
    accountClose.mockReset().mockImplementation(() => (steps.push("close"), ok(checking)));
    const { unmount } = render(AccountModal, { account: checking });
    await fireEvent.input(screen.getByLabelText(/^Notes/), { target: { value: "moved to the credit union" } });
    await fireEvent.click(screen.getByRole("button", { name: "Close account" }));
    await waitFor(() => expect(steps).toEqual(["update", "close"]));
    expect(accountUpdate.mock.calls[0][1].notes).toBe("moved to the credit union");
    unmount();
    // Nothing changed: nothing to save.
    steps.length = 0;
    render(AccountModal, { account: checking });
    await fireEvent.click(screen.getByRole("button", { name: "Close account" }));
    await waitFor(() => expect(steps).toEqual(["close"]));
  });
});
