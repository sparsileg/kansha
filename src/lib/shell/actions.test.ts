import { beforeEach, describe, expect, it, vi } from "vitest";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });
const fail = (kind: string, message: string) => Promise.resolve({ status: "error" as const, error: { kind, message } });

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      undoStatus: vi.fn(),
      undoApply: vi.fn(),
      pricesDownload: vi.fn(),
      helpOpenGuide: vi.fn(),
      scheduleList: () => ok([]),
      scheduleDueList: () => ok([]),
      scheduleReviewList: () => ok([]),
      accountBar: () => ok({ balances: [], section_totals: [], net_worth: "0.00" }),
      securityList: () => ok([]),
    },
  };
});

import { commands } from "../api";
import { confirmState } from "../state/confirm.svelte";
import { statusState } from "../state/status.svelte";
import { downloadPrices, isCurrent, openGuide, runAction, undoLast } from "./actions";
import { windowState } from "../state/windows.svelte";
import { reportState } from "../state/reports.svelte";
import { searchState } from "../state/search.svelte";
import { viewState } from "../state/view.svelte";
import { helpPopup } from "../state/helpPopup.svelte";
import { bookState } from "../state/book.svelte";
import type { SavedReport } from "../types/bindings";

const c = vi.mocked(commands, true);

beforeEach(() => {
  vi.clearAllMocks();
  statusState.clear();
});

describe("Edit > Undo (UI-060)", () => {
  it("says when there is nothing to undo", async () => {
    c.undoStatus.mockImplementation(() => ok(null));
    await undoLast();
    expect(c.undoApply).not.toHaveBeenCalled();
    expect(statusState.message?.text).toBe("There is nothing to undo.");
  });

  it("undoes and names what it undid", async () => {
    c.undoStatus.mockImplementation(() => ok("Delete"));
    c.undoApply.mockImplementation(() => ok(12));
    await undoLast();
    expect(c.undoApply).toHaveBeenCalledWith(false);
    expect(statusState.message?.text).toBe("Undone: Delete.");
  });

  it("asks before undoing a change to a reconciled transaction", async () => {
    c.undoStatus.mockImplementation(() => ok("Edit"));
    c.undoApply.mockImplementation((confirmed: boolean) =>
      confirmed ? ok(12) : (fail("confirmation_required", "Undoing this changes a reconciled transaction. Undo anyway?") as never),
    );
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(true);
    await undoLast();
    expect(ask).toHaveBeenCalled();
    expect(c.undoApply).toHaveBeenLastCalledWith(true);
    ask.mockRestore();
  });
});

describe("Download Prices (PRC-040)", () => {
  it("reports the prices stored and flashes the tickers that got none", async () => {
    c.pricesDownload.mockImplementation(() => ok({ stored: 3, failed: [{ ticker: "OLDX", reason: "No data found" }] }));
    await downloadPrices("2026-06-12");
    expect(c.pricesDownload).toHaveBeenLastCalledWith("2026-06-12");
    expect(statusState.message).toEqual({ text: "Downloaded 3 prices. No price for OLDX (No data found).", kind: "alert" });
  });

  it("says why when download is off", async () => {
    c.pricesDownload.mockImplementation(() => fail("invalid", "price download is off; turn it on in Settings") as never);
    await downloadPrices("2026-06-12");
    expect(statusState.message?.text).toMatch(/turn it on in Settings/);
    expect(statusState.message?.kind).toBe("alert");
  });
});

describe("Tools > Investments", () => {
  it("opens the investments view, as the nav bar button does", () => {
    runAction("tools.investments");
    expect(windowState.shownKind).toBe("investments");
    expect(isCurrent("tools.investments")).toBe(true);
    expect(isCurrent("view.investments")).toBe(true);
  });
});

describe("Tools > Insights (INS-010)", () => {
  it("opens the Insights view at its first tab, as the nav bar's Insights does", () => {
    viewState.reset();
    viewState.navigate("manage", { tab: "tags" });
    runAction("tools.insights");
    expect(viewState.current).toBe("insights");
    expect(viewState.params).toEqual({});
    expect(isCurrent("tools.insights")).toBe(true);
  });
});

