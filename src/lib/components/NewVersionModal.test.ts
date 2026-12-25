import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/svelte";

const checkNewVersion = vi.fn();
const openUrl = vi.fn();
vi.mock("../api", async (orig) => ({
  ...(await orig<typeof import("../api")>()),
  commands: { checkNewVersion: () => checkNewVersion() },
}));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: (u: string) => openUrl(u) }));

import NewVersionModal from "./NewVersionModal.svelte";

const downloads = "https://github.com/sparsileg/kansha/releases/latest";
const answer = (newer: string | null) =>
  checkNewVersion.mockResolvedValue({ status: "ok", data: { current: "0.111.0", newer, downloads } });

beforeEach(() => {
  cleanup();
  checkNewVersion.mockReset();
  openUrl.mockReset();
});

describe("Help > Check for a New Version… (UI-077, #129)", () => {
  it("says when this is the latest, with nothing to open", async () => {
    answer(null);
    render(NewVersionModal, { onclose: () => {} });
    expect(await screen.findByText("You have the latest version, 0.111.0.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Open downloads page" })).toBeNull();
    expect(checkNewVersion).toHaveBeenCalledTimes(1);
  });

  it("names a newer version and opens the downloads page in the browser", async () => {
    answer("0.112.0");
    const onclose = vi.fn();
    render(NewVersionModal, { onclose });
    expect(await screen.findByText("Version 0.112.0 is available.")).toBeTruthy();
    expect(openUrl).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole("button", { name: "Open downloads page" }));
    await waitFor(() => expect(onclose).toHaveBeenCalled());
    expect(openUrl).toHaveBeenCalledWith(downloads);
  });

  it("no connection gives a plain message", async () => {
    checkNewVersion.mockResolvedValue({
      status: "error",
      error: { kind: "invalid", message: "Kansha could not reach GitHub. Check your internet connection and try again." },
    });
    render(NewVersionModal, { onclose: () => {} });
    expect((await screen.findByRole("alert")).textContent).toContain("could not reach GitHub");
    expect(screen.queryByText("Asking GitHub…")).toBeNull();
  });
});
