import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";
import Dock from "../components/shell/Dock.svelte";
import { entryDrafts } from "../register/entrydrafts";
import { confirmState } from "./confirm.svelte";
import { viewState } from "./view.svelte";
import { windowState } from "./windows.svelte";

beforeEach(() => {
  cleanup();
  windowState.reset();
  entryDrafts.reset();
  viewState.reset();
});

describe("windows", () => {
  it("showing a window is a view; going elsewhere leaves it open", () => {
    viewState.navigate("settings");
    const id = windowState.add("test", () => "Net Worth");
    windowState.show(id);
    expect(windowState.shown).toBe(id);
    viewState.navigate("manage");
    expect(windowState.shown).toBeNull();
    expect(windowState.wins).toHaveLength(1);
    viewState.back();
    expect(windowState.shown).toBe(id);
  });

  it("minimize shows the view under the windows", () => {
    viewState.navigate("settings");
    const a = windowState.add("test", () => "A");
    const b = windowState.add("test", () => "B");
    windowState.show(a);
    windowState.show(b);
    windowState.minimize();
    expect(viewState.current).toBe("settings");
  });

  it("closing a detail window goes back to the one it was opened from", async () => {
    viewState.navigate("settings");
    const report = windowState.add("test", () => "Report");
    windowState.show(report);
    const detail = windowState.add("test", () => "Detail");
    windowState.setFrom(detail, report);
    windowState.show(detail);
    const deeper = windowState.add("test", () => "Deeper");
    windowState.setFrom(deeper, detail);
    windowState.show(deeper);
    // Closed from the dock while another shows: nothing moves.
    await windowState.close(detail);
    expect(windowState.shown).toBe(deeper);
    // Its opener is gone: on to that one's opener.
    await windowState.close(deeper);
    expect(windowState.shown).toBe(report);
    // Not opened from a window: the view under the windows.
    await windowState.close(report);
    expect(viewState.current).toBe("settings");
  });

  it("a detail window closes to its report after a visit elsewhere; reopened ones too", async () => {
    windowState.register("again", { reopen: () => windowState.add("again", () => "Again") });
    const report = windowState.add("again", () => "Report");
    windowState.show(report);
    const detail = windowState.add("again", () => "Detail");
    windowState.setFrom(detail, report);
    windowState.show(detail);
    viewState.navigate("account", { account: 1 });
    windowState.show(detail);
    await windowState.close(detail);
    expect(windowState.shown).toBe(report);
    await windowState.close(report);
    const report2 = windowState.revive(report)!;
    const detail2 = windowState.revive(detail)!;
    windowState.show(detail2);
    await windowState.close(detail2);
    expect(windowState.shown).toBe(report2);
  });

  it("minimizing a detail window goes back to its report only when just come from there", () => {
    const report = windowState.add("test", () => "Report");
    const detail = windowState.add("test", () => "Detail");
    windowState.setFrom(detail, report);
    windowState.show(report);
    windowState.show(detail);
    windowState.minimize();
    expect(windowState.shown).toBe(report);
    expect(windowState.wins).toHaveLength(2);
    // Looked at from an account: back to the account.
    viewState.navigate("account", { account: 1 });
    windowState.show(detail);
    windowState.minimize();
    expect(viewState.current).toBe("account");
  });

  it("closing keeps the window in history; revive reopens it under a new number", async () => {
    windowState.register("kept", { keep: () => "memo", reopen: (k) => windowState.add("kept", () => `B ${k}`) });
    viewState.navigate("settings");
    const a = windowState.add("kept", () => "A");
    windowState.show(a);
    expect(await windowState.close(a)).toBe(true);
    expect(viewState.current).toBe("settings");
    expect(viewState.entries.map((e) => e.view)).toEqual(["insights", "settings", "window", "settings"]);
    expect(windowState.nameOf(a)).toBe("A");
    const b = windowState.revive(a)!;
    expect(b).not.toBe(a);
    expect(windowState.get(b)?.label()).toBe("B memo");
    expect(viewState.entries[2].params.window).toBe(b);
    expect(windowState.canRevive(a)).toBe(false);
  });

  it("a kind's hook can keep a window open", async () => {
    const closed = vi.fn();
    windowState.register("stubborn", { beforeClose: () => Promise.resolve(false), closed });
    const a = windowState.add("stubborn", () => "A");
    expect(await windowState.close(a)).toBe(false);
    expect(windowState.wins).toHaveLength(1);
    windowState.register("stubborn", { closed });
    await windowState.close(a);
    expect(closed).toHaveBeenCalledWith(a);
  });

  it("a panel has one window; opening it again shows that one", () => {
    const a = windowState.openSingle("calendar", "Calendar");
    viewState.navigate("settings");
    const b = windowState.openSingle("calendar", "Calendar");
    expect(b).toBe(a);
    expect(windowState.wins).toHaveLength(1);
    expect(windowState.shownKind).toBe("calendar");
  });

  it("before quitting, every kind is asked and nothing closes", async () => {
    const asked: number[] = [];
    windowState.register("careful", { beforeClose: (id) => (asked.push(id), Promise.resolve(id !== b)) });
    const a = windowState.add("careful", () => "A");
    const b = windowState.add("careful", () => "B");
    const c = windowState.add("careful", () => "C");
    expect(await windowState.mayQuit()).toBe(false);
    expect(asked).toEqual([a, b]); // stops at the first refusal
    expect(windowState.wins).toHaveLength(3);
    windowState.register("careful", { beforeClose: () => Promise.resolve(true) });
    expect(await windowState.mayQuit()).toBe(true);
    expect(windowState.wins.map((w) => w.id)).toEqual([a, b, c]);
  });

  it("leaving asks about typing not saved (REG-030)", async () => {
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValue(false);
    expect(await windowState.mayQuit()).toBe(true);
    expect(ask).not.toHaveBeenCalled();
    const off = entryDrafts.watch(() => "a schedule");
    expect(await windowState.mayQuit()).toBe(false);
    expect(ask).toHaveBeenCalledWith("Not saved yet: a schedule. Leave without saving?", true);
    ask.mockResolvedValue(true);
    expect(await windowState.mayQuit()).toBe(true);
    off();
    ask.mockClear();
    expect(await windowState.mayQuit()).toBe(true);
    expect(ask).not.toHaveBeenCalled();
    ask.mockRestore();
  });

  it("repeated names are numbered", () => {
    const a = windowState.add("test", () => "Net Worth");
    const b = windowState.add("test", () => "Net Worth");
    const c = windowState.add("test", () => "Tax Summary");
    const labels = windowState.labels();
    expect([labels.get(a), labels.get(b), labels.get(c)]).toEqual(["Net Worth", "Net Worth (2)", "Tax Summary"]);
  });
});

describe("Dock", () => {
  it("lists windows by name; a click shows, a second minimizes, × closes", async () => {
    viewState.navigate("settings");
    windowState.add("test", () => "Net Worth");
    windowState.add("test", () => "Tax Summary");
    render(Dock);
    const tax = screen.getByRole("button", { name: "Tax Summary" });
    await fireEvent.click(tax);
    expect(tax.getAttribute("aria-current")).toBe("page");
    await fireEvent.click(tax);
    expect(viewState.current).toBe("settings");
    await fireEvent.click(screen.getByRole("button", { name: "Close Net Worth" }));
    expect(screen.queryByRole("button", { name: "Net Worth" })).toBeNull();
  });

  it("is hidden with no windows", () => {
    render(Dock);
    expect(screen.queryByRole("navigation", { name: "Open windows" })).toBeNull();
  });
});