describe("Reports > Saved Reports (RPT-020)", () => {
  it("a saved report's menu item opens that report", async () => {
    const r = { id: 4, name: "Mine", folder: 1, settings: {} } as unknown as SavedReport;
    reportState.savedList = [r];
    const open = vi.spyOn(reportState, "openSaved").mockResolvedValue({} as never);
    runAction("saved:4");
    expect(open).toHaveBeenCalledWith(r);
    open.mockRestore();
  });
});

describe("F1 and Help for this screen: the help popup (#86)", () => {
  beforeEach(() => {
    helpPopup.close();
    document.body.innerHTML = "";
    viewState.reset();
    bookState.status = { open: true } as never;
  });

  it("F1 again closes it", () => {
    viewState.navigate("manage", { tab: "tags" });
    runAction("help.context");
    expect(helpPopup.isOpen).toBe(true);
    runAction("help.context");
    expect(helpPopup.isOpen).toBe(false);
    expect(viewState.current).toBe("manage");
  });

  it("opens at the section for where you are, the view unmoved", () => {
    viewState.navigate("manage", { tab: "tags" });
    runAction("help.context");
    expect(helpPopup.section).toBe("categories/tags");
    expect(helpPopup.overDialog).toBe(false);
    expect(viewState.current).toBe("manage");
  });

  it("over a dialog, the dialog's section, with no way out to the Guide view", () => {
    document.body.innerHTML =
      '<div role="dialog" aria-modal="true" data-help="register/find-and-replace"><input value="typed"></div>';
    runAction("help.context");
    expect(helpPopup.section).toBe("register/find-and-replace");
    expect(helpPopup.overDialog).toBe(true);
    expect(document.querySelector("input")?.value).toBe("typed");
  });

  it("the start screen's section with no book open", () => {
    bookState.status = { open: false } as never;
    runAction("help.context");
    expect(helpPopup.section).toBe("getting-started/opening-kansha-each-day");
    expect(helpPopup.overDialog).toBe(true);
  });

  it("nothing in the Guide view itself", () => {
    viewState.navigate("guide");
    runAction("help.context");
    expect(helpPopup.isOpen).toBe(false);
  });
});

describe("Help > User's Guide (UI-048)", () => {
  it("User's Guide opens the Guide view at the section for where you are (#87)", () => {
    viewState.reset();
    runAction("help.guide");
    expect(viewState.current).toBe("guide");
    expect(viewState.params.section).toBe("insights");
    viewState.navigate("manage", { tab: "tags" });
    runAction("help.guide");
    expect(viewState.params.section).toBe("categories/tags");
  });

  it("from Search, its own section (#86)", () => {
    viewState.reset();
    viewState.navigate("guide", { section: "register/splits" });
    searchState.open("x");
    runAction("help.guide");
    expect(viewState.current).toBe("guide");
    expect(viewState.params.section).toBe("register/search-every-account");
    expect(c.helpOpenGuide).not.toHaveBeenCalled();
  });

  it("User's Guide (PDF) opens the PDF", () => {
    c.helpOpenGuide.mockImplementation(() => ok(null));
    runAction("help.guide_pdf");
    expect(c.helpOpenGuide).toHaveBeenCalled();
  });

  it("opens the guide", async () => {
    c.helpOpenGuide.mockImplementation(() => ok(null));
    await openGuide();
    expect(c.helpOpenGuide).toHaveBeenCalled();
    expect(statusState.message).toBeNull();
  });

  it("says why the guide did not open", async () => {
    c.helpOpenGuide.mockImplementation(() => fail("internal", "no browser opened. It is at https://example.org/guide.pdf") as never);
    await openGuide();
    expect(statusState.message?.text).toBe("The User's Guide did not open: no browser opened. It is at https://example.org/guide.pdf");
    expect(statusState.message?.kind).toBe("alert");
  });
});
