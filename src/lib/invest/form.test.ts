import { describe, expect, it } from "vitest";
import { ACTIONS, actionInfo, buildInput, emptyForm, fieldsFor, formFromInput, isBank } from "./form";
import type { InvInput } from "../types/bindings";

const today = "2026-06-30";

describe("action list", () => {
  it("covers every investment action once (INV-010)", () => {
    const values = ACTIONS.map((a) => a.value);
    expect(new Set(values).size).toBe(22);
    expect(actionInfo("split").split).toBe(true);
    expect(actionInfo("cash_in").security).toBe("none");
    expect(actionInfo("sell").lots).toBe(true);
    expect(actionInfo("buy").commission).toBe(true);
    expect(actionInfo("dividend").commission).toBe(false);
  });
});

describe("buildInput", () => {
  it("a buy: canonical strings, commission, no amount means shares × price", () => {
    const f = { ...emptyForm("buy", "1/10/2026"), security: 3, quantity: "1,000", price: "$41.25", commission: "4.95" };
    const r = buildInput(7, f, today);
    expect(r).toEqual({
      ok: true,
      input: expect.objectContaining({
        account: 7,
        action: "buy",
        date: "2026-01-10",
        security: 3,
        quantity: "1000",
        price: "41.25",
        commission: "4.95",
        amount: null,
        lots: [],
        lot_method: null,
      }),
      payeeName: null,
    });
  });

  it("a QCD sends the typed charity as the payee name (INV-075)", () => {
    const f = { ...emptyForm("qcd", "2026-10-06"), amount: "2,000", counterpart: "c:5", payee: " Food Bank " };
    const r = buildInput(7, f, today);
    expect(r.ok && r.payeeName).toBe("Food Bank");
    expect(r.ok && r.input.payee).toBeNull();
    expect(fieldsFor(f).payee).toBe(true);
    expect(fieldsFor(emptyForm("cash_out")).payee).toBe(false);
  });

  it("cash in or out has a payee only with a checking or savings account (#175)", () => {
    const f = { ...emptyForm("cash_out", "2026-10-06"), amount: "50", counterpart: "a:5", payee: " Example Brokers " };
    const name = (bank: boolean) => {
      const r = buildInput(7, f, today, bank);
      return r.ok ? r.payeeName : r.error;
    };
    expect(name(true)).toBe("Example Brokers");
    expect(name(false)).toBeNull();
    expect(fieldsFor(emptyForm("cash_in"), true).payee).toBe(true);
    expect(fieldsFor(emptyForm("interest"), true).payee).toBe(false);
    expect(["checking", "savings", "cash", "brokerage", undefined].map(isBank)).toEqual([true, true, false, false, false]);
  });

  it("a sale from chosen lots sends each lot's shares", () => {
    const f = {
      ...emptyForm("sell", "2026-03-01"),
      security: 3,
      quantity: "9",
      amount: "2,700",
      lotMethod: "specific" as const,
      picks: { 11: "5", 12: "4", 13: "" },
    };
    const r = buildInput(7, f, today);
    expect(r.ok && r.input.lots).toEqual([
      { lot: 11, quantity: "5" },
      { lot: 12, quantity: "4" },
    ]);
    expect(r.ok && r.input.lot_method).toBe("specific");
    expect(r.ok && r.input.amount).toBe("2700.00");
  });

  it("average cost, HIFO, and minimum tax go through and come back (LOT-110, LOT-115)", () => {
    for (const m of ["average", "hifo", "min_tax"] as const) {
      const f = { ...emptyForm("sell", "2026-03-01"), security: 3, quantity: "5", amount: "700", lotMethod: m };
      const r = buildInput(7, f, today);
      expect(r.ok && r.input.lot_method).toBe(m);
      expect(r.ok && r.input.lots).toEqual([]);
      expect(r.ok && formFromInput(r.input).lotMethod).toBe(m);
    }
  });

  it("a split, a transfer, cash in, and fields an action does not use are left out", () => {
    const split = buildInput(7, { ...emptyForm("split", "2026-06-01"), security: 3, splitNew: "4", splitOld: "1", amount: "5" }, today);
    expect(split.ok && split.input.split).toEqual({ new: 4, old: 1 });
    expect(split.ok && split.input.amount).toBeNull();

    const move = buildInput(7, { ...emptyForm("transfer_shares", "2026-06-01"), security: 3, quantity: "2", toAccount: 8 }, today);
    expect(move.ok && move.input.to_account).toBe(8);

    const cash = buildInput(7, { ...emptyForm("cash_in", "2026-06-01"), security: 3, amount: "100", counterpart: "a:1" }, today);
    expect(cash.ok && cash.input.security).toBeNull();
    expect(cash.ok && cash.input.counterpart).toEqual({ kind: "account", id: 1 });

    const gift = buildInput(
      7,
      { ...emptyForm("shares_removed", "2026-06-01"), security: 3, quantity: "4", price: "250", counterpart: "c:12" },
      today,
    );
    expect(gift.ok && gift.input.price).toBe("250");
    expect(gift.ok && gift.input.counterpart).toEqual({ kind: "category", id: 12 });
    expect(gift.ok && gift.input.amount).toBeNull();
  });

  it("takes a reinvested dividend with no security: in the cash, amount only", () => {
    const f = { ...emptyForm("reinvest_dividend", "2026-02-28"), amount: "4.17", quantity: "1", price: "4.17" };
    expect(fieldsFor(f)).toMatchObject({ shares: false, price: false, lots: false, amount: "required" });
    const div = buildInput(7, f, today);
    expect(div.ok && div.input).toMatchObject({ security: null, quantity: null, price: null, amount: "4.17" });
    // With a security it is a trade again; the gain reinvestments still need one.
    expect(fieldsFor({ ...f, security: 3 })).toMatchObject({ shares: true, price: true });
    const cg = buildInput(7, { ...emptyForm("reinvest_cg_long", "2026-02-28"), amount: "1.00" }, today);
    expect(cg.ok).toBe(false);
  });

  it("takes a dividend with no security: the cash paid it", () => {
    const div = buildInput(7, { ...emptyForm("dividend", "2026-02-28"), amount: "4.17" }, today);
    expect(div.ok && div.input.security).toBeNull();
    expect(div.ok && div.input.amount).toBe("4.17");
  });

  it("says what does not parse", () => {
    const bad = (over: object, action = "buy" as const) =>
      buildInput(7, { ...emptyForm(action, "2026-06-01"), security: 3, quantity: "1", ...over }, today);
    expect(bad({ date: "13/45" })).toMatchObject({ ok: false, error: expect.stringContaining("date") });
    expect(bad({ security: null })).toMatchObject({ ok: false, error: "Choose a security." });
    expect(bad({ quantity: "-1" })).toMatchObject({ ok: false, error: expect.stringContaining("shares") });
    expect(bad({ price: "abc" })).toMatchObject({ ok: false, error: expect.stringContaining("price") });
    expect(bad({ splitNew: "2", splitOld: "0" }, "split" as never)).toMatchObject({ ok: false, error: expect.stringContaining("split") });
  });
});

describe("formFromInput", () => {
  it("shows a stored sale as typed and builds it back the same", () => {
    const stored: InvInput = {
      account: 7,
      action: "sell",
      date: "2026-03-01",
      settle_date: "2026-03-03",
      security: 3,
      quantity: "1000.5",
      price: "41.2",
      commission: "4.95",
      amount: "2700.00",
      split: null,
      to_account: null,
      lot_method: "specific",
      lots: [{ lot: 11, quantity: "1000.5" }],
      acquired: null,
      counterpart: null,
      memo: "rebalance",
      conversion: null,
      payee: null,
    };
    const f = formFromInput(stored);
    expect(f.quantity).toBe("1,000.5");
    expect(f.price).toBe("41.20");
    expect(f.date).toBe("03/01/2026");
    expect(buildInput(7, f, today)).toEqual({ ok: true, input: stored, payeeName: null });
  });
});
