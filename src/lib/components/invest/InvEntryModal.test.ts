import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });
const invCreate = vi.fn((..._: unknown[]) => ok(99));
const invUpdate = vi.fn((..._: unknown[]) => ok(null));
const invWarnings = vi.fn((_: unknown) => ok<string[]>([]));
const invTradePrice = vi.fn((..._: unknown[]) => ok<string | null>("15.390081"));
const invTradeAmount = vi.fn((..._: unknown[]) => ok("2005.00"));
const stored = {
  account: 2, action: "dividend", date: "2026-03-15", settle_date: null, security: 1, quantity: null,
  price: null, commission: "0.00", amount: "12.00", split: null, to_account: null, lot_method: null,
  lots: [], acquired: null, counterpart: null, memo: "Q1", conversion: null, payee: null,
};
/** What `invInput` returns: the stored dividend unless a test says. */
const input: { current: object } = { current: stored };

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  return {
    ...real,
    commands: {
      invCreate: (...a: unknown[]) => invCreate(...a),
      invUpdate: (...a: unknown[]) => invUpdate(...a),
      invWarnings: (input: unknown) => invWarnings(input),
      invInput: () => ok(input.current),
      invTradePrice: (...a: unknown[]) => invTradePrice(...a),
      invTradeAmount: (...a: unknown[]) => invTradeAmount(...a),
      invLots: () =>
        ok([
          { id: 41, acquired: "2025-01-10", open_quantity: "10", open_basis: "1000.00", per_share: "100", term: "long", security: 1 },
        ]),
      securityList: () => ok([]),
      payeeList: () => ok([]),
      invRegister: () => ok({ account: 2, rows: [], cash: "0.00", negative_cash: false, today: "2026-06-30" }),
      accountBar: () => ok({ balances: [], section_totals: [], net_worth: "0.00" }),
    },
  };
});

import InvEntryModal from "./InvEntryModal.svelte";
import { investState } from "../../state/invest.svelte";
import { listsState } from "../../state/lists.svelte";

const account = { id: 2, name: "Brokerage", status: "open", investment: {} } as never;

beforeEach(() => {
  cleanup();
  invCreate.mockClear();
  invUpdate.mockClear();
  invWarnings.mockClear();
  invWarnings.mockImplementation(() => ok([]));
  invTradePrice.mockClear();
  invTradeAmount.mockClear();
  invTradeAmount.mockImplementation(() => ok("2005.00"));
  input.current = stored;
  listsState.today = "2026-06-30";
  listsState.accounts = [account] as never;
  listsState.categories = [];
  investState.securities = [{ id: 1, name: "Total Stock Market", ticker: "VTI", hidden: false }] as never;
  investState.accountId = null;
});

