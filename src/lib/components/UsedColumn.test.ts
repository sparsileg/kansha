// The Used column of Tools > Payees, Categories, and Tags (#80; PAY-025,
// CAT-030, TAG-020).
import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/svelte";
import type { Category, Payee, Tag, Usage } from "../types/bindings";

let payeeUsed: Usage[] = [];
let categoryUsed: Usage[] = [];
let tagUsed: Usage[] = [];

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      payeeUsage: () => Promise.resolve({ status: "ok", data: payeeUsed }),
      categoryUsage: () => Promise.resolve({ status: "ok", data: categoryUsed }),
      tagUsage: () => Promise.resolve({ status: "ok", data: tagUsed }),
    },
  };
});

import CategoryManager from "./CategoryManager.svelte";
import PayeeManager from "./PayeeManager.svelte";
import TagManager from "./TagManager.svelte";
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
const category = (id: number, name: string, parent: number | null = null, system: Category["system"] = null): Category => ({
  id,
  name,
  parent,
  system,
  kind: "expense",
  tax_related: false,
  tax_line: null,
  hidden: false,
  created_at: "",
});
const tag = (id: number, name: string): Tag => ({ id, name, hidden: false, created_at: "" });

/** The row whose first cell is `name`. */
const row = (name: string) => screen.getByRole("cell", { name }).closest("tr")!;
const usedCell = (name: string) => row(name).querySelector("td.num")!.textContent;

beforeEach(() => {
  cleanup();
  listsState.payees = [payee(1, "Kroger"), payee(2, "Walmrt")];
  listsState.categories = [
    category(10, "Cars"),
    category(11, "Fuel", 10),
    category(12, "Old"),
    category(13, "Dividends", null, "dividends"),
  ];
  listsState.tags = [tag(20, "Trip"), tag(21, "Idle")];
  payeeUsed = [{ id: 1, used: 7 }];
  categoryUsed = [{ id: 11, used: 3 }];
  tagUsed = [{ id: 20, used: 2 }];
});

describe("Used column (#80)", () => {
  it("Payees: counts, and a 0 row is marked unused", async () => {
    render(PayeeManager);
    await waitFor(() => expect(usedCell("Kroger")).toBe("7"));
    expect(usedCell("Walmrt")).toBe("0 unused");
    expect(usedCell("Kroger")).toBe("7");
    expect(row("Walmrt").classList.contains("unused")).toBe(true);
    expect(row("Walmrt").title).toBe("Not used: can be deleted");
    expect(row("Kroger").classList.contains("unused")).toBe(false);
  });

  it("Categories: a parent with used subcategories and a built-in one aren't marked", async () => {
    render(CategoryManager);
    await waitFor(() => expect(usedCell("Cars:Fuel")).toBe("3"));
    expect(usedCell("Cars")).toBe("0");
    expect(row("Cars").classList.contains("unused")).toBe(false);
    expect(row("Dividends (built-in)").classList.contains("unused")).toBe(false);
    expect(row("Old").classList.contains("unused")).toBe(true);
    expect(usedCell("Old")).toBe("0 unused");
    expect(row("Cars:Fuel").classList.contains("unused")).toBe(false);
  });

  it("Tags: counts, and a 0 row is marked unused", async () => {
    render(TagManager);
    await waitFor(() => expect(usedCell("Trip")).toBe("2"));
    expect(row("Idle").classList.contains("unused")).toBe(true);
    expect(usedCell("Idle")).toBe("0 unused");
    expect(row("Trip").classList.contains("unused")).toBe(false);
  });

  it("recounts when the list changes", async () => {
    render(PayeeManager);
    await waitFor(() => expect(usedCell("Kroger")).toBe("7"));
    payeeUsed = [{ id: 1, used: 8 }];
    listsState.payees = [payee(1, "Kroger")];
    await waitFor(() => expect(usedCell("Kroger")).toBe("8"));
  });
});
