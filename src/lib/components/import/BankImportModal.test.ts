import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { BankOptions, BankPreview } from "../../types/bindings";

const calls = vi.hoisted(() => ({ list: [] as string[], options: [] as BankOptions[] }));

const KEY = "12345678|XXXX5652";
const TYPED = { txn: 31, date: "2026-11-01", payee: "City Parking", check_num: "", amount: "-5.00", split: false, reconciled: false };
// Same day, a slip in the amount (#107).
const NEAR = { txn: 32, date: "2026-11-02", payee: "Parking Garage", check_num: "", amount: "-5.50", split: false, reconciled: false };
const MISSING = { txn: 40, date: "2026-11-10", payee: "Gas Station", check_num: "", amount: "-30.00", split: false, reconciled: false };

// One credit line statement: no card account ends in 5652 until one is chosen.
function preview(o?: BankOptions): BankPreview {
  const account = o?.accounts[KEY] ?? null;
  const f1 = o?.rows?.[KEY]?.["F1"];
  const update = typeof f1 === "object" && "update" in f1;
  return {
    file_name: "Card.OFX",
    statements: [
      {
        key: KEY,
        last4: "5652",
        acct_type: "CREDITLINE",
        card: true,
        account,
        found: account === null ? "none" : "chosen",
        rows: 25,
        new: o?.rows?.[KEY]?.["F1"] === "review" ? 24 : 23,
        matched: o?.rows?.[KEY]?.["F1"] === "review" ? 0 : 1,
        near: 0,
        several: 0,
        in_review: 0,
        seen: 1,
        first_date: "2026-11-01",
        last_date: "2026-11-30",
        balance: "-512.40",
        balance_date: "2026-11-30",
        lines:
          account === null
            ? []
            : [
                {
                  fitid: "F1",
                  date: "2026-11-02",
                  name: "PARKING",
                  check_num: "",
                  amount: "-5.00",
                  fate: o?.rows?.[KEY]?.["F1"] === "review" ? "review" : "matched",
                  txn: o?.rows?.[KEY]?.["F1"] === "review" ? null : update ? NEAR : TYPED,
                  candidates: [TYPED],
                  several: false,
                  near: [NEAR],
                  chosen: o?.rows?.[KEY]?.["F1"] !== undefined,
                  update,
                  in_review_before: false,
                  deleted: false,
                },
                {
                  // Approved before, its transaction since deleted (#116).
                  fitid: "F9",
                  date: "2026-11-03",
                  name: "BOOKSTORE",
                  check_num: "",
                  amount: "-12.00",
                  fate: o?.rows?.[KEY]?.["F9"] === "review" ? "review" : "deleted",
                  txn: null,
                  candidates: [],
                  several: false,
                  near: [],
                  chosen: o?.rows?.[KEY]?.["F9"] !== undefined,
                  update: false,
                  in_review_before: false,
                  deleted: true,
                },
              ],
        repeats: account === null ? [] : [{ date: "2026-11-05", payee: "BAKERY", amount: "-8.00" }],
        unmatched: account === null ? [] : [MISSING],
      },
    ],
    accounts: [
      { id: 3, name: "Everyday Checking", last4: "7788", card: false },
      { id: 4, name: "Double Cash", last4: "1234", card: true },
      { id: 5, name: "Sapphire", last4: "5063", card: true },
    ],
    new: o?.rows?.[KEY]?.["F1"] === "review" ? 24 : 23,
    matched: o?.rows?.[KEY]?.["F1"] === "review" ? 0 : 1,
    near: 0,
    in_review: 0,
    seen: 1,
    repeats: account === null ? 0 : 1,
    days: o?.days ?? 10,
    problems: [],
    imported_before: null,
    ready: account !== null,
  };
}

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  return {
    ...real,
    commands: {
      pickBankFile: () => Promise.resolve("/d/Card.OFX"),
      bankOpen: () => {
        calls.list.push("open");
        return ok(preview());
      },
      bankPreview: (o: BankOptions) => {
        calls.list.push("preview");
        return ok(preview(o));
      },
      bankRun: (o: BankOptions) => {
        calls.list.push("import");
        calls.options.push(JSON.parse(JSON.stringify(o)) as BankOptions);
        const f1 = o.rows?.[KEY]?.["F1"];
        const update = typeof f1 === "object" && "update" in f1;
        return ok({
          batch: 9,
          added: update ? 23 : 24,
          matched: update ? 1 : 0,
          updated: update ? 1 : 0,
          in_review: 0,
          skipped: 1,
          removed: 1,
          restored: 0,
          reconcile: [{ account: 5, statement_date: "2026-11-30", statement_balance: "512.40", in_review: update ? 23 : 24 }],
        });
      },
      bankCancel: () => ok(null),
      entriesCount: () => ok(24),
      importBatches: () => ok([]),
    },
  };
});

