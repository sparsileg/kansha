import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });
const invExportCsv = vi.fn((..._: unknown[]) => ok("/home/u/Downloads/Brokerage transactions 2026-06-30.csv"));
const transactionsExportCsv = vi.fn((..._: unknown[]) => ok("/home/u/Downloads/Kansha transactions 2026-06-30.csv"));
const reportRange = vi.fn((r: { preset: string; from: string | null; to: string | null }) =>
  ok(r.preset === "custom" ? { from: r.from, to: r.to ?? "2026-06-30" } : { from: "2026-01-01", to: "2026-06-30" }),
);

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      invExportCsv: (...a: unknown[]) => invExportCsv(...a),
      transactionsExportCsv: (...a: unknown[]) => transactionsExportCsv(...a),
      reportRange: (r: never) => reportRange(r),
    },
  };
});

import InvExportModal from "./InvExportModal.svelte";
import { listsState } from "../../state/lists.svelte";
import { registerState } from "../../state/register.svelte";
import { statusState } from "../../state/status.svelte";

const acct = (id: number, name: string, over: object = {}) =>
  ({ id, name, status: "open", group: "investments", sort_order: 0, show_in_list: true, investment: {}, ...over }) as never;

beforeEach(() => {
  cleanup();
  invExportCsv.mockClear();
  listsState.today = "2026-06-30";
  listsState.accounts = [
    acct(1, "Checking", { group: "banking", investment: null }),
    acct(5, "Old Fund", { status: "closed" }),
    acct(2, "Brokerage"),
    acct(3, "Roth IRA", { group: "retirement" }),
  ];
  registerState.accountId = null;
});

describe("File > Export > Investment Transactions (CSV)… (INV-080)", () => {
  const picker = () => screen.getByLabelText("Account") as HTMLSelectElement;

  it("lists the investment accounts, closed last, and exports the one chosen", async () => {
    render(InvExportModal, { onclose: () => {} });
    expect([...picker().options].map((o) => o.textContent)).toEqual(["Brokerage", "Roth IRA", "Old Fund (closed)"]);
    await fireEvent.change(picker(), { target: { value: picker().options[1].value } });
    await fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(invExportCsv).toHaveBeenCalledWith(3, expect.anything()));
  });

  it("starts on the register's account when it is an investment account", () => {
    registerState.accountId = 3;
    render(InvExportModal, { onclose: () => {} });
    expect(picker().selectedOptions[0].textContent).toBe("Roth IRA");
    cleanup();
    registerState.accountId = 1;
    render(InvExportModal, { onclose: () => {} });
    expect(picker().selectedOptions[0].textContent).toBe("Brokerage");
  });

  it("says so when there is no investment account", () => {
    listsState.accounts = [];
    render(InvExportModal, { onclose: () => {} });
    expect(screen.getByText("This book has no investment accounts.")).toBeTruthy();
    expect((screen.getByRole("button", { name: "Export" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("Year to date first; Export sends the range, says where, and closes", async () => {
    const show = vi.spyOn(statusState, "show");
    const onclose = vi.fn();
    render(InvExportModal, { onclose });
    expect((screen.getByLabelText("Date range") as HTMLSelectElement).value).toBe("year_to_date");
    await waitFor(() => expect(screen.getByText(/From 01\/01\/2026/)).toBeTruthy());
    await fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(invExportCsv).toHaveBeenCalledWith(2, { preset: "year_to_date", from: null, to: null });
    expect(show).toHaveBeenCalledWith(expect.stringMatching(/^Saved to .*Brokerage transactions/));
  });

  it("Custom dates start from the dates shown and are sent as chosen", async () => {
    render(InvExportModal, { onclose: () => {} });
    await waitFor(() => expect(screen.getByText(/From 01\/01\/2026/)).toBeTruthy());
    await fireEvent.change(screen.getByLabelText("Date range"), { target: { value: "custom" } });
    expect(screen.getByLabelText("From")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(invExportCsv).toHaveBeenCalledTimes(1));
    expect(invExportCsv.mock.calls[0][1]).toEqual({ preset: "custom", from: "2026-01-01", to: "2026-06-30" });
  });

  it("Cancel closes without writing", async () => {
    const onclose = vi.fn();
    render(InvExportModal, { onclose });
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onclose).toHaveBeenCalled();
    expect(invExportCsv).not.toHaveBeenCalled();
  });
});

describe("File > Export > All Transactions (CSV)… (RPT-055)", () => {
  it("All dates first, no account to choose, says the file is not encrypted, and exports", async () => {
    const show = vi.spyOn(statusState, "show");
    const onclose = vi.fn();
    listsState.accounts = [];
    render(InvExportModal, { onclose, all: true });
    expect(screen.getByRole("dialog", { name: "Export all transactions" })).toBeTruthy();
    expect(screen.queryByLabelText("Account")).toBeNull();
    expect(screen.getByText(/The file is not encrypted/)).toBeTruthy();
    expect((screen.getByLabelText("Date range") as HTMLSelectElement).value).toBe("all_dates");
    expect(await screen.findByText(/To\s+the last one, dated ahead or not/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Export" }));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(transactionsExportCsv).toHaveBeenCalledWith({ preset: "all_dates", from: null, to: null });
    expect(invExportCsv).not.toHaveBeenCalled();
    expect(show).toHaveBeenCalledWith(expect.stringMatching(/^Saved to .*Kansha transactions/));
  });
});