describe("Investment entry dialog (INV-030)", () => {
  it("shows the fields a buy takes and the amount from Rust", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    expect(screen.getByLabelText("Shares")).toBeTruthy();
    expect(screen.getByLabelText("Commission")).toBeTruthy();
    await fireEvent.input(screen.getByLabelText("Shares"), { target: { value: "10" } });
    await fireEvent.input(screen.getByLabelText("Price per share"), { target: { value: "200" } });
    await fireEvent.input(screen.getByLabelText("Commission"), { target: { value: "5" } });
    await waitFor(() => expect(screen.getByText(/= 2,005.00/)).toBeTruthy());
  });

  it("a dividend has no shares, price, or commission", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "dividend" } });
    expect(screen.queryByLabelText("Shares")).toBeNull();
    expect(screen.queryByLabelText("Commission")).toBeNull();
    expect(screen.getByLabelText("Amount")).toBeTruthy();
  });

  it("choosing lots lists the open lots; save sends the input", async () => {
    const onclose = vi.fn();
    render(InvEntryModal, { account, txn: null, onclose });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "sell" } });
    await fireEvent.change(screen.getByLabelText("Security"), { target: { value: "1" } });
    await fireEvent.input(screen.getByLabelText("Shares"), { target: { value: "4" } });
    await fireEvent.input(screen.getByLabelText(/Net proceeds/), { target: { value: "500" } });
    await fireEvent.change(screen.getByLabelText("Lots"), { target: { value: "specific" } });
    const pick = await screen.findByLabelText("Shares from lot acquired 01/10/2025");
    await fireEvent.input(pick, { target: { value: "4" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    await waitFor(() => expect(invCreate).toHaveBeenCalledTimes(1));
    expect(invCreate.mock.calls[0][0]).toMatchObject({
      action: "sell",
      security: 1,
      quantity: "4",
      amount: "500.00",
      lot_method: "specific",
      lots: [{ lot: 41, quantity: "4" }],
    });
    await waitFor(() => expect(onclose).toHaveBeenCalled());
  });

  it("a date that does not parse is caught before anything is sent", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    await fireEvent.input(screen.getByLabelText("Trade date"), { target: { value: "99/99" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    expect(screen.getByRole("alert").textContent).toMatch(/date/);
    expect(invCreate).not.toHaveBeenCalled();
  });

  it("a QCD: only in a traditional IRA, to a charity's category (INV-075)", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    const offered = () => [...(screen.getByLabelText("Action") as HTMLSelectElement).options].map((o) => o.value);
    expect(offered()).not.toContain("qcd");
    cleanup();

    const ira = { id: 3, name: "IRA", status: "open", account_type: "traditional_ira", investment: {} } as never;
    const chk = { id: 5, name: "Checking", status: "open", account_type: "checking", investment: null } as never;
    listsState.accounts = [ira, chk] as never;
    listsState.categories = [{ id: 7, name: "Charity", kind: "expense", hidden: false, parent: null }] as never;
    listsState.payees = [{ id: 9, name: "Food Bank", default_category: 7, hidden: false }] as never;
    render(InvEntryModal, { account: ira, txn: null, onclose: () => {} });
    expect(offered()).toContain("qcd");
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "qcd" } });
    expect(screen.queryByLabelText("Security")).toBeNull();
    const to = screen.getByLabelText("Charity (category)") as HTMLSelectElement;
    // Categories only: no accounts, so no DAF.
    expect(to.querySelector('optgroup[label="Accounts"]')).toBeNull();
    // The charity is the payee; its default category fills the category.
    const payee = screen.getByLabelText("Payee (charity)");
    // Tab fills in the only payee left, and its category with it (#178).
    await fireEvent.input(payee, { target: { value: "food" } });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(to.value).toBe("c:7");
    await fireEvent.input(screen.getByLabelText("Amount"), { target: { value: "2,000" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    await waitFor(() => expect(invCreate).toHaveBeenCalledTimes(1));
    expect(invCreate.mock.calls[0][0]).toMatchObject({
      action: "qcd",
      security: null,
      amount: "2000.00",
      counterpart: { kind: "category", id: 7 },
    });
    expect(invCreate.mock.calls[0][1]).toBe("Food Bank");
  });

  it("cash in or out lists other investment accounts keeping their own cash (INV-300)", async () => {
    const ira = { id: 3, name: "IRA", status: "open", investment: { cash_mode: "internal" } } as never;
    const linked = { id: 6, name: "Linked IRA", status: "open", investment: { cash_mode: "linked" } } as never;
    const old = { id: 7, name: "Old IRA", status: "closed", investment: { cash_mode: "internal" } } as never;
    const chk = { id: 5, name: "Checking", status: "open", investment: null } as never;
    const self = { id: 2, name: "Brokerage", status: "open", investment: { cash_mode: "internal" } } as never;
    listsState.accounts = [self, ira, linked, old, chk] as never;
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "cash_out" } });
    const group = screen.getByRole("group", { name: "Investment accounts" });
    expect([...group.querySelectorAll("option")].map((o) => o.textContent)).toEqual(["IRA"]);
    expect(screen.getByRole("option", { name: "Checking" })).toBeTruthy();
    // A gift of shares goes to a person or charity, never an account.
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "shares_removed" } });
    expect(screen.queryByRole("group", { name: "Investment accounts" })).toBeNull();
  });

  it("cash with a bank account offers the institution as payee, over nothing typed (#175)", async () => {
    const brk = { id: 2, name: "Brokerage", status: "open", institution: "Example Brokers", investment: { cash_mode: "internal" } } as never;
    const sav = { id: 5, name: "Savings", status: "open", account_type: "savings", investment: null } as never;
    const card = { id: 6, name: "Card", status: "open", account_type: "credit_card", investment: null } as never;
    listsState.accounts = [brk, sav, card] as never;
    const choose = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
    const payee = () => screen.queryByLabelText("Payee") as HTMLInputElement | null;
    render(InvEntryModal, { account: brk, txn: null, onclose: () => {} });
    await choose("Action", "cash_out");
    expect(payee()).toBeNull();
    await choose("From or to", "a:5");
    expect(payee()?.value).toBe("Example Brokers");
    await choose("From or to", "a:6");
    expect(payee()).toBeNull();
    // The other way too; then cleared by hand, it stays empty.
    await choose("Action", "cash_in");
    await choose("From or to", "a:5");
    expect(payee()?.value).toBe("Example Brokers");
    await fireEvent.input(payee()!, { target: { value: "" } });
    await choose("Action", "cash_out");
    expect(payee()?.value).toBe("");
    await fireEvent.input(payee()!, { target: { value: "My Name" } });
    await fireEvent.input(screen.getByLabelText("Amount"), { target: { value: "50" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    await waitFor(() => expect(invCreate).toHaveBeenCalledTimes(1));
    expect(invCreate.mock.calls[0][1]).toBe("My Name");
    cleanup();

    // A stored one shows what it has, not the institution.
    const move = { ...stored, action: "cash_out", security: null, counterpart: { kind: "account", id: 5 } };
    input.current = move;
    render(InvEntryModal, { account: brk, txn: 7, onclose: () => {} });
    await waitFor(() => expect(payee()).not.toBeNull());
    expect(payee()!.value).toBe("");
    cleanup();
    // After the save above, which read the payees again.
    listsState.payees = [{ id: 9, name: "Somebody Else", default_category: null, hidden: false }] as never;
    input.current = { ...move, payee: 9 };
    render(InvEntryModal, { account: brk, txn: 7, onclose: () => {} });
    await waitFor(() => expect(payee()?.value).toBe("Somebody Else"));
  });

  it("warns of money from a retirement account to a DAF and saves only if told to (INV-076)", async () => {
    invWarnings.mockImplementation(() => ok(["retirement_to_daf"]));
    const { confirmState } = await import("../../state/confirm.svelte");
    const ask = vi.spyOn(confirmState, "ask").mockResolvedValueOnce(false).mockResolvedValueOnce(true);
    try {
      render(InvEntryModal, { account, txn: null, onclose: () => {} });
      await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "dividend" } });
      await fireEvent.input(screen.getByLabelText("Amount"), { target: { value: "5" } });
      const enter = screen.getByRole("button", { name: "Enter/Done" });
      await fireEvent.click(enter);
      await waitFor(() => expect(ask).toHaveBeenCalledWith(expect.stringMatching(/donor advised fund.*Save anyway\?$/)));
      await new Promise((r) => setTimeout(r, 0));
      expect(invCreate).not.toHaveBeenCalled();
      await fireEvent.click(enter);
      await waitFor(() => expect(invCreate).toHaveBeenCalledTimes(1));
    } finally {
      ask.mockRestore();
    }
  });

  it("a Roth conversion: only in an IRA or 401(k); in cash without a security, in kind with one", async () => {
    // A brokerage does not offer it.
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    const offered = () => [...(screen.getByLabelText("Action") as HTMLSelectElement).options].map((o) => o.value);
    expect(offered()).not.toContain("roth_conversion");
    cleanup();

    const ira = { id: 3, name: "IRA", status: "open", account_type: "traditional_ira", investment: {} } as never;
    const roth = { id: 4, name: "Roth", status: "open", account_type: "roth_ira", investment: {} } as never;
    listsState.accounts = [account, ira, roth] as never;
    render(InvEntryModal, { account: ira, txn: null, onclose: () => {} });
    expect(offered()).toContain("roth_conversion");
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "roth_conversion" } });
    // In cash: no shares; only Roth IRAs to choose.
    expect(screen.queryByLabelText("Shares")).toBeNull();
    const to = screen.getByLabelText("To Roth IRA") as HTMLSelectElement;
    expect([...to.options].map((o) => o.textContent)).toEqual(["—", "Roth"]);
    await fireEvent.change(to, { target: { value: "4" } });
    await fireEvent.input(screen.getByLabelText("Value converted"), { target: { value: "10,000" } });
    await fireEvent.input(screen.getByLabelText(/Federal tax withheld/), { target: { value: "1,000" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    await waitFor(() => expect(invCreate).toHaveBeenCalledTimes(1));
    expect(invCreate.mock.calls[0][0]).toMatchObject({
      action: "roth_conversion",
      security: null,
      quantity: null,
      amount: "10000.00",
      to_account: 4,
      conversion: { nontaxable: "0.00", withheld_federal: "1000.00", withheld_state: "0.00" },
    });
    // In kind: a security brings shares and lots back.
    await fireEvent.change(screen.getByLabelText(/^Security/), { target: { value: "1" } });
    expect(screen.getByLabelText("Shares")).toBeTruthy();
    expect(screen.getByLabelText("Lots")).toBeTruthy();
  });

  it("Enter/Next saves, keeps Action and Trade date, clears the rest, and stays open", async () => {
    const onclose = vi.fn();
    const onentered = vi.fn();
    render(InvEntryModal, { account, txn: null, onclose, onentered });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "dividend" } });
    await fireEvent.input(screen.getByLabelText("Trade date"), { target: { value: "03/15/2026" } });
    await fireEvent.change(screen.getByLabelText(/Security/), { target: { value: "1" } });
    await fireEvent.input(screen.getByLabelText("Amount"), { target: { value: "12" } });
    await fireEvent.input(screen.getByLabelText("Memo"), { target: { value: "Q1" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Next" }));
    await waitFor(() => expect(invCreate).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(onentered).toHaveBeenCalledWith(true));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText("Action")));
    expect(onclose).not.toHaveBeenCalled();
    expect((screen.getByLabelText("Action") as HTMLSelectElement).value).toBe("dividend");
    expect((screen.getByLabelText("Trade date") as HTMLInputElement).value).toBe("03/15/2026");
    expect((screen.getByLabelText("Amount") as HTMLInputElement).value).toBe("");
    expect((screen.getByLabelText("Memo") as HTMLInputElement).value).toBe("");
  });

  it("only the buttons save: Enter in a field does not", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "dividend" } });
    await fireEvent.input(screen.getByLabelText("Amount"), { target: { value: "12" } });
    await fireEvent.submit(screen.getByLabelText("Amount").closest("form")!);
    expect(invCreate).not.toHaveBeenCalled();
  });

  it("Reset: a new transaction goes back to the defaults; Cancel closes unsaved", async () => {
    const onclose = vi.fn();
    render(InvEntryModal, { account, txn: null, onclose });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "dividend" } });
    await fireEvent.input(screen.getByLabelText("Trade date"), { target: { value: "03/15/2026" } });
    await fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect((screen.getByLabelText("Action") as HTMLSelectElement).value).toBe("buy");
    expect((screen.getByLabelText("Trade date") as HTMLInputElement).value).toBe("06/30/2026");
    await fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onclose).toHaveBeenCalled();
    expect(invCreate).not.toHaveBeenCalled();
  });

  it("editing: Reset goes back to the stored values; Enter/Next saves the edit, then a new one", async () => {
    const onentered = vi.fn();
    render(InvEntryModal, { account, txn: 7, onclose: () => {}, onentered });
    const memo = () => screen.getByLabelText("Memo") as HTMLInputElement;
    await waitFor(() => expect(memo().value).toBe("Q1"));
    await fireEvent.input(memo(), { target: { value: "changed" } });
    await fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect(memo().value).toBe("Q1");
    expect((screen.getByLabelText("Amount") as HTMLInputElement).value).toBe("12.00");

    await fireEvent.click(screen.getByRole("button", { name: "Enter/Next" }));
    await waitFor(() => expect(invUpdate).toHaveBeenCalledTimes(1));
    expect(invUpdate.mock.calls[0][0]).toBe(7);
    await waitFor(() => expect(screen.getByText(/New transaction/)).toBeTruthy());
    await waitFor(() => expect(onentered).toHaveBeenCalledWith(false));
    expect((screen.getByLabelText("Action") as HTMLSelectElement).value).toBe("dividend");
    expect(memo().value).toBe("");
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();
    // Reset now means the defaults.
    await fireEvent.click(screen.getByRole("button", { name: "Reset" }));
    expect((screen.getByLabelText("Action") as HTMLSelectElement).value).toBe("buy");
  });

  it("#66: editing Shares on a saved reinvestment works Price out again; a typed Price is kept", async () => {
    input.current = {
      ...stored, action: "reinvest_dividend", quantity: "87.215", price: "15.39643", amount: "1342.80", memo: "",
    };
    render(InvEntryModal, { account, txn: 7, onclose: () => {} });
    const price = () => screen.getByLabelText("Price per share") as HTMLInputElement;
    await waitFor(() => expect(price().value).toBe("15.39643"));
    await fireEvent.input(screen.getByLabelText("Shares"), { target: { value: "87.251" } });
    await waitFor(() => expect(price().value).toBe("15.390081"));
    expect(invTradePrice).toHaveBeenLastCalledWith("reinvest_dividend", "87.251", "1342.80", "0.00");

    // Amount changed: asked again. Then a Price typed by hand is saved.
    await fireEvent.input(screen.getByLabelText(/^Amount reinvested/), { target: { value: "1,342.81" } });
    expect(invTradePrice).toHaveBeenLastCalledWith("reinvest_dividend", "87.251", "1342.81", "0.00");
    await fireEvent.input(price(), { target: { value: "15.39" } });
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    await waitFor(() => expect(invUpdate).toHaveBeenCalledTimes(1));
    expect(invUpdate.mock.calls[0][1]).toMatchObject({ quantity: "87.251", price: "15.39", amount: "1342.81" });
  });

  it("#66: a buy passes its commission; no Amount, or a dividend, asks nothing", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    await fireEvent.input(screen.getByLabelText("Shares"), { target: { value: "10" } });
    expect(invTradePrice).not.toHaveBeenCalled();
    await fireEvent.input(screen.getByLabelText("Commission"), { target: { value: "4.95" } });
    await fireEvent.input(screen.getByLabelText(/^Total cost/), { target: { value: "2005" } });
    expect(invTradePrice).toHaveBeenLastCalledWith("buy", "10", "2005.00", "4.95");
    invTradePrice.mockClear();
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "dividend" } });
    await fireEvent.input(screen.getByLabelText("Amount"), { target: { value: "12" } });
    expect(invTradePrice).not.toHaveBeenCalled();
  });

  it("editing a sale: a commission typed works Net proceeds out again; the Price stays", async () => {
    input.current = {
      ...stored, action: "sell", quantity: "137", price: "212.35", amount: "29091.95", memo: "",
    };
    invTradeAmount.mockImplementation(() => ok("29090.10"));
    render(InvEntryModal, { account, txn: 7, onclose: () => {} });
    const net = () => screen.getByLabelText(/^Net proceeds/) as HTMLInputElement;
    await waitFor(() => expect(net().value).toBe("29,091.95"));
    await fireEvent.input(screen.getByLabelText("Commission"), { target: { value: "1.85" } });
    expect(invTradeAmount).toHaveBeenLastCalledWith("sell", "137", "212.35", "1.85");
    await waitFor(() => expect(net().value).toBe("29,090.10"));
    expect(net().classList.contains("calc")).toBe(true);
    expect(invTradePrice).not.toHaveBeenCalled();
    expect((screen.getByLabelText("Price per share") as HTMLInputElement).value).toBe("212.35");
    await fireEvent.click(screen.getByRole("button", { name: "Enter/Done" }));
    await waitFor(() => expect(invUpdate).toHaveBeenCalledTimes(1));
    expect(invUpdate.mock.calls[0][1]).toMatchObject({ price: "212.35", commission: "1.85", amount: "29090.10" });
  });

  it("a buy: of Price and Total cost, the one typed last stays and the other follows", async () => {
    render(InvEntryModal, { account, txn: null, onclose: () => {} });
    const price = () => screen.getByLabelText("Price per share") as HTMLInputElement;
    const total = () => screen.getByLabelText(/^Total cost/) as HTMLInputElement;
    await fireEvent.input(screen.getByLabelText("Shares"), { target: { value: "10" } });
    await fireEvent.input(total(), { target: { value: "2005" } });
    await waitFor(() => expect(price().value).toBe("15.390081"));
    expect(price().classList.contains("calc")).toBe(true);

    // Total cost typed last: a commission works the Price out again.
    invTradePrice.mockClear();
    await fireEvent.input(screen.getByLabelText("Commission"), { target: { value: "4.95" } });
    expect(invTradePrice).toHaveBeenLastCalledWith("buy", "10", "2005.00", "4.95");
    await waitFor(() => expect(price().value).toBe("15.390081"));
    expect(total().value).toBe("2005");

    // Price typed: now Total cost follows, and Price is no longer marked.
    invTradeAmount.mockImplementation(() => ok("2004.95"));
    await fireEvent.input(price(), { target: { value: "200" } });
    await waitFor(() => expect(total().value).toBe("2,004.95"));
    expect(price().classList.contains("calc")).toBe(false);
    expect(total().classList.contains("calc")).toBe(true);
  });

  it.each([
    ["one left", "safew", "Safeway"],
    ["several left", "she", "she"],
    ["none left", "Corner Shop", "Corner Shop"],
    ["an exact name beside a longer one", "shell", "Shell"],
    ["an empty field", "", ""],
  ])("Tab in Payee: %s (#178)", async (_, typed, want) => {
    const chk = { id: 5, name: "Checking", status: "open", account_type: "checking", investment: null } as never;
    const self = { id: 2, name: "Brokerage", status: "open", institution: "Safe", investment: { cash_mode: "internal" } } as never;
    listsState.accounts = [self, chk] as never;
    listsState.payees = ["Safeway", "Shell", "Shell Oil"].map((name, i) => ({ id: i + 1, name, hidden: false, default_category: null })) as never;
    render(InvEntryModal, { account: self, txn: null, onclose: () => {} });
    await fireEvent.change(screen.getByLabelText("Action"), { target: { value: "cash_out" } });
    await fireEvent.change(screen.getByLabelText("From or to"), { target: { value: "a:5" } });
    const payee = (await screen.findByLabelText("Payee")) as HTMLInputElement;
    // The institution offered was not typed: Tab passes over it.
    await waitFor(() => expect(payee.value).toBe("Safe"));
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("Safe");
    await fireEvent.input(payee, { target: { value: typed }, inputType: "insertText" });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe(want);
    await fireEvent.input(payee, { target: { value: "Safew" }, inputType: "deleteContentBackward" });
    await fireEvent.keyDown(payee, { key: "Tab" });
    expect(payee.value).toBe("Safew");
  });
});
