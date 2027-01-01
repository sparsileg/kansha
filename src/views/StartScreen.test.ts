import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";
import { tick } from "svelte";

vi.mock("../lib/api", async (orig) => {
  const real = await orig<typeof import("../lib/api")>();
  return {
    ...real,
    commands: {
      ...real.commands,
      bookRecent: () => Promise.resolve([]),
      appVersion: () => Promise.resolve("0.15.0"),
      schemaVersion: () => Promise.resolve(21),
      pickFolder: () => Promise.resolve("/chosen"),
      backupVerifyLatest: () => Promise.resolve({ status: "ok", data: null }),
      bookStatus: () => Promise.resolve({ status: "ok", data: null }),
      bookSetup: (...a: unknown[]) => {
        setups.push(a);
        return Promise.resolve({ status: "ok", data: null });
      },
      bookUnlock: (...a: unknown[]) => {
        unlocks.push(a);
        return Promise.resolve(
          a[1] === null
            ? { status: "error", error: { kind: "no_backup_folder", message: "there is no backup folder" } }
            : { status: "ok", data: null },
        );
      },
    },
  };
});

const setups = vi.hoisted(() => [] as unknown[][]);
const unlocks = vi.hoisted(() => [] as unknown[][]);
const sizes: string[] = [];
vi.mock("../lib/shell/windowsize", () => ({
  compactWindow: () => (sizes.push("compact"), Promise.resolve()),
  fullWindow: () => (sizes.push("full"), Promise.resolve()),
}));

import StartScreen from "./StartScreen.svelte";
import { bookState } from "../lib/state/book.svelte";
import type { BookState } from "../lib/types/bindings";

function status(state: BookState) {
  bookState.status = {
    state,
    open: false,
    no_passphrase: false,
    name: "import",
    db_path: "/books/import.db",
    folder: "/books",
    downloads: null,
  };
}

beforeEach(() => {
  cleanup();
  sizes.length = 0;
  setups.length = unlocks.length = 0;
});

describe("start screen", () => {
  it("shows the mark and what kansha means", () => {
    status("locked");
    render(StartScreen);
    expect(screen.getByRole("img", { name: /kansha/ })).toBeTruthy();
    expect(screen.getByText("Gratitude")).toBeTruthy();
  });

  it.each(["locked", "new", "key_missing", "unencrypted"] as const)("shows the app and schema versions (%s)", async (state) => {
    status(state);
    render(StartScreen);
    expect(await screen.findByText("Version 0.15.0 · Schema 21")).toBeTruthy();
  });

  it("asks for the passphrase in a compact window", async () => {
    status("locked");
    render(StartScreen);
    await tick();
    expect(sizes).toEqual(["compact"]);
    expect(screen.getByLabelText("Backup passphrase")).toBeTruthy();
  });

  it("grows the window for first-run setup", async () => {
    status("new");
    render(StartScreen);
    await tick();
    expect(sizes).toEqual(["full"]);
  });

  it("grows the window to create a new book from the passphrase screen", async () => {
    status("locked");
    render(StartScreen);
    await tick();
    screen.getByText("Create a new book…").click();
    await tick();
    expect(sizes).toEqual(["compact", "full"]);
  });

  // FA-26: Settings, where a folder is chosen, needs an open book.
  it("asks for a backup folder when an older book has none and there is no Downloads", async () => {
    status("locked");
    render(StartScreen);
    await fireEvent.input(screen.getByLabelText("Backup passphrase"), { target: { value: "right" } });
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    expect(await screen.findByText("Choose a backup folder.")).toBeTruthy();
    const open = screen.getByRole("button", { name: "Open" }) as HTMLButtonElement;
    expect(open.disabled).toBe(true);
    await fireEvent.click(screen.getByRole("button", { name: "Browse…" }));
    expect(await screen.findByText("/chosen")).toBeTruthy();
    await fireEvent.click(open);
    await waitFor(() => expect(unlocks).toEqual([["right", null], ["right", "/chosen"]]));
  });

  it("opens a book without a passphrase at once, and says why when it cannot (SECU-015)", async () => {
    status("unencrypted");
    bookState.status!.no_passphrase = true;
    render(StartScreen);
    expect(screen.queryByLabelText(/passphrase/i)).toBeNull();
    // An older book with nowhere to back it up: asked for, then opened.
    expect(await screen.findByText("Choose a backup folder.")).toBeTruthy();
    expect(unlocks).toEqual([[null, null]]);
    expect(screen.getByText("Open another book…")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "Browse…" }));
    await screen.findByText("/chosen");
    await fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => expect(unlocks).toEqual([[null, null], [null, "/chosen"]]));
  });

  it("asks about an unencrypted book nobody decided on, and takes no passphrase (SECU-015)", async () => {
    status("unencrypted");
    render(StartScreen);
    await tick();
    expect(unlocks).toEqual([]);
    expect((screen.getByRole("button", { name: "Encrypt book" }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByLabelText(/^No passphrase/));
    await fireEvent.click(screen.getByRole("button", { name: "Open book" }));
    await waitFor(() => expect(setups).toHaveLength(1));
    expect(setups[0][0]).toBeNull();
  });

  // FA-38: a hint, not a refusal.
  it("says a new passphrase is short, and still takes it", async () => {
    status("new");
    render(StartScreen);
    const [first, again] = [screen.getByLabelText("Passphrase"), screen.getByLabelText("Again")];
    await fireEvent.input(first, { target: { value: "short" } });
    await fireEvent.input(again, { target: { value: "short" } });
    expect(screen.getByText(/This passphrase is short/)).toBeTruthy();
    expect((screen.getByRole("button", { name: "Create book" }) as HTMLButtonElement).disabled).toBe(false);
    await fireEvent.input(first, { target: { value: "copper kettle" } });
    expect(screen.queryByText(/This passphrase is short/)).toBeNull();
  });
});
