import { beforeEach, describe, expect, it } from "vitest";
import { STEPS } from "../tour/steps";
import { dialogHelp, HELP_SECTIONS, helpSection } from "./context";
import { listsState } from "../state/lists.svelte";
import { viewState, type ViewId } from "../state/view.svelte";
import { PANELS } from "../shell/panels";
import { BUDGET_WINDOW } from "../state/budget.svelte";
import { REPORT_WINDOW } from "../state/reports.svelte";
import { SEARCH_WINDOW, searchState } from "../state/search.svelte";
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
    searchState.open("x");
    expect(helpSection()).toBe("register/search-every-account");
  });

  it("every section it names is in the guide", () => {
    // Missing (a fresh checkout) or empty (a build without it, CI): no check.
    const files = import.meta.glob<string>("/src-tauri/help/kansha-guide.json", { query: "?raw", import: "default", eager: true });
    const raw = (Object.values(files)[0] ?? "").trim();
    if (raw === "") return;
    const guide = JSON.parse(raw) as { chapters: { sections: { id: string }[] }[] };
    const ids = new Set(guide.chapters.flatMap((c) => c.sections.map((s) => s.id)));
    expect(HELP_SECTIONS.filter((s) => !ids.has(s))).toEqual([]);
    // Each dialog's own section (Modal's `help`, #93).
    expect(DIALOG_SECTIONS.filter(([, s]) => !ids.has(s))).toEqual([]);
    // The tour's links (UI-076).
    expect(TOUR_SECTIONS.filter((s) => !ids.has(s))).toEqual([]);
  });
});

// Every dialog in the app, and the section it names (#86).
const SOURCES = import.meta.glob<string>(["/src/**/*.svelte", "!/src/**/*.test.svelte"], { query: "?raw", import: "default", eager: true });
const OPENINGS = Object.entries(SOURCES).flatMap(([file, src]) =>
  [...src.matchAll(/<Modal\b[^>]*>/g)].map((m) => [file, m[0]] as const),
);
const DIALOG_SECTIONS = OPENINGS.flatMap(([file, tag]) => {
  // help="…", or help={… ? "…" : "…"}.
  const help = /\bhelp=("[^"]+"|\{[^}]+\})/.exec(tag);
  return help ? [...help[1].matchAll(/"([^"]+)"/g)].map((m) => [file, m[1]] as const) : [];
});
const TOUR_SECTIONS = ["getting-started/take-the-tour", ...STEPS.map((s) => s.guide.section)];
// Dialogs the guide has nothing to say about.
const NO_HELP = ["/src/lib/components/AboutModal.svelte", "/src/lib/components/ConfirmDialog.svelte", "/src/views/Guide.svelte", "/src/lib/components/HelpPopup.svelte"];

// Every view: a new one without a section fails here (#86).
const VIEWS = { insights: true, account: true, window: true, manage: true, settings: true, guide: true } satisfies Record<ViewId, true>;

describe("every screen has help (#86)", () => {
  it("each view has a section, but the Guide view itself", () => {
    viewState.navigate("account", { account: 1 });
    for (const v of Object.keys(VIEWS) as ViewId[]) {
      if (v === "window") continue;
      viewState.navigate(v, v === "account" ? { account: 1 } : {});
      expect([v, helpSection() === null]).toEqual([v, v === "guide"]);
    }
  });

  it("each window kind has a section", () => {
    for (const k of [...Object.keys(PANELS), BUDGET_WINDOW, REPORT_WINDOW, SEARCH_WINDOW]) {
      const id = windowState.openSingle(k, k);
      viewState.navigate("window", { window: id });
      expect([k, helpSection()]).not.toEqual([k, null]);
    }
  });
});

describe("dialog help (#86)", () => {
  it("finds the dialogs", () => {
    expect(OPENINGS.length).toBeGreaterThan(30);
  });

  it("every dialog names its section, but those with nothing to say", () => {
    const missing = OPENINGS.filter(([file, tag]) => !/\bhelp=["{]/.test(tag) && !NO_HELP.includes(file)).map(([f]) => f);
    expect(missing).toEqual([]);
  });

  it("F1 under a dialog asks for the section of the one in front", () => {
    document.body.innerHTML =
      '<div role="dialog" data-help="register/splits"></div><div role="dialog" data-help="reports/printing"></div><div role="dialog"></div>';
    expect(dialogHelp(document)).toBe("reports/printing");
    document.body.innerHTML = "";
    expect(dialogHelp(document)).toBeNull();
  });
});
