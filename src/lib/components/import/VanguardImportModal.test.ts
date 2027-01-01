import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import type { VanguardOptions, VgHoldingCheck, VgPreview, VgResult } from "../../types/bindings";

const calls = vi.hoisted(() => ({
  list: [] as string[],
  runs: [] as { options: VanguardOptions; dryRun: boolean }[],
  edit: null as ((p: VgPreview, o?: VanguardOptions) => void) | null,
}));

const A = "90001234";

function preview(o?: VanguardOptions): VgPreview {
  return {
    files: ["vg.csv"],
    first_date: "2026-12-01",
    last_date: "2026-12-18",
    accounts: [
      {
        number: A,
        choice: { kind: "existing", id: 1 },
        name: "Brokerage",
        rows: 1,
        first_date: "2026-12-18",
        last_date: "2026-12-18",
        start_date: "2026-12-13",
        default_start: "2026-12-13",
        mmf_cash: false,
        source: null,
        source_needed: false,
        roth: null,
        roth_needed: false,
        new: 1,
        duplicates: 0,
        near: 0,
        before_start: 0,
        left_out: 0,
      },
    ],
    securities: [],
    rows: [
      {
        id: 1,
        file: "vg.csv",
        lines: [5, 6],
        account: A,
        date: "2026-12-18",
        vanguard: "Dividend + Reinvestment",
        action: "Reinvest div",
        security: "VTI",
        quantity: "1050.5",
        price: "1250",
        commission: "0.00",
        amount: "250.00",
        status: "new",
        chosen: false,
        update: false,
        note: "",
        matched: null,
        source: null,
        share_out: null,
        price_from_list: false,
        choose_lots: false,
        check: false,
      },
      {
        id: 3,
        file: "vg.csv",
        lines: [7],
        account: A,
        date: "2026-12-07",
        vanguard: "Sell",
        action: "Sell",
        security: "VTI",
        quantity: "2",
        price: "250",
        commission: "2.16",
        amount: "497.84",
        status: "near",
        chosen: (o?.import_near ?? []).includes(3),
        update: (o?.update_near ?? []).includes(3),
        note: "near match in the register on 2026-12-07: amount 497.84 here, 500.00 in the register: the commission",
        matched: 9,
        source: null,
        share_out: null,
        price_from_list: false,
        choose_lots: false,
        check: false,
      },
    ],
    transactions: 1,
    duplicates: 0,
    near: 0,
    before_start: 0,
    late: 0,
    changed: 0,
    left_out: 0,
    warnings: [],
    errors: [],
    imported_before: null,
  };
}

function holding(security: string, file: string, book: string, more: Partial<VgHoldingCheck>): VgHoldingCheck {
  return {
    account: 1,
    number: A,
    security,
    file,
    book,
    differs: true,
    price: null,
    small: false,
    unposted: [],
    adjust_action: "",
    adjust_quantity: "0",
    adjusted: false,
    ...more,
  };
}

function result(o: VanguardOptions, dryRun: boolean): VgResult {
  const adjust = o.adjust ?? [];
  const chosen = (s: string) => adjust.some((x) => x.number === A && x.security === s);
  return {
    batch: dryRun ? null : 7,
    committed: !dryRun,
    dry_run: dryRun,
    transactions: 1,
    updated: (o.update_near ?? []).length,
    securities_created: 0,
    adjustments: adjust.length,
    errors: [],
    holdings: [
      // Rounding: under 0.01 share apart.
      holding("VTI", "10.004", "10", {
        price: "250",
        small: true,
        adjust_action: "Shares added",
        adjust_quantity: "0.004",
        adjusted: chosen("VTI"),
      }),
      // Two shares over: a missing sale, likely.
      holding("VXUS", "3", "5", {
        price: "60",
        adjust_action: "Shares removed",
        adjust_quantity: "2",
        adjusted: chosen("VXUS"),
      }),
      // The balance is from before the newest reinvestment.
      holding("VTSAX", "321.681", "322.68", {
        price: "174.84",
        unposted: [{ date: "2026-12-22", action: "Reinvest div" }],
        adjust_action: "Shares removed",
        adjust_quantity: "0.999",
        adjusted: chosen("VTSAX"),
      }),
      // No security in the book.
      holding("NEWF", "1", "0", { price: "20" }),
      holding("BND", "4", "4", { differs: false }),
    ],
    cash: [{ account: 1, number: A, file: "7700.00", book: "7700.00", differs: false }],
    notes: [{ line: null, account: A, message: "holdings checked against vg2.csv, of 2026-12-18" }],
    lots_to_choose: [],
  };
}

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  return {
    ...real,
    commands: {
      pickVanguardFiles: () => Promise.resolve(["/d/vg.csv"]),
      vanguardOpen: () => {
        calls.list.push("open");
        const p = preview();
        calls.edit?.(p);
        return ok(p);
      },
      vanguardPreview: (o: VanguardOptions) => {
        calls.list.push("preview");
        const p = preview(o);
        calls.edit?.(p, o);
        return ok(p);
      },
      vanguardRun: (o: VanguardOptions, dryRun: boolean) => {
        calls.list.push(dryRun ? "test" : "import");
        const options = JSON.parse(JSON.stringify(o)) as VanguardOptions;
        calls.runs.push({ options, dryRun });
        return ok(result(options, dryRun));
      },
      vanguardCancel: () => ok(null),
      importBatches: () => ok([]),
      accountList: () => ok([]),
      accountBar: () => ok({ balances: [], section_totals: [], net_worth: "0.00" }),
      categoryList: () => ok([]),
      tagList: () => ok([]),
      payeeList: () => ok([]),
      taxLineList: () => ok([]),
      insightList: () => ok([]),
      spendingCardList: () => ok([]),
      today: () => ok("2026-12-20"),
      securityList: () => ok([]),
      scheduleList: () => ok([]),
      scheduleDueList: () => ok([]),
      scheduleReviewList: () => ok([]),
    },
  };
});

