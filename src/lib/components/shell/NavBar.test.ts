import { beforeEach, describe, expect, it } from "vitest";
import { fireEvent, render, screen } from "@testing-library/svelte";
import NavBar from "./NavBar.svelte";
import { listsState } from "../../state/lists.svelte";
import { registerState } from "../../state/register.svelte";
import { scheduleState } from "../../state/schedule.svelte";
import { searchState } from "../../state/search.svelte";
import { settingsState } from "../../state/settings.svelte";
import { viewState } from "../../state/view.svelte";
import { windowState } from "../../state/windows.svelte";

beforeEach(() => {
  windowState.reset();
  viewState.reset();
  settingsState.setStartup("calendar");
  settingsState.setNavItems(["tools.insights", "tools.reminders", "tools.calendar", "tools.reconcile", "view.investments"]);
  scheduleState.due = [];
  scheduleState.review = [];
});

describe("NavBar", () => {
  it("Reminders shows the count that needs attention, and only then", async () => {
    render(NavBar);
    expect(screen.getByRole("button", { name: "Reminders" })).toBeTruthy();
    scheduleState.due = [{}, {}] as never;
    scheduleState.review = [{}] as never;
    expect(await screen.findByRole("button", { name: "Reminders 3" })).toBeTruthy();
  });

  it("quick jumps navigate; Insights goes to the Insights view, not the startup setting", async () => {
    render(NavBar);
    await fireEvent.click(screen.getByRole("button", { name: "Reminders" }));
    expect(windowState.shownKind).toBe("scheduled");
    await fireEvent.click(screen.getByRole("button", { name: "Insights" }));
    expect(viewState.current).toBe("insights");
    expect(windowState.shownKind).toBeNull();
  });

  it("Back and Forward are greyed until there is history, and walk it (UI-025)", async () => {
    render(NavBar);
    const back = screen.getByRole("button", { name: "Back" });
    const fwd = screen.getByRole("button", { name: "Forward" });
    expect(back.getAttribute("aria-disabled")).toBe("true");
    await fireEvent.click(screen.getByRole("button", { name: "Reminders" }));
    expect(back.getAttribute("aria-disabled")).toBeNull();
    expect(back.title).toBe("Back to Insights");
    await fireEvent.click(back);
    expect(viewState.current).toBe("insights");
    expect(fwd.title).toBe("Forward to Reminders");
    await fireEvent.click(fwd);
    expect(windowState.shownKind).toBe("scheduled");
  });

  it("planned buttons are greyed with a reason and do nothing", async () => {
    settingsState.setNavItems(["edit.renaming", "view.investments"]);
    render(NavBar);
    const planned = screen.getByRole("button", { name: "Renaming" });
    expect(planned.getAttribute("aria-disabled")).toBe("true");
    expect(planned.getAttribute("title")).toBe("Planned: to be defined");
    await fireEvent.click(planned);
    expect(viewState.current).toBe("insights");
    const inv = screen.getByRole("button", { name: "Investments" });
    expect(inv.getAttribute("aria-disabled")).toBeNull();
    await fireEvent.click(inv);
    expect(windowState.shownKind).toBe("investments");
  });
});

describe("NavBar contents come from the setting", () => {
  it("shows the chosen items in the chosen order, including an account", () => {
    listsState.accounts = [{ id: 4, name: "Checking" }] as never;
    settingsState.setNavItems(["account:4", "tools.calendar", "tools.payees"]);
    render(NavBar);
    const names = screen.getAllByRole("button").map((b) => b.textContent?.trim() || b.getAttribute("aria-label"));
    expect(names).toEqual(["Back", "Forward", "Checking", "Calendar", "Payees"]);
  });

  it("clicking an account item opens that account", async () => {
    listsState.accounts = [{ id: 4, name: "Checking" }] as never;
    settingsState.setNavItems(["account:4"]);
    registerState.accountId = 4; // already open: just navigates back to it
    render(NavBar);
    await fireEvent.click(screen.getByRole("button", { name: "Checking" }));
    await Promise.resolve();
    expect(viewState.current).toBe("account");
  });

  it("marks the current view's button", async () => {
    render(NavBar);
    await fireEvent.click(screen.getByRole("button", { name: "Calendar" }));
    expect(screen.getByRole("button", { name: "Calendar" }).getAttribute("aria-current")).toBe("page");
    expect(screen.getByRole("button", { name: "Insights" }).getAttribute("aria-current")).toBeNull();
  });
});

describe("NavBar search", () => {
  const box = () => screen.getByRole("searchbox", { name: "Search" }) as HTMLInputElement;

  it("is the shared search box, magnifying glass and all, as in the guide (#94)", () => {
    render(NavBar);
    const wrap = box().closest(".searchbox");
    expect(wrap).toBeTruthy();
    expect(wrap!.querySelector("svg.glass")).toBeTruthy();
    expect(box().placeholder).toBe("Search payee, memo, category, amount");
  });

  it("Enter shows the search window with the text; an empty box does nothing", async () => {
    render(NavBar);
    await fireEvent.submit(box().closest("form")!);
    expect(viewState.current).toBe("insights");
    await fireEvent.input(box(), { target: { value: "  costco " } });
    await fireEvent.submit(box().closest("form")!);
    expect(windowState.shownKind).toBe("search");
    expect(viewState.params).toMatchObject({ q: "costco" });
  });

  it("offers 'This account' only inside an account, and then limits the search to it", async () => {
    listsState.accounts = [{ id: 4, name: "Checking" }] as never;
    registerState.accountId = 4;
    render(NavBar);
    expect(screen.queryByLabelText("This account")).toBeNull();
    viewState.navigate("account");
    await screen.findByLabelText("This account");
    await fireEvent.input(box(), { target: { value: "rent" } });
    await fireEvent.submit(box().closest("form")!);
    expect(searchState.account).toBeNull(); // unchecked: everywhere
    viewState.navigate("account");
    await fireEvent.click(await screen.findByLabelText("This account"));
    await fireEvent.submit(box().closest("form")!);
    expect(viewState.params).toMatchObject({ q: "rent", account: 4 });
  });

  it("emptying the box while a search shows closes it and goes back to where the search was made", async () => {
    listsState.accounts = [{ id: 4, name: "Checking" }] as never;
    registerState.accountId = 4;
    render(NavBar);
    viewState.navigate("account");
    await fireEvent.input(box(), { target: { value: "rent" } });
    await fireEvent.submit(box().closest("form")!);
    await fireEvent.input(box(), { target: { value: "gas" } });
    await fireEvent.submit(box().closest("form")!);
    expect(viewState.params).toMatchObject({ q: "gas" });
    await fireEvent.input(box(), { target: { value: "" } });
    expect(viewState.current).toBe("account"); // past both searches
    expect(windowState.wins).toHaveLength(0);
    await fireEvent.input(box(), { target: { value: "" } });
    expect(viewState.current).toBe("account"); // no search showing: nothing
  });

  it("emptying the box with no earlier view goes to Insights", async () => {
    render(NavBar);
    searchState.open("gas");
    viewState.forget((e) => e.view !== "window");
    await Promise.resolve();
    await fireEvent.input(box(), { target: { value: "" } });
    expect(viewState.current).toBe("insights");
  });

  it("shows the text of the search being viewed", async () => {
    render(NavBar);
    searchState.open("gas");
    await Promise.resolve();
    await Promise.resolve();
    expect(box().value).toBe("gas");
  });
});
