import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import type { ImportOptions, ImportPreview, ImportResult } from "../../types/bindings";

const calls = vi.hoisted(() => ({ list: [] as string[], options: [] as unknown[], runs: [] as unknown[], batches: [] as unknown[], check: null as unknown, overlap: 0 }));

function preview(errors = 1): ImportPreview {
  return {
    file_name: "all.qif",
    date_order: "mdy",
    date_ambiguous: false,
    first_date: "2025-01-01",
    last_date: "2025-04-07",
    accounts: [
      {
        name: "Checking",
        qif_type: "Bank",
        investment: false,
        defined: true,
        records: 9,
        first_date: "2025-01-01",
        last_date: "2025-02-03",
        total: "1555.68",
        choice: { kind: "create", name: "Checking", account_type: "checking" },
        default_type: "checking",
        overlap: calls.overlap,
      },
      {
        name: "Old Account",
        qif_type: "Bank",
        investment: false,
        defined: true,
        records: 1,
        first_date: "2025-02-02",
        last_date: "2025-02-02",
        total: "50.00",
        choice: { kind: "create", name: "Old Account", account_type: "checking" },
        default_type: "checking",
        overlap: 0,
      },
    ],
    categories: [
      { name: "Food", listed: true, kind: "expense", used: 2, total: "184.32", choice: { kind: "create", path: "Food", category_kind: "expense" }, imported: true },
      { name: "Never Used", listed: true, kind: "expense", used: 0, total: "0.00", choice: { kind: "create", path: "Never Used", category_kind: "expense" }, imported: false },
    ],
    tags: [],
    securities: [
      { name: "Sold Fund", symbol: null, qif_type: "", used: 2, prices: 0, choice: { kind: "create", name: "Sold Fund", ticker: null, security_type: "other" }, imported: true },
    ],
    transactions: 22,
    transfers_matched: 5,
    new_payees: 7,
    prices: 2,
    memorized_skipped: 1,
    warnings: [{ line: null, account: "", message: "1 transfer(s) to accounts not imported" }],
    errors: Array.from({ length: errors }, () => ({ line: 210, account: "Brokerage", message: 'investment action "Foo" is not supported' })),
    imported_before: null,
  };
}

function result(committed: boolean): ImportResult {
  return {
    batch: committed ? 3 : null,
    committed,
    dry_run: !committed,
    transactions: 21,
    accounts_created: 4,
    categories_created: 5,
    tax_lines_set: 2,
    tax_codes_unmapped: 1,
    tags_created: 1,
    securities_created: 1,
    securities_hidden: 0,
    payees_created: 7,
    prices: 2,
    errors: [],
    accounts: [{ account: 1, qif_name: "Checking", expected: "1555.68", before: "0.00", after: "1500.00", differs: true }],
  };
}

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  return {
    ...real,
    commands: {
      pickImportFile: () => Promise.resolve("/q/all.qif"),
      importOpen: () => {
        calls.list.push("open");
        return ok(preview());
      },
      importPreview: (o: ImportOptions) => {
        calls.list.push("preview");
        calls.options.push(JSON.parse(JSON.stringify(o)));
        return ok(preview());
      },
      importRun: (o: ImportOptions, dryRun: boolean) => {
        calls.runs.push(JSON.parse(JSON.stringify(o)));
        calls.list.push(dryRun ? "test" : "import");
        return ok(result(!dryRun));
      },
      importCancel: () => {
        calls.list.push("cancel");
        return ok(null);
      },
      importBatches: () => ok(calls.batches),
      importRollbackCheck: (batch: number) => ok(calls.check ?? { batch, edited: 0, examples: [] }),
      importRollback: () => {
        calls.list.push("rollback");
        return ok({ batch: 7, transactions: 30947, removed: 1, kept: 0, restored: 2, entries: 0, matched: 0 });
      },
      accountList: () => ok([]),
      accountBar: () => ok({ balances: [], section_totals: [], net_worth: "0.00" }),
      categoryList: () => ok([]),
      tagList: () => ok([]),
      payeeList: () => ok([]),
      taxLineList: () => ok([]),
      insightList: () => ok([]),
      spendingCardList: () => ok([]),
      today: () => ok("2026-06-30"),
      securityList: () => ok([]),
      scheduleList: () => ok([]),
      scheduleDueList: () => ok([]),
      scheduleReviewList: () => ok([]),
    },
  };
});

import ImportModal from "./ImportModal.svelte";
import { confirmState } from "../../state/confirm.svelte";
import { registerState } from "../../state/register.svelte";