import VanguardImportModal from "./VanguardImportModal.svelte";
import { listsState } from "../../state/lists.svelte";

beforeEach(() => {
  cleanup();
  calls.list = [];
  calls.runs = [];
  calls.edit = null;
  // jsdom has no layout: the result is scrolled into view.
  Element.prototype.scrollIntoView = vi.fn();
});

async function open() {
  render(VanguardImportModal, { onclose: vi.fn() });
  await fireEvent.click(screen.getByRole("button", { name: "Choose files…" }));
  await screen.findByText("vg.csv");
}

async function test() {
  await fireEvent.click(screen.getByRole("button", { name: "Test import" }));
  return (await screen.findByRole("button", { name: "Import" })) as HTMLButtonElement;
}

const box = (label: string) => screen.getByLabelText(label) as HTMLInputElement;

describe("Import from Vanguard (MIG-205)", () => {
  it("says which Vanguard download to use before a file is chosen (MIG-208)", () => {
    render(VanguardImportModal, { onclose: vi.fn() });
    expect(screen.getByText(/use the QFX \(Quicken\) download\. If the dates include a Roth conversion, use the CSV instead/)).toBeTruthy();
  });

  it("offers Import only after a test import; a changed answer asks for a new test", async () => {
    await open();
    expect(screen.getByRole("button", { name: "Test import" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Import" })).toBeNull();

    const importButton = await test();
    expect(screen.queryByRole("button", { name: "Test import" })).toBeNull();
    expect(importButton.disabled).toBe(false);

    await fireEvent.change(screen.getByLabelText(`Import ${A} into`), { target: { value: "" } });
    await vi.waitFor(() => expect(calls.list).toContain("preview"));
    expect(await screen.findByRole("button", { name: "Test import" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Import" })).toBeNull();
  });

  it("ticks a rounding gap to adjust; a larger one waits and says why", async () => {
    await open();
    await test();
    // The test itself adjusted nothing: nothing was chosen yet.
    expect(calls.runs[0].options.adjust ?? []).toEqual([]);

    expect(box("Shares added 0.004 @ 250").checked).toBe(true);
    expect(box("Shares removed 2 @ 60").checked).toBe(false);
    expect(screen.getByText("Probably a missing transaction: look for it first.")).toBeTruthy();
    expect(box("Shares removed 0.999 @ 174.84").checked).toBe(false);
    expect(
      screen.getByText("The file's balance probably doesn't include Reinvest div 12/22/2026 yet: leave it unticked."),
    ).toBeTruthy();
    expect(screen.getByText("Cannot adjust: no such security in Kansha.")).toBeTruthy();
    // A difference is a symbol, never color alone; BND agrees.
    expect(screen.getAllByText("≠")).toHaveLength(4);
  });

  it("sends only the ticked holdings with Import, and marks them adjusted", async () => {
    await open();
    const importButton = await test();
    await fireEvent.click(box("Shares added 0.004 @ 250"));
    await fireEvent.click(box("Shares removed 2 @ 60"));
    // Ticking needs no new test.
    expect(screen.getByRole("button", { name: "Import" })).toBe(importButton);

    await fireEvent.click(importButton);
    await screen.findByText(/Imported 1 transactions, adjusted 1 holdings \(import #7\)/);
    const last = calls.runs.at(-1)!;
    expect(last.dryRun).toBe(false);
    expect(last.options.adjust).toEqual([{ number: A, security: "VXUS" }]);
    expect(screen.getAllByText("✓")).toHaveLength(1);
    expect(screen.getByText("Shares removed 2 @ 60")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Import" })).toBeNull();
  });

  it("keeps a box cleared by hand cleared after another test", async () => {
    await open();
    await test();
    await fireEvent.click(box("Shares added 0.004 @ 250"));
    // A new answer, a new test: the cleared box stays cleared.
    await fireEvent.change(screen.getByLabelText(`Import ${A} into`), { target: { value: "1" } });
    await vi.waitFor(() => expect(calls.list).toContain("preview"));
    await test();
    expect(calls.runs.at(-1)!.options.adjust).toEqual([]);
    expect(box("Shares added 0.004 @ 250").checked).toBe(false);
  });

  it("groups shares and prices in the rows", async () => {
    await open();
    screen.getByText("1,050.5");
    screen.getByText("1,250.00");
  });

  it("a near match can update the register entry to Vanguard's figures (#101)", async () => {
    await open();
    const near = screen.getByLabelText("Near match") as HTMLSelectElement;
    expect(near.value).toBe("leave");
    await fireEvent.change(near, { target: { value: "update" } });
    await vi.waitFor(() => expect((screen.getByLabelText("Near match") as HTMLSelectElement).value).toBe("update"));

    await fireEvent.click(await test());
    await screen.findByText(/Imported 1 transactions, updated 1 register entries, adjusted 1 holdings \(import #7\)/);
    const last = calls.runs.at(-1)!;
    expect(last.options.update_near).toEqual([3]);
    expect(last.options.import_near).toEqual([]);
  });

  it("says which file's holdings were checked (#173)", async () => {
    await open();
    await test();
    screen.getByText(`${A}: holdings checked against vg2.csv, of 12/18/2026`);
  });

  it("a row's money source names section 1's choice and follows it (#172)", async () => {
    listsState.accounts = [
      { id: 1, name: "Brokerage", status: "open", investment: {} },
      { id: 5, name: "Savings", status: "open", investment: null },
      { id: 6, name: "Checking", status: "open", investment: null },
    ] as never;
    listsState.categories = [
      { id: 7, name: "Gifts", kind: "income", hidden: false, parent: null },
      { id: 8, name: "Family", kind: "income", hidden: false, parent: 7 },
    ] as never;
    calls.edit = (p, o) => {
      const source = o?.sources[A] ?? { kind: "account", id: 5 };
      p.accounts[0]!.source = source;
      const cash = (id: number, date: string) => ({
        ...p.rows[0]!,
        id,
        date,
        action: "Cash out",
        source: o?.row_sources.find((x) => x.row === id)?.source ?? source,
      });
      p.rows.push(cash(11, "2026-12-14"), cash(12, "2026-12-15"));
    };
    await open();
    const row = (d: string) => screen.getByLabelText(`Money from / to on ${d}`) as HTMLSelectElement;
    const shown = (d: string) => row(d).selectedOptions[0]!.textContent;
    expect(shown("2026-12-14")).toBe("Savings (from section 1)");
    // One set by hand stays as it is; the other follows section 1.
    await fireEvent.change(row("2026-12-15"), { target: { value: "account:6" } });
    await waitFor(() => expect(shown("2026-12-15")).toBe("Checking"));
    expect(row("2026-12-15").options[0]!.textContent).toBe("Savings (from section 1)");
    await fireEvent.change(screen.getByLabelText(`Money from / to for ${A}`), { target: { value: "category:8" } });
    await waitFor(() => expect(shown("2026-12-14")).toBe(`${listsState.categoryPath(8)} (from section 1)`));
    expect(listsState.categoryPath(8)).toContain("Family");
    expect(shown("2026-12-15")).toBe("Checking");
  });

  it("lists a late row that is not in the register, without Show all rows (#125)", async () => {
    calls.edit = (p) => {
      const near = p.rows[1]!;
      p.rows.push(
        { ...near, id: 4, date: "2026-12-01", status: "before_start", check: true, note: "before the start date 2026-12-13; not in the register" },
        { ...near, id: 5, date: "2026-12-02", status: "before_start", note: "before the start date 2026-12-13" },
      );
      p.before_start = 2;
      p.late = 1;
    };
    await open();
    screen.getByText("⚠ Before start");
    screen.getByText("before the start date 2026-12-13; not in the register");
    expect(screen.queryByText("before the start date 2026-12-13")).toBeNull();
    screen.getByText(/2 before the start dates \(⚠ 1 not in the registers\)/);
  });
});
