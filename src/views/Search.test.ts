import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/svelte";

const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
const search = vi.hoisted(() => vi.fn());
const goTo = vi.hoisted(() => vi.fn());

vi.mock("../lib/api", async (orig) => {
  const real = await orig<typeof import("../lib/api")>();
  return { ...real, commands: { searchTransactions: (q: unknown) => search(q) } };
});
const reg = vi.hoisted(() => ({
  goToTransaction: (...a: unknown[]) => goTo(...a),
  editSplit: true,
  editLine: null as number | null,
  editing: null as number | null,
}));
vi.mock("../lib/state/register.svelte", () => ({ registerState: reg }));

import Search from "./Search.svelte";
import { listsState } from "../lib/state/lists.svelte";
import { searchState } from "../lib/state/search.svelte";
import { viewState } from "../lib/state/view.svelte";
import { windowState } from "../lib/state/windows.svelte";

const hit = (txn: number, account: number, over: Record<string, unknown> = {}) => ({
  txn_id: txn, account, date: "2026-02-01", payee_name: "Costco", memo: "towels",
  status: "posted", amount: "-250.00", category: "--Split--", lines: [], ...over,
});

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  windowState.reset();
  viewState.reset();
  listsState.accounts = [{ id: 1, name: "Checking" }, { id: 2, name: "Savings" }] as never;
  search.mockImplementation(() => ok({ rows: [hit(7, 1)], total: 1 }));
});

describe("Search window", () => {
  it("asks for the text and lists the matches, one line each", async () => {
    searchState.open("costco");
    render(Search);
    await screen.findByText("1 match.");
    expect(search).toHaveBeenCalledWith({ text: "costco", account: null, limit: 200 });
    const row = screen.getByRole("button", { name: /Costco/ });
    for (const t of ["Costco", "Checking", "--Split--", "towels", "250.00"]) {
      expect(row.textContent).toContain(t);
    }
  });

  it("clicking a match opens that account on the transaction", async () => {
    searchState.open("costco");
    render(Search);
    await fireEvent.click(await screen.findByRole("button", { name: /Costco/ }));
    await waitFor(() => expect(goTo).toHaveBeenCalledWith(1, 7));
    expect(viewState.current).toBe("account");
  });

  it("lists a split's matching lines under it; a line opens the split, marked (#82)", async () => {
    const line = { index: 1, category: "Household", memo: "towels", amount: "-50.00" };
    search.mockImplementation(() => ok({ rows: [hit(7, 1, { lines: [line] })], total: 1 }));
    reg.editing = null;
    searchState.open("towels");
    render(Search);
    const row = await screen.findByRole("button", { name: /Split line 2/ });
    for (const t of ["Household", "towels", "50.00"]) expect(row.textContent).toContain(t);
    // Still one match: the line belongs to its transaction's row.
    expect(screen.getByText("1 match.")).toBeTruthy();

    await fireEvent.click(row);
    await waitFor(() => expect(reg.editing).toBe(7));
    expect(goTo).toHaveBeenCalledWith(1, 7);
    expect(reg.editLine).toBe(1);
    expect(reg.editSplit).toBe(false);
    expect(viewState.current).toBe("account");
  });

  it("the transaction's own row only selects it, as before (#82)", async () => {
    const line = { index: 0, category: "Household", memo: "towels", amount: "-50.00" };
    search.mockImplementation(() => ok({ rows: [hit(7, 1, { lines: [line] })], total: 1 }));
    reg.editing = null;
    searchState.open("towels");
    render(Search);
    await fireEvent.click(await screen.findByRole("button", { name: /Costco/ }));
    await waitFor(() => expect(goTo).toHaveBeenCalledWith(1, 7));
    expect(reg.editing).toBeNull();
  });

  it("says how many there are when the list is cut, and marks a void", async () => {
    search.mockImplementation(() => ok({ rows: [hit(7, 1, { status: "void" })], total: 450 }));
    searchState.open("costco");
    render(Search);
    await screen.findByText(/450 matches; showing the newest 1/);
    expect(screen.getByRole("button", { name: /\(void\)/ })).toBeTruthy();
  });

  it("no matches says so", async () => {
    search.mockImplementation(() => ok({ rows: [], total: 0 }));
    searchState.open("zzz");
    render(Search);
    await screen.findByText("No matches for “zzz”.");
  });

  it("limited to one account: says so and offers all accounts", async () => {
    searchState.open("rent", 2);
    render(Search);
    await screen.findByText(/in Savings/);
    expect(search).toHaveBeenCalledWith({ text: "rent", account: 2, limit: 200 });
    await fireEvent.click(screen.getByRole("button", { name: "Search all accounts" }));
    await waitFor(() => expect(search).toHaveBeenLastCalledWith({ text: "rent", account: null, limit: 200 }));
    expect(within(document.body).queryByRole("button", { name: "Search all accounts" })).toBeNull();
  });

  it("waits in the dock after a match is opened, and reads again on return", async () => {
    searchState.open("costco");
    const { unmount } = render(Search);
    await fireEvent.click(await screen.findByRole("button", { name: /Costco/ }));
    expect(windowState.shown).toBeNull();
    expect([...windowState.dockLabels().values()]).toEqual(['Search "costco"']);
    unmount();
    // Changed meanwhile: it no longer matches.
    search.mockImplementation(() => ok({ rows: [], total: 0 }));
    windowState.show(windowState.wins[0].id);
    render(Search);
    await screen.findByText("No matches for “costco”.");
    expect(search).toHaveBeenLastCalledWith({ text: "costco", account: null, limit: 200 });
  });

  it("reads again when the book changes while it shows", async () => {
    searchState.open("costco");
    render(Search);
    await screen.findByText("1 match.");
    search.mockImplementation(() => ok({ rows: [hit(7, 1), hit(8, 1)], total: 2 }));
    searchState.version++;
    await screen.findByText("2 matches.");
  });

  it("keeps its place in the list; a new search starts at the top", async () => {
    searchState.open("costco");
    const first = render(Search);
    await screen.findByText("1 match.");
    const list = () => document.querySelector<HTMLElement>(".list")!;
    list().scrollTop = 120;
    await fireEvent.scroll(list());
    first.unmount();
    render(Search);
    await waitFor(() => expect(list()?.scrollTop).toBe(120));
    searchState.open("rent");
    await waitFor(() => expect(list().scrollTop).toBe(0));
  });
});