vi.mock("../../shell/nav", async (orig) => {
  const real = await orig<typeof import("../../shell/nav")>();
  return { ...real, openReconcile: vi.fn(() => Promise.resolve()) };
});

import BankImportModal from "./BankImportModal.svelte";
import { openReconcile } from "../../shell/nav";
import { reconcileState } from "../../state/reconcile.svelte";
import { windowState } from "../../state/windows.svelte";
import { entriesState } from "../../state/entries.svelte";
import { listsState } from "../../state/lists.svelte";
import { registerState } from "../../state/register.svelte";

beforeEach(() => {
  cleanup();
  calls.list = [];
  calls.options = [];
  windowState.reset();
  reconcileState.offer = null;
  vi.mocked(openReconcile).mockClear();
});

describe("Import a card download (MIG-207)", () => {
  it("waits for a card account to be chosen, then adds the new rows to Review entries", async () => {
    const onclose = vi.fn();
    render(BankImportModal, { onclose });
    expect(screen.getByText(/Importing bank downloads is experimental/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
    await screen.findByText("Card.OFX");
    expect(screen.getByText(/No account ends the same/)).toBeTruthy();
    // Said on the first page only: a card download is not the experimental kind.
    expect(screen.queryByText(/experimental/)).toBeNull();
    const add = () => screen.getByRole("button", { name: /^Import:/ }) as HTMLButtonElement;
    expect(add().disabled).toBe(true);

    const pick = screen.getByLabelText("Import account ending 5652 into") as HTMLSelectElement;
    // A card's statement goes to a card (#131).
    expect(Array.from(pick.options).map((x) => x.value)).toEqual(["", "4", "5"]);
    await fireEvent.change(pick, { target: { value: "5" } });
    await vi.waitFor(() => expect(add().disabled).toBe(false));
    expect(add().textContent).toMatch(/1 matched, 23 to Review entries/);

    // The row matched an entry typed by hand (#107); send it to review instead.
    const fate = screen.getByLabelText(/What happens to PARKING/) as HTMLSelectElement;
    expect(fate.value).toBe("t:31");
    expect(fate.closest("tr")?.classList.contains("review")).toBe(false);
    await fireEvent.change(fate, { target: { value: "review" } });
    await vi.waitFor(() => expect(add().textContent).toMatch(/0 matched, 24 to Review entries/));
    // Shaded as going to review.
    expect(screen.getByLabelText(/What happens to PARKING/).closest("tr")?.classList.contains("review")).toBe(true);

    // The match window: checked again at once, sent with the import.
    const days = screen.getByLabelText(/Match entries up to/) as HTMLInputElement;
    expect(days.value).toBe("10");
    await fireEvent.change(days, { target: { value: "6" } });
    await vi.waitFor(() => expect(calls.list.length).toBe(4));
    await fireEvent.change(days, { target: { value: "45" } });
    expect(days.value).toBe("6");
    await fireEvent.click(add());

    expect(await screen.findByText(/24 rows added to Review entries; 1 decided before, skipped/)).toBeTruthy();
    expect(calls.list).toEqual(["open", "preview", "preview", "preview", "import"]);
    expect(calls.options[0].accounts[KEY]).toBe(5);
    expect(calls.options[0].days).toBe(6);
    expect(calls.options[0].rows?.[KEY]?.["F1"]).toBe("review");
    await vi.waitFor(() => expect(entriesState.count).toBe(24));

    await fireEvent.click(screen.getByRole("button", { name: "Open Review entries" }));
    expect(entriesState.isOpen).toBe(true);
    expect(onclose).toHaveBeenCalled();
  });

  it("changes a near match to the bank's amount, lists entries with no row, and offers Reconcile (#107)", async () => {
    const onclose = vi.fn();
    render(BankImportModal, { onclose });
    await fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
    await screen.findByText("Card.OFX");
    await fireEvent.change(screen.getByLabelText("Import account ending 5652 into"), { target: { value: "5" } });

    // Entries the download does not have: not posted yet, or mistyped.
    const missing = await screen.findByRole("table", { name: /Entries not in the download/ });
    expect(missing.textContent).toMatch(/Gas Station/);

    const fate = screen.getByLabelText(/What happens to PARKING/) as HTMLSelectElement;
    const change = Array.from(fate.options).find((x) => x.value === "u:32");
    expect(change?.textContent).toMatch(/change it to/);
    await fireEvent.change(fate, { target: { value: "u:32" } });
    await vi.waitFor(() => expect((screen.getByLabelText(/What happens to PARKING/) as HTMLSelectElement).value).toBe("u:32"));
    expect(screen.getByText(/amount changes to the bank's/)).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: /^Import:/ }));
    expect(await screen.findByText(/1 entries changed to the bank's amount/)).toBeTruthy();
    expect(calls.options[0].rows?.[KEY]?.["F1"]).toEqual({ update: 32 });

    // Rows still in review keep the difference from zero (#108).
    expect(screen.getByText(/23 of its rows wait in Review entries/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Reconcile Sapphire…" }));
    expect(reconcileState.offer).toEqual({ account: 5, statement_date: "2026-11-30", statement_balance: "512.40", in_review: 23 });
    expect(openReconcile).toHaveBeenCalledWith(5);
    expect(onclose).toHaveBeenCalled();
  });

  it("a row imported before, since deleted, is skipped unless added again (#116)", async () => {
    render(BankImportModal, { onclose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
    await screen.findByText("Card.OFX");
    await fireEvent.change(screen.getByLabelText("Import account ending 5652 into"), { target: { value: "5" } });
    const fate = (await screen.findByLabelText(/What happens to BOOKSTORE/)) as HTMLSelectElement;
    expect(fate.value).toBe("skip");
    expect(screen.getByText("Imported before, since deleted")).toBeTruthy();
    expect(Array.from(fate.options).map((x) => x.textContent)).toEqual(["Skip", "Add to Review entries again"]);
    await fireEvent.change(fate, { target: { value: "review" } });
    await vi.waitFor(() => expect((screen.getByLabelText(/What happens to BOOKSTORE/) as HTMLSelectElement).value).toBe("review"));
    await fireEvent.change(screen.getByLabelText(/What happens to BOOKSTORE/), { target: { value: "skip" } });
    await vi.waitFor(() => expect((screen.getByLabelText(/What happens to BOOKSTORE/) as HTMLSelectElement).value).toBe("skip"));
    await fireEvent.click(screen.getByRole("button", { name: /^Import:/ }));
    await vi.waitFor(() => expect(calls.options.length).toBe(1));
    expect(calls.options[0].rows?.[KEY]?.["F9"]).toBeUndefined();
  });

  it("lists entries in review that repeat a row, and says they were removed (#118)", async () => {
    render(BankImportModal, { onclose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
    await screen.findByText("Card.OFX");
    await fireEvent.change(screen.getByLabelText("Import account ending 5652 into"), { target: { value: "5" } });
    const list = await screen.findByRole("table", { name: /Repeats in Review entries/ });
    expect(list.textContent).toContain("BAKERY");
    await fireEvent.click(screen.getByRole("button", { name: /^Import:.*1 repeats removed$/ }));
    await screen.findByText(/1 repeats removed from Review entries/);
  });

  it("reads everything again after an import: a match may have changed an amount (FA-65)", async () => {
    const register = vi.spyOn(registerState, "reload").mockResolvedValue();
    const lists = vi.spyOn(listsState, "loadAll").mockResolvedValue();
    render(BankImportModal, { onclose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "Choose file…" }));
    await screen.findByText("Card.OFX");
    await fireEvent.change(screen.getByLabelText("Import account ending 5652 into"), { target: { value: "5" } });
    await vi.waitFor(() => expect((screen.getByRole("button", { name: /^Import:/ }) as HTMLButtonElement).disabled).toBe(false));
    await fireEvent.click(screen.getByRole("button", { name: /^Import:/ }));
    await vi.waitFor(() => expect(register).toHaveBeenCalled());
    expect(lists).toHaveBeenCalled();
    register.mockRestore();
    lists.mockRestore();
  });
});
