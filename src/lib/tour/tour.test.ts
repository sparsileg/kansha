import { describe, expect, it } from "vitest";
import type { Account, AccountType } from "../types/bindings";
import { place } from "./place";
import { missingAccounts, STEPS } from "./steps";

const acct = (account_type: AccountType, status: "open" | "closed" = "open") => ({ account_type, status }) as Account;

describe("the accounts the tour suggests (UI-076)", () => {
  it("names all five in an empty book", () => {
    expect(missingAccounts([])).toEqual(["Cash", "Checking", "Savings", "Credit card", "Investment"]);
  });
  it("names only what is missing; a money market is savings, an IRA an investment", () => {
    expect(missingAccounts([acct("checking"), acct("money_market"), acct("roth_ira")])).toEqual(["Cash", "Credit card"]);
    expect(missingAccounts(["cash", "checking", "savings", "credit_card", "hsa"].map((t) => acct(t as AccountType)))).toEqual([]);
  });
  it("a closed account does not count", () => {
    expect(missingAccounts([acct("cash", "closed")])).toContain("Cash");
  });
});

describe("the steps", () => {
  it("are the agreed ten, each with something to say without its target", () => {
    expect(STEPS.map((s) => s.title)).toEqual([
      "Welcome to Kansha", "The account list", "A register", "Entering a transaction", "Investments",
      "Insights", "Budgets", "Reports", "Settings", "Backups and help",
    ]);
    expect(STEPS.filter((s) => s.ready && !s.without)).toEqual([]);
  });
});

describe("where the box goes", () => {
  const win = { width: 1000, height: 700 };
  const box = { width: 300, height: 200 };
  it("the middle with nothing to point at", () => {
    expect(place(null, box, win)).toEqual({ left: 350, top: 250 });
  });
  it("under a menu, kept inside the window", () => {
    expect(place({ left: 100, top: 0, width: 50, height: 30 }, box, win)).toEqual({ left: 100, top: 42 });
    expect(place({ left: 950, top: 0, width: 50, height: 30 }, box, win).left).toBe(692);
  });
  it("beside a panel, on either side", () => {
    expect(place({ left: 0, top: 60, width: 200, height: 640 }, box, win)).toEqual({ left: 212, top: 60 });
    expect(place({ left: 800, top: 60, width: 200, height: 640 }, box, win)).toEqual({ left: 488, top: 60 });
  });
  it("above the entry line; in the middle of what fills the window", () => {
    expect(place({ left: 200, top: 600, width: 800, height: 60 }, box, win)).toEqual({ left: 200, top: 388 });
    expect(place({ left: 0, top: 0, width: 1000, height: 700 }, box, win)).toEqual({ left: 350, top: 250 });
  });
});
