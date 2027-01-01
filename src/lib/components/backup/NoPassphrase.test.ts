// Remove passphrase…, Set a passphrase…, and Verify backup… for a backup
// without one (SECU-015).
import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const calls = vi.hoisted(() => [] as unknown[][]);

vi.mock("../../api", async (orig) => {
  const real = await orig<typeof import("../../api")>();
  const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
  const manifest = {
    format: 1,
    created_at: "2026-12-29T10:00:00Z",
    app_version: "0.118.0",
    schema_version: 39,
    kind: "manual",
    book: "kansha",
    encrypted: false,
  };
  return {
    ...real,
    commands: {
      bookStatus: () => (calls.push(["status"]), ok(null)),
      passphraseSet: (p: string) => (calls.push(["set", p]), ok(null)),
      passphraseRemove: (p: string) => {
        calls.push(["remove", p]);
        return p === "right"
          ? ok(null)
          : Promise.resolve({
              status: "error" as const,
              error: { kind: "wrong_passphrase" as const, message: "the passphrase is not correct" },
            });
      },
      pickBackupFile: () => Promise.resolve("/b/kansha.zip"),
      backupManifest: () => ok(manifest),
      backupVerify: (...a: unknown[]) => (calls.push(["verify", ...a]), ok({ manifest, integrity: { issues: [] } })),
    },
  };
});

import RemovePassphraseModal from "./RemovePassphraseModal.svelte";
import SetPassphraseModal from "./SetPassphraseModal.svelte";
import VerifyBackupModal from "./VerifyBackupModal.svelte";

const type = (label: string, value: string) => fireEvent.input(screen.getByLabelText(label), { target: { value } });
const button = (name: string) => screen.getByRole("button", { name }) as HTMLButtonElement;

beforeEach(() => {
  cleanup();
  calls.length = 0;
});

describe("a book without a passphrase (SECU-015)", () => {
  it("removing warns, needs the current passphrase, and says older backups still need it", async () => {
    render(RemovePassphraseModal, { onclose: vi.fn() });
    expect(screen.getByText(/anyone who can read this book's files/)).toBeTruthy();
    expect(button("Remove passphrase").disabled).toBe(true);
    await type("Current passphrase", "wrong");
    await fireEvent.click(button("Remove passphrase"));
    expect(await screen.findByText("the passphrase is not correct")).toBeTruthy();
    await type("Current passphrase", "right");
    await fireEvent.click(button("Remove passphrase"));
    expect(await screen.findByText(/Older backups still need the passphrase/)).toBeTruthy();
    expect(calls).toEqual([["remove", "wrong"], ["status"], ["remove", "right"], ["status"]]);
  });

  it("setting needs it twice and says older backups stay readable", async () => {
    render(SetPassphraseModal, { onclose: vi.fn() });
    await type("Passphrase", "copper kettle");
    expect(button("Set passphrase").disabled).toBe(true);
    await type("Again", "copper");
    expect(screen.getByText("The passphrases do not match.")).toBeTruthy();
    await type("Again", "copper kettle");
    await fireEvent.click(button("Set passphrase"));
    expect(await screen.findByText(/anyone who can read them can read everything/)).toBeTruthy();
    expect(calls).toEqual([["set", "copper kettle"], ["status"]]);
  });

  it("verifying a backup without a passphrase asks for none", async () => {
    render(VerifyBackupModal, { onclose: vi.fn() });
    await fireEvent.click(button("Choose backup file…"));
    expect(await screen.findByText("This backup has no passphrase.")).toBeTruthy();
    expect(screen.queryByLabelText(/Passphrase/)).toBeNull();
    await fireEvent.click(button("Verify"));
    expect(await screen.findByText(/The backup opens and passes/)).toBeTruthy();
    expect(calls).toEqual([["verify", "/b/kansha.zip", null]]);
  });
});
