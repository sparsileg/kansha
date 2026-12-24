import { describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/svelte";
import { SvelteSet } from "svelte/reactivity";
import { beforeEach } from "vitest";
import ReportTable from "./ReportTable.svelte";
import type { Report } from "../../types/bindings";

// A long report draws only the lines in view; Save PDF draws them all;
// a compact report does not measure again on collapse or expand.

const detail = (i: number, cells: string[]) => ({
  kind: "detail" as const,
  label: "",
  cells,
  drill: { kind: "txn" as const, account: 1, txn: i, date: "2025-04-01" },
  children: [],
});

const big = (n: number, compact: boolean): Report =>
  ({
    kind: compact ? "tax_schedule" : "itemized_categories",
    title: "Big",
    note: "",
    from: "2025-01-01",
    to: "2025-12-31",
    as_of: false,
    cents: true,
    columns: [
      { id: "date", label: "Date", kind: "date", from: null, to: null },
      { id: "description", label: "Description", kind: "text", from: null, to: null },
      { id: "amount", label: "Amount", kind: "money", from: null, to: null },
    ],
    rows: [
      {
        kind: "section",
        label: "Food",
        cells: ["", "", "-100.00"],
        drill: null,
        children: Array.from({ length: n }, (_, i) => detail(i, ["2025-04-01", `Payee ${i}`, "-1.00"])),
      },
    ],
    chart: null,
    totals_on_heading: compact,
    compact,
  }) as unknown as Report;

function collapsible() {
  const closed = new SvelteSet<string>();
  return { isCollapsed: (p: string) => closed.has(p), toggle: (p: string) => (closed.has(p) ? closed.delete(p) : closed.add(p)) };
}

beforeEach(() => cleanup());

describe("ReportTable", () => {
  it("draws only a window of a long report, and every line for Save PDF", async () => {
    // Just over the 500 lines where windowing starts: drawing them all is slow here.
    const r = render(ReportTable, { report: big(600, false), inst: collapsible(), ondrill: vi.fn() });
    const drawn = () => document.querySelectorAll("tbody tr[data-i]").length;
    await waitFor(() => expect(drawn()).toBeGreaterThan(0));
    expect(drawn()).toBeLessThan(300);
    // The rest is stood for by a spacer row.
    expect(document.querySelectorAll("tbody tr.gap")).toHaveLength(1);
    await r.component.preparePrint();
    expect(drawn()).toBe(602);
    expect(document.querySelectorAll("tbody tr.gap")).toHaveLength(0);
    r.component.endPrint();
    await waitFor(() => expect(drawn()).toBeLessThan(300));
  });

  it("settles when same-look lines differ in height (wrapped text)", async () => {
    // Detail lines alternate 20 and 36 px. Measuring must not loop; a
    // loop froze the app on a flat Itemized list (RPT-200). Past the
    // limit the mock reports 0 px, which ends any loop so the test fails
    // instead of hanging.
    let measures = 0;
    const real = HTMLElement.prototype.getBoundingClientRect;
    const spy = vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
      const i = this.dataset?.i;
      if (this.tagName !== "TR" || i === undefined) return real.call(this);
      measures++;
      const h = measures > 20000 ? 0 : Number(i) % 2 ? 36 : 20;
      return { x: 0, y: 0, top: 0, left: 0, right: 0, bottom: h, width: 0, height: h, toJSON: () => ({}) } as DOMRect;
    });
    try {
      render(ReportTable, { report: big(1500, false), inst: collapsible(), ondrill: vi.fn() });
      await waitFor(() => expect(document.querySelectorAll("tbody tr[data-i]").length).toBeGreaterThan(0));
      await new Promise((r) => setTimeout(r, 50));
      const settled = measures;
      await new Promise((r) => setTimeout(r, 50));
      expect(measures).toBe(settled);
      expect(measures).toBeLessThan(20000);
    } finally {
      spy.mockRestore();
    }
  });

  it("draws a short report whole", async () => {
    render(ReportTable, { report: big(10, false), inst: collapsible(), ondrill: vi.fn() });
    await waitFor(() => expect(document.querySelectorAll("tbody tr[data-i]")).toHaveLength(12));
    expect(document.querySelector("tbody tr.gap")).toBeNull();
  });

  it.each([false, true])("a click on a group's name toggles it; its figure opens (compact: %s)", async (compact) => {
    const report = big(3, compact);
    report.rows[0].drill = { kind: "category", category: 1 } as never;
    const ondrill = vi.fn();
    render(ReportTable, { report: { ...report, totals_on_heading: true }, inst: collapsible(), ondrill });
    const rows = () => document.querySelectorAll("tbody tr");
    await waitFor(() => expect(rows()).toHaveLength(4));
    const line = () => document.querySelector("tr.heading")!;
    await fireEvent.click(line().querySelector(".tog")!);
    expect(rows()).toHaveLength(1);
    // Still marked as a group while closed: it is drawn bold, and its
    // arrow prints; an open group's does not.
    const arrow = () => line().querySelector(".arrow")!;
    expect(arrow().textContent).toBe("▸");
    expect(arrow().classList.contains("no-print")).toBe(false);
    await fireEvent.click(line().querySelector(".tog")!);
    expect(rows()).toHaveLength(4);
    expect(arrow().textContent).toBe("▾");
    expect(arrow().classList.contains("no-print")).toBe(true);
    // The rest of the name column toggles; a compact report has none.
    await fireEvent.click(line().querySelector("td.label")!);
    expect(rows()).toHaveLength(compact ? 4 : 1);
    if (!compact) await fireEvent.click(line().querySelector("td.label")!);
    await fireEvent.click(line().querySelector("td.num")!);
    expect(rows()).toHaveLength(4);
    expect(ondrill).not.toHaveBeenCalled();
    await fireEvent.click(line().querySelector("button.fig")!);
    expect(ondrill).toHaveBeenCalledTimes(1);
    expect(rows()).toHaveLength(4);
    // The keyboard toggles from the name.
    const name = () => line().querySelector("[role=button]")!;
    expect(name().getAttribute("aria-expanded")).toBe("true");
    await fireEvent.keyDown(name(), { key: "Enter" });
    expect(rows()).toHaveLength(1);
    expect(name().getAttribute("aria-expanded")).toBe("false");
    await fireEvent.keyDown(name(), { key: " " });
    expect(rows()).toHaveLength(4);
  });

  it("a table with a name column keeps the room of a closed group's rows", async () => {
    // jsdom has no layout: check the texts that hold the widths.
    render(ReportTable, { report: big(12, false), inst: collapsible(), ondrill: vi.fn() });
    const held = () => [...document.querySelectorAll<HTMLElement>("tfoot.sizer td")].map((td) => [...td.children].map((d) => (d as HTMLElement).dataset.text));
    const before = held();
    expect(before[0].join("\n")).toContain("Food");
    expect(before[2].join("\n")).toContain("Payee 11");
    expect(before[3].join("\n")).toContain("-100.00");
    await fireEvent.click(document.querySelector("tr.heading .tog")!);
    expect(document.querySelectorAll("tbody tr")).toHaveLength(1);
    expect(held()).toEqual(before);
    // Not in the page as text: nothing to find, copy, or read aloud.
    expect(document.querySelector("tfoot.sizer")!.textContent!.trim()).toBe("");
  });

  it("a compact report keeps its widths when a group collapses or expands", async () => {
    render(ReportTable, { report: big(20, true), inst: collapsible(), ondrill: vi.fn() });
    const table = () => document.querySelector("table.report.compact")!;
    await waitFor(() => expect(table().classList.contains("measuring")).toBe(false));
    await fireEvent.click(document.querySelector("tr.heading .tog")!);
    expect(table().classList.contains("measuring")).toBe(false);
    expect(document.querySelectorAll("tbody tr")).toHaveLength(1);
    await fireEvent.click(document.querySelector("tr.heading .tog")!);
    expect(table().classList.contains("measuring")).toBe(false);
    expect(document.querySelectorAll("tbody tr")).toHaveLength(21);
  });

  it("a long compact report measures only its widest lines, then windows", async () => {
    render(ReportTable, { report: big(1500, true), inst: collapsible(), ondrill: vi.fn() });
    const table = () => document.querySelector("table.report.compact")!;
    await waitFor(() => expect(table().classList.contains("measuring")).toBe(false));
    expect(document.querySelectorAll("tbody tr[data-i]").length).toBeLessThan(300);
  });
});