beforeEach(() => {
  cleanup();
  calls.list = [];
  calls.options = [];
  calls.runs = [];
  calls.batches = [];
  calls.check = null;
  calls.overlap = 0;
});

async function open() {
  render(ImportModal, { onclose: vi.fn() });
  await fireEvent.click(screen.getByRole("button", { name: "Choose QIF file…" }));
  await screen.findByText("all.qif");
}

describe("Import from Quicken (MIG-040 … MIG-100)", () => {
  it("previews accounts, totals, and problems; bad records block until left out", async () => {
    await open();
    expect(screen.getByText("1,555.68")).toBeTruthy();
    expect(screen.getByText(/22 \(5 transfers found on both sides/)).toBeTruthy();
    expect(screen.getByText(/"Foo" is not supported/)).toBeTruthy();
    // Import is offered only after a test import.
    expect(screen.queryByRole("button", { name: "Import" })).toBeNull();
    // Unused categories are hidden until asked for.
    expect(screen.queryByText("Never Used")).toBeNull();
    await fireEvent.click(screen.getByLabelText(/Show the 1 the imported transactions do not use/));
    expect(screen.getByText("Never Used")).toBeTruthy();

    await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
    const importButton = (await screen.findByRole("button", { name: "Import" })) as HTMLButtonElement;
    expect(screen.queryByRole("button", { name: "Test import" })).toBeNull();
    expect(importButton.disabled).toBe(true);
    await fireEvent.click(screen.getByLabelText("Import the rest and leave these out"));
    expect(importButton.disabled).toBe(false);
  });

  it("sends the mapping back for a new preview", async () => {
    await open();
    await fireEvent.change(screen.getByLabelText("Import Old Account as"), { target: { value: "skip" } });
    await vi.waitFor(() => expect(calls.list).toContain("preview"));
    const o = calls.options.at(-1) as ImportOptions;
    expect(o.accounts["Old Account"]).toEqual({ kind: "skip" });
  });

  it("Keep shown sends a new security's name, to keep it from being hidden when sold out", async () => {
    await open();
    await fireEvent.click(screen.getByLabelText("Keep Sold Fund shown"));
    await fireEvent.click(screen.getByLabelText("Import the rest and leave these out"));
    await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
    await vi.waitFor(() => expect(calls.list).toContain("test"));
    // The options the next preview sends carry the choice.
    await fireEvent.change(screen.getByLabelText("Import Old Account as"), { target: { value: "skip" } });
    await vi.waitFor(() => expect(calls.options.length).toBeGreaterThan(0));
    expect((calls.options.at(-1) as ImportOptions).show_securities).toEqual(["Sold Fund"]);
    await fireEvent.click(screen.getByLabelText("Keep Sold Fund shown"));
    await fireEvent.change(screen.getByLabelText("Import Old Account as"), { target: { value: "skip" } });
    await vi.waitFor(() => expect((calls.options.at(-1) as ImportOptions).show_securities).toEqual([]));
  });

    it("tests, then imports, and shows each account against the file", async () => {
    await open();
    await fireEvent.click(screen.getByLabelText("Import the rest and leave these out"));
    await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
    expect(await screen.findByText(/Test import: 21 transactions would be imported/)).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Import" }));
    expect(await screen.findByText(/Imported 21 transactions \(import #3\)/)).toBeTruthy();
    // A difference is a symbol and bold, never color alone.
    expect(screen.getByText("≠")).toBeTruthy();
    expect(screen.getByText("1,500.00").classList.contains("b")).toBe(true);
    expect(screen.getByText(/2 new categories their tax lines; 1 code has no Kansha tax line/)).toBeTruthy();
    expect(calls.list).toEqual(["open", "test", "import"]);
  });

  it("warns of rows that look like ones already in the account and asks once before importing (#117)", async () => {
    calls.overlap = 3;
    await open();
    expect(screen.getByText(/⚠ 3 of its transactions look like ones already in Checking/)).toBeTruthy();
    await fireEvent.click(screen.getByLabelText("Import the rest and leave these out"));
    await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Import" }));
    await vi.waitFor(() => expect(confirmState.message).toMatch(/3 in Checking.*twice/));
    confirmState.answer(false);
    await vi.waitFor(() => expect(confirmState.message).toBeNull());
    expect(calls.list).toEqual(["open", "test"]);
  });

  it("All imports offers Roll back only where Rust allows it, and shows the ten newest until Show all", async () => {
    calls.batches = Array.from({ length: 12 }, (_, i) => ({
      id: 12 - i, source_file: `f${12 - i}.qif`, format: "qif" as const, status: "committed" as const,
      created_at: "2026-12-01", committed_at: "2026-12-01", rolled_back_at: null, source_sha256: null, archive_path: null,
      txns: 1, in_review: 0, matched: 0, card: false, can_roll_back: i === 0,
      blocked_by: i === 1 ? { batch: 12, source_file: "f12.qif", committed_at: "2026-12-01T10:00:00Z", account: "Checking" } : null,
    }));
    render(ImportModal, { onclose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "All imports…" }));
    await screen.findByText("f12.qif");
    expect(screen.getAllByRole("button", { name: "Roll back…" })).toHaveLength(1);
    // An older import names the newer one in its way (#114).
    expect(screen.getByText(/Roll back f12\.qif \(.*\) first: it imported into Checking after this one\./)).toBeTruthy();
    expect(screen.queryByText("f2.qif")).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Show all 12 imports" }));
    expect(screen.getByText("f1.qif")).toBeTruthy();
  });

  it("rolling back a Vanguard or Fidelity import from All imports says which register entries got their old figures back (#101)", async () => {
    calls.batches = [
      { id: 7, source_file: "vanguard.csv", format: "csv", status: "committed", created_at: "2026-12-01", committed_at: "2026-12-01", rolled_back_at: null, source_sha256: null, archive_path: null, txns: 30947, in_review: 0, matched: 0, card: false, can_roll_back: true, blocked_by: null },
    ];
    render(ImportModal, { onclose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "All imports…" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Roll back…" }));
    await vi.waitFor(() => expect(confirmState.message).toMatch(/Its 30,947 transactions are deleted.*register entries it updated get their old figures back/));
    confirmState.answer(true);
    expect(await screen.findByText(/30,947 transactions deleted, 2 updated entries restored; 1 created records removed/)).toBeTruthy();
    expect(calls.list).toContain("rollback");
  });

  it("a rollback that loses changes made by hand lists them and says so on its button (#113)", async () => {
    calls.batches = [
      { id: 7, source_file: "march.qif", format: "qif", status: "committed", created_at: "2026-12-01", committed_at: "2026-12-01", rolled_back_at: null, source_sha256: null, archive_path: null, txns: 9, in_review: 0, matched: 0, card: false, can_roll_back: true, blocked_by: null },
    ];
    calls.check = { batch: 7, edited: 6, examples: Array.from({ length: 5 }, (_, i) => ({ txn: i + 1, date: "2026-03-0" + (i + 1), payee: i === 0 ? "" : "Shop", account: "Checking" })) };
    render(ImportModal, { onclose: vi.fn() });
    await fireEvent.click(screen.getByRole("button", { name: "All imports…" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Roll back…" }));
    await vi.waitFor(() => expect(confirmState.message).toMatch(/6 of them were changed by hand since.*\(no payee\), Checking.*and 1 more\./));
    expect(confirmState.choices).toEqual(["Roll back and lose the changes"]);
    confirmState.answer(false);
    await vi.waitFor(() => expect(confirmState.message).toBeNull());
    expect(calls.list).not.toContain("rollback");
  });

  it("starts each file with fresh answers, and reads the open register again (FA-43, FA-65)", async () => {
    const reload = vi.spyOn(registerState, "reload").mockResolvedValue();
    await open();
    await fireEvent.change(screen.getByLabelText("Import Old Account as"), { target: { value: "skip" } });
    await vi.waitFor(() => expect(calls.list).toContain("preview"));
    await fireEvent.click(screen.getByLabelText("Import the rest and leave these out"));
    await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
    await fireEvent.click(await screen.findByRole("button", { name: "Import" }));
    await screen.findByText(/Imported 21 transactions/);
    expect(reload).toHaveBeenCalled();
    reload.mockRestore();
    // The next file, in the same window.
    await fireEvent.click(await screen.findByRole("button", { name: "Choose QIF file…" }));
    await screen.findByText("all.qif");
    expect((screen.getByLabelText("Import the rest and leave these out") as HTMLInputElement).checked).toBe(false);
    await fireEvent.click(screen.getByLabelText("Import the rest and leave these out"));
    await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
    await vi.waitFor(() => expect(calls.runs.length).toBe(3));
    expect((calls.runs[0] as ImportOptions).accounts).toEqual({ "Old Account": { kind: "skip" } });
    expect((calls.runs[2] as ImportOptions).accounts).toEqual({});
  });
});
