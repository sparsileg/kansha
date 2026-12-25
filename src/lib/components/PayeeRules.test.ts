// Tools > Payees: the renaming rules for bank and card download rows (#110).
import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import type { Payee, PayeeRule, RuleMatch } from "../types/bindings";

let rules: PayeeRule[] = [];
const saved: [number | null, RuleMatch, string, string][] = [];
const deleted: number[] = [];

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      payeeRules: () => Promise.resolve({ status: "ok", data: rules }),
      payeeRuleSave: (id: number | null, kind: RuleMatch, pattern: string, payee: string) => {
        saved.push([id, kind, pattern, payee]);
        return Promise.resolve({ status: "ok", data: { id: id ?? 9, kind, pattern, payee: 1, created_at: "" } });
      },
      payeeRuleDelete: (id: number) => {
        deleted.push(id);
        rules = rules.filter((r) => r.id !== id);
        return Promise.resolve({ status: "ok", data: null });
      },
      payeeList: () => Promise.resolve({ status: "ok", data: [payee(1, "Costco")] }),
    },
  };
});

import PayeeRules from "./PayeeRules.svelte";
import { confirmState } from "../state/confirm.svelte";
import { listsState } from "../state/lists.svelte";

const payee = (id: number, name: string): Payee => ({
  id,
  name,
  hidden: false,
  created_at: "",
  default_category: null,
  default_tag: null,
  default_memo: "",
  default_amount: null,
});

const tick = () => new Promise((r) => setTimeout(r, 0));

beforeEach(() => {
  cleanup();
  rules = [{ id: 4, kind: "contains", pattern: "COSTCO", payee: 1, created_at: "" }];
  saved.length = 0;
  deleted.length = 0;
  listsState.payees = [payee(1, "Costco")];
});

describe("PayeeRules", () => {
  it("lists each rule with its payee's name", async () => {
    render(PayeeRules);
    await tick();
    const row = screen.getByRole("cell", { name: "COSTCO" }).closest("tr")!;
    expect(within(row).getByText("contains")).toBeTruthy();
    expect(within(row).getByText("Costco")).toBeTruthy();
  });

  it("adds a rule", async () => {
    render(PayeeRules);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Add rule" }));
    await fireEvent.change(screen.getByLabelText("Match"), { target: { value: "starts_with" } });
    await fireEvent.input(screen.getByLabelText("Text"), { target: { value: "SQ *" } });
    await fireEvent.input(screen.getByLabelText("Payee for the rule"), { target: { value: "Farmers market" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save rule" }));
    await tick();
    expect(saved).toEqual([[null, "starts_with", "SQ *", "Farmers market"]]);
  });

  it("edits a rule, its payee filled in", async () => {
    render(PayeeRules);
    await tick();
    await fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    expect((screen.getByLabelText("Payee for the rule") as HTMLInputElement).value).toBe("Costco");
    await fireEvent.input(screen.getByLabelText("Text"), { target: { value: "COSTCO WHSE" } });
    await fireEvent.click(screen.getByRole("button", { name: "Save rule" }));
    await tick();
    expect(saved).toEqual([[4, "contains", "COSTCO WHSE", "Costco"]]);
  });

  it("deletes a rule after asking", async () => {
    render(PayeeRules);
    await tick();
    const asked = fireEvent.click(screen.getByRole("button", { name: "Delete" }));
    await tick();
    confirmState.answer(true);
    await asked;
    await tick();
    expect(deleted).toEqual([4]);
    expect(screen.getByText(/No rules yet/)).toBeTruthy();
  });
});
