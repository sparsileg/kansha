import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";
import type { Payee } from "../types/bindings";

const payee = (id: number, name: string, hidden = false): Payee => ({
  id,
  name,
  hidden,
  created_at: "2027-01-01T00:00:00Z",
  default_category: null,
  default_tag: null,
  default_memo: "",
  default_amount: null,
});

let unused: Payee[] = [];
let deletes = 0;

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return {
    ...real,
    commands: {
      payeeUnusedList: () => Promise.resolve({ status: "ok", data: unused }),
      payeesDeleteUnused: () => {
        deletes += 1;
        const n = unused.length;
        unused = [];
        return Promise.resolve({ status: "ok", data: n });
      },
    },
  };
});

import DataCleanupModal from "./DataCleanupModal.svelte";
import { dialogState } from "../state/dialogs.svelte";
import { listsState } from "../state/lists.svelte";
import { runAction } from "../shell/actions";

beforeEach(() => {
  cleanup();
  unused = [payee(4, "Walm"), payee(5, "Walmrt", true)];
  deletes = 0;
  vi.spyOn(listsState, "loadPayees").mockResolvedValue();
});

const box = () => screen.getByRole("checkbox", { name: /Clean up unused payees/ });
const cleanUp = () => screen.getByRole("button", { name: "Clean up" });

describe("Edit > Data Cleanup (PAY-035)", () => {
  it("the Edit menu item opens it", () => {
    dialogState.dataCleanup = false;
    runAction("edit.data_cleanup");
    expect(dialogState.dataCleanup).toBe(true);
    dialogState.dataCleanup = false;
  });

  it("counts the unused payees; Clean up waits for a check", async () => {
    render(DataCleanupModal, { onclose: () => {} });
    await screen.findByText(/\(2\)/);
    expect((cleanUp() as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(box());
    expect((cleanUp() as HTMLButtonElement).disabled).toBe(false);
    expect(screen.getByText("This can't be undone.")).toBeTruthy();
  });

  it("Show… lists them, hidden ones marked", async () => {
    render(DataCleanupModal, { onclose: () => {} });
    await fireEvent.click(await screen.findByRole("button", { name: "Show…" }));
    const list = screen.getByRole("list", { name: "Unused payees" });
    expect(within(list).getAllByRole("listitem").map((li) => li.textContent?.trim())).toEqual(["Walm", "Walmrt (hidden)"]);
    await fireEvent.click(screen.getByRole("button", { name: "Hide" }));
    expect(screen.queryByRole("list", { name: "Unused payees" })).toBeNull();
  });

  it("Clean up deletes them, says how many, and stays open with (none)", async () => {
    const onclose = vi.fn();
    render(DataCleanupModal, { onclose });
    await screen.findByText(/\(2\)/);
    await fireEvent.click(box());
    await fireEvent.click(cleanUp());
    expect((await screen.findByRole("status")).textContent).toBe("Deleted 2 payees.");
    expect(deletes).toBe(1);
    await screen.findByText(/\(none\)/);
    expect((box() as HTMLInputElement).disabled).toBe(true);
    expect((cleanUp() as HTMLButtonElement).disabled).toBe(true);
    expect(listsState.loadPayees).toHaveBeenCalled();
    expect(onclose).not.toHaveBeenCalled();
  });

  it("with none unused, nothing can be checked", async () => {
    unused = [];
    render(DataCleanupModal, { onclose: () => {} });
    await screen.findByText(/\(none\)/);
    expect((box() as HTMLInputElement).disabled).toBe(true);
    expect(screen.queryByRole("button", { name: "Show…" })).toBeNull();
  });
});
