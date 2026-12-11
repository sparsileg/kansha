import { beforeEach, describe, expect, it } from "vitest";
import { HELP_SECTIONS, helpSection } from "./context";
import { listsState } from "../state/lists.svelte";
import { viewState } from "../state/view.svelte";
import { windowState } from "../state/windows.svelte";

beforeEach(() => {
  viewState.reset();
  listsState.accounts = [
    { id: 1, name: "Checking", account_type: "checking", investment: false },
    { id: 2, name: "Brokerage", account_type: "brokerage", investment: true },
    { id: 3, name: "Mortgage", account_type: "loan", investment: false },
  ] as never;
});

describe("F1 knows where you are (#87)", () => {
  it("each register opens its chapter", () => {
    viewState.navigate("account", { account: 1 });
    expect(helpSection()).toBe("register");
    viewState.navigate("account", { account: 2 });
    expect(helpSection()).toBe("investments/the-investment-register");
    viewState.navigate("account", { account: 3 });
    expect(helpSection()).toBe("loans");
  });

  it("views, tabs, and windows", () => {
    expect(helpSection()).toBe("insights");
    viewState.navigate("manage", { tab: "securities" });
    expect(helpSection()).toBe("investments/securities");
    const id = windowState.openSingle("reconcile", "Reconcile");
    viewState.navigate("window", { window: id });
    expect(helpSection()).toBe("reconciling");
    viewState.navigate("search", { q: "x" });
    expect(helpSection()).toBeNull();
  });

  it("every section it names is in the guide", () => {
    // Missing (a fresh checkout) or empty (a build without it, CI): no check.
    const files = import.meta.glob<string>("/src-tauri/help/kansha-guide.json", { query: "?raw", import: "default", eager: true });
    const raw = (Object.values(files)[0] ?? "").trim();
    if (raw === "") return;
    const guide = JSON.parse(raw) as { chapters: { sections: { id: string }[] }[] };
    const ids = new Set(guide.chapters.flatMap((c) => c.sections.map((s) => s.id)));
    expect(HELP_SECTIONS.filter((s) => !ids.has(s))).toEqual([]);
  });
});
