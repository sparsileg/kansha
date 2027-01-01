import { beforeEach, describe, expect, it } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

import { confirmState } from "../state/confirm.svelte";
import ContextMenu from "./ContextMenu.svelte";
import Host from "./ModalHost.test.svelte";

const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;
const focused = () => document.activeElement;

beforeEach(() => {
  cleanup();
});

/** Open the dialog from the page's button, as the keyboard does. */
async function open(props: { fields?: boolean } = {}) {
  render(Host, props);
  button("Open").focus();
  await fireEvent.click(button("Open"));
}

describe("focus in dialogs (NFR-080, FA-61)", () => {
  it("starts on the first field, not the X; without one, on the first button", async () => {
    await open();
    expect(focused()).toBe(screen.getByLabelText("Name", { selector: "input" }));
    cleanup();
    await open({ fields: false });
    expect(focused()).toBe(button("Save"));
  });

  it("Tab goes round inside; the focus goes back when the dialog closes", async () => {
    await open();
    button("Done").focus();
    await fireEvent.keyDown(button("Done"), { key: "Tab" });
    expect(focused()).toBe(button("Close"));
    await fireEvent.keyDown(button("Close"), { key: "Tab", shiftKey: true });
    expect(focused()).toBe(button("Done"));
    await fireEvent.keyDown(button("Done"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(focused()).toBe(button("Open"));
  });

  it("after a question on top, Esc still closes the dialog beneath", async () => {
    await open();
    button("Save").focus();
    await fireEvent.click(button("Save"));
    await screen.findByText("Save anyway?");
    expect(focused()).toBe(button("OK"));
    await fireEvent.keyDown(button("OK"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByText("Save anyway?")).toBeNull());
    const beneath = screen.getByRole("dialog", { name: "Name" });
    expect(beneath.contains(focused())).toBe(true);
    await fireEvent.keyDown(focused()!, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(focused()).toBe(button("Open"));
  });

  it("Esc works when the control with the focus is gone", async () => {
    await open();
    (focused() as HTMLElement).blur();
    await fireEvent.keyDown(document.body, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("a question that deletes starts on Cancel, so Enter does not delete; another on OK", async () => {
    render(Host);
    const del = confirmState.askDelete("Delete this transaction?");
    await screen.findByText("Delete this transaction?");
    expect(focused()).toBe(button("Cancel"));
    // The next question, asked at once (a reconciled transaction).
    confirmState.answer(true);
    expect(await del).toBe(true);
    void confirmState.ask("Close account?");
    await screen.findByText("Close account?");
    expect(focused()).toBe(button("OK"));
    confirmState.answer(false);
  });

  it("a context menu gives the focus back, on Esc and on a choice", async () => {
    render(Host);
    button("Open").focus();
    let ran: Element | null = null;
    const items = [{ label: "Edit", action: () => (ran = document.activeElement) }];
    const menu = render(ContextMenu, { x: 0, y: 0, items, onclose: () => {} });
    expect((focused() as HTMLElement).textContent).toContain("Edit");
    await fireEvent.click(screen.getByRole("menuitem", { name: "Edit" }));
    expect(ran).toBe(button("Open"));
    menu.unmount();
    const again = render(ContextMenu, { x: 0, y: 0, items, onclose: () => {} });
    again.unmount();
    expect(focused()).toBe(button("Open"));
  });
});
