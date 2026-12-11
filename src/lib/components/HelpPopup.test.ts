import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });
const helpGuide = vi.hoisted(() => vi.fn());

vi.mock("../api", async (orig) => {
  const real = await orig<typeof import("../api")>();
  return { ...real, commands: { helpGuide: () => helpGuide() } };
});

import HelpPopup from "./HelpPopup.svelte";
import { guideState } from "../state/guide.svelte";
import { helpPopup } from "../state/helpPopup.svelte";
import { viewState } from "../state/view.svelte";

const guide = {
  version: "1",
  chapters: [
    {
      id: "register", title: "The register", label: "2", appendix: false,
      html:
        '<h1 id="register">The register</h1><p>Intro.</p>' +
        '<h2 id="register/splits">Splits</h2><p>A split divides one transaction. See <a href="#register/transfers">Transfers</a>.</p>' +
        '<h2 id="register/transfers">Transfers</h2><p>A transfer moves money.</p>',
      sections: [
        { id: "register", title: "The register", level: 1, text: "" },
        { id: "register/splits", title: "Splits", level: 2, text: "" },
        { id: "register/transfers", title: "Transfers", level: 2, text: "" },
      ],
    },
  ],
  terms: [],
  see: [],
};

beforeEach(() => {
  cleanup();
  guideState.reset();
  viewState.reset();
  helpPopup.close();
  helpGuide.mockImplementation(() => ok(guide));
});

describe("the help popup (#86)", () => {
  it("shows only the section asked for, titled by it", async () => {
    helpPopup.open("register/splits", false);
    render(HelpPopup);
    expect(await screen.findByText(/A split divides one transaction/)).toBeTruthy();
    expect(screen.getByRole("dialog", { name: "Splits" })).toBeTruthy();
    expect(screen.queryByText("A transfer moves money.")).toBeNull();
    expect(screen.queryByText("Intro.")).toBeNull();
  });

  it("a link moves within it; Back returns; the view does not move", async () => {
    viewState.navigate("manage", { tab: "tags" });
    helpPopup.open("register/splits", false);
    render(HelpPopup);
    await fireEvent.click(await screen.findByRole("link", { name: "Transfers" }));
    expect(await screen.findByText("A transfer moves money.")).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "‹ Back" }));
    expect(await screen.findByText(/A split divides one transaction/)).toBeTruthy();
    expect(viewState.current).toBe("manage");
  });

  it("Escape closes it, giving the focus back; the view and history stay", async () => {
    const input = document.createElement("input");
    document.body.append(input);
    input.focus();
    viewState.navigate("settings");
    const entries = viewState.entries.length;
    helpPopup.open("register/splits", true);
    render(HelpPopup);
    await screen.findByText(/A split divides one transaction/);
    await fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(helpPopup.isOpen).toBe(false);
    expect(document.activeElement).toBe(input);
    expect(viewState.current).toBe("settings");
    expect(viewState.entries.length).toBe(entries);
    input.remove();
  });

  it("Escape closes it with the focus outside it, the dialog under it staying", async () => {
    const under = vi.fn();
    const input = document.createElement("input");
    input.addEventListener("keydown", under);
    document.body.append(input);
    helpPopup.open("register/splits", true);
    render(HelpPopup);
    await screen.findByText(/A split divides one transaction/);
    input.focus();
    await fireEvent.keyDown(input, { key: "Escape" });
    expect(helpPopup.isOpen).toBe(false);
    expect(under).not.toHaveBeenCalled();
    input.remove();
  });

  it("Open in the User's Guide goes to the Guide view there; not over a dialog", async () => {
    helpPopup.open("register/splits", true);
    const { unmount } = render(HelpPopup);
    await screen.findByText(/A split divides one transaction/);
    expect(screen.queryByRole("button", { name: "Open in the User's Guide" })).toBeNull();
    unmount();
    helpPopup.open("register/splits", false);
    render(HelpPopup);
    await fireEvent.click(await screen.findByRole("button", { name: "Open in the User's Guide" }));
    expect(helpPopup.isOpen).toBe(false);
    expect(viewState.current).toBe("guide");
    expect(viewState.params.section).toBe("register/splits");
  });
});
