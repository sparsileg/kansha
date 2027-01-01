import { beforeEach, describe, expect, it, onTestFinished, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/svelte";

const ok = <T,>(data: T) => Promise.resolve({ status: "ok" as const, data });
const helpGuide = vi.hoisted(() => vi.fn());
const helpOpenGuide = vi.hoisted(() => vi.fn());

vi.mock("../lib/api", async (orig) => {
  const real = await orig<typeof import("../lib/api")>();
  return { ...real, commands: { helpGuide: () => helpGuide(), helpOpenGuide: () => helpOpenGuide() } };
});

import Guide from "./Guide.svelte";
import { guideFlags } from "../lib/guide/flags";
import { guideState } from "../lib/state/guide.svelte";
import { viewState } from "../lib/state/view.svelte";

const guide = {
  version: "1",
  chapters: [
    {
      id: "start", title: "Getting started", label: "1", appendix: false,
      html:
        '<h1 id="start">Getting started</h1><p>See <a href="#register/splits">Splits</a>.</p>' +
        '<figure class="shot"><img src="data:image/png;base64,AA==" alt=""><figcaption><p>The register</p></figcaption></figure>',
      sections: [{ id: "start", title: "Getting started", level: 1, text: "See Splits." }],
    },
    {
      id: "register", title: "The register", label: "2", appendix: false,
      html:
        '<h1 id="register">The register</h1><h2 id="register/splits">Splits</h2><p>A split divides one transaction.</p>' +
        '<p>Each split line divides more.</p><h2 id="register/transfers">Transfers</h2><p>A transfer divides nothing.</p>',
      sections: [
        { id: "register", title: "The register", level: 1, text: "" },
        { id: "register/splits", title: "Splits", level: 2, text: "A split divides one transaction. Each split line divides more." },
        { id: "register/transfers", title: "Transfers", level: 2, text: "A transfer divides nothing." },
      ],
    },
  ],
  terms: [],
  see: [],
};

beforeEach(() => {
  cleanup();
  vi.clearAllMocks();
  guideState.reset();
  viewState.reset();
  Element.prototype.scrollIntoView = vi.fn();
  helpGuide.mockImplementation(() => ok(guide));
});

describe("Guide view (#84, #85)", () => {
  it("shows the contents and the first chapter; a contents entry opens its chapter", async () => {
    viewState.navigate("guide");
    render(Guide);
    expect(await screen.findByRole("heading", { name: "Getting started" })).toBeTruthy();
    await fireEvent.click(screen.getByRole("button", { name: "2. The register" }));
    expect(viewState.params.section).toBe("register");
    expect(await screen.findByRole("heading", { name: "Splits" })).toBeTruthy();
  });

  it("a link in the guide opens its section; Back returns", async () => {
    viewState.navigate("guide");
    render(Guide);
    await fireEvent.click(await screen.findByRole("link", { name: "Splits" }));
    expect(viewState.params.section).toBe("register/splits");
    expect(await screen.findByRole("heading", { name: "Splits" })).toBeTruthy();
    viewState.back();
    expect(await screen.findByRole("heading", { name: "Getting started" })).toBeTruthy();
  });

  it("searches, lists matches, and marks the words in the section opened", async () => {
    viewState.navigate("guide");
    render(Guide);
    const box = await screen.findByRole("searchbox", { name: "Search the guide" });
    await fireEvent.input(box, { target: { value: "divides" } });
    await fireEvent.submit(box.closest("form")!);
    expect(viewState.params.q).toBe("divides");
    await screen.findByText(/2 matches for/);
    await fireEvent.click(screen.getByRole("button", { name: /The register › Splits/ }));
    expect(viewState.params).toEqual({ section: "register/splits", q: "divides" });
    const page = await screen.findByRole("heading", { name: "Splits" });
    const mark = page.parentElement!.querySelector("p mark");
    expect(mark?.textContent).toBe("divides");
  });

  it("says when nothing matches", async () => {
    viewState.navigate("guide", { q: "zebra" });
    render(Guide);
    expect(await screen.findByText(/No matches for/)).toBeTruthy();
  });

  it("without the guide in this build, offers the PDF", async () => {
    helpGuide.mockImplementation(() => ok(null));
    helpOpenGuide.mockImplementation(() => ok(null));
    viewState.navigate("guide");
    render(Guide);
    await fireEvent.click(await screen.findByRole("button", { name: "Open the PDF" }));
    expect(helpOpenGuide).toHaveBeenCalled();
    expect(screen.getByText("The User's Guide is not in this build.")).toBeTruthy();
  });
});

/** The page 300px high over 1000px of text, scrolled to `y` (700: the bottom). */
function sizePage(container: HTMLElement, y: number): HTMLElement {
  const page = container.querySelector<HTMLElement>(".page")!;
  page.getBoundingClientRect = () => ({ top: 0, bottom: 300 }) as DOMRect;
  Object.defineProperty(page, "scrollHeight", { value: 1000, configurable: true });
  Object.defineProperty(page, "clientHeight", { value: 300, configurable: true });
  page.scrollTop = y;
  Object.defineProperty(page, "scrollTop", { value: y, configurable: true, writable: true });
  return page;
}

function top(container: HTMLElement, id: string, y: number) {
  const el = [...container.querySelectorAll("[id]")].find((e) => e.id === id)!;
  el.getBoundingClientRect = () => ({ top: y }) as DOMRect;
}

describe("Guide view enhancements (#87–#92)", () => {
  it("Previous and Next chapter open the chapters beside; none at the ends (#89)", async () => {
    viewState.navigate("guide");
    render(Guide);
    await screen.findByRole("heading", { name: "Getting started" });
    expect(screen.queryByRole("button", { name: /Previous chapter/ })).toBeNull();
    await fireEvent.click(screen.getByRole("button", { name: "Next chapter: 2. The register ›" }));
    expect(viewState.params.section).toBe("register");
    expect(await screen.findByRole("button", { name: "‹ Previous chapter: 1. Getting started" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Next chapter/ })).toBeNull();
    viewState.back();
    expect(await screen.findByRole("heading", { name: "Getting started" })).toBeTruthy();
  });

  it("the contents marks the section scrolled to, with no history entry (#88)", async () => {
    viewState.navigate("guide", { section: "register" });
    const { container } = render(Guide);
    await screen.findByRole("heading", { name: "Transfers" });
    const entries = viewState.entries.length;
    const page = sizePage(container, 0);
    const toc = screen.getByRole("navigation", { name: "Contents" });
    const marked = () => within(toc).queryAllByRole("button").find((b) => b.getAttribute("aria-current") === "location")?.textContent;
    top(container, "register/splits", -200);
    top(container, "register/transfers", 5);
    // Scrolling the page moves the mark only once the reader scrolls.
    await fireEvent.scroll(page);
    expect(marked()).toBeUndefined();
    await fireEvent.wheel(page);
    await fireEvent.scroll(page);
    expect(marked()).toBe("Transfers");
    top(container, "register/transfers", 50);
    await fireEvent.scroll(page);
    expect(marked()).toBe("Splits");
    expect(viewState.entries.length).toBe(entries);
  });

  it("at the very bottom, the last section whose heading is on screen (#88)", async () => {
    viewState.navigate("guide", { section: "register" });
    const { container } = render(Guide);
    await screen.findByRole("heading", { name: "Transfers" });
    const page = sizePage(container, 700);
    top(container, "register/splits", -200);
    top(container, "register/transfers", 150);
    await fireEvent.wheel(page);
    await fireEvent.scroll(page);
    const toc = screen.getByRole("navigation", { name: "Contents" });
    expect(within(toc).getByRole("button", { name: "Transfers" }).getAttribute("aria-current")).toBe("location");
  });

  it("in the last screenful the reading line slides down, so no section is passed over (#88)", async () => {
    viewState.navigate("guide", { section: "register" });
    const { container } = render(Guide);
    await screen.findByRole("heading", { name: "Transfers" });
    const toc = screen.getByRole("navigation", { name: "Contents" });
    const marked = () => within(toc).queryAllByRole("button").find((b) => b.getAttribute("aria-current") === "location")?.textContent;
    top(container, "register/splits", 100);
    top(container, "register/transfers", 250);
    // 150px from the end: the line is half-way down (about 158px).
    const page = sizePage(container, 550);
    await fireEvent.wheel(page);
    await fireEvent.scroll(page);
    expect(marked()).toBe("Splits");
    sizePage(container, 700);
    await fireEvent.scroll(page);
    expect(marked()).toBe("Transfers");
  });

  it("a click in the text marks that section (#88)", async () => {
    viewState.navigate("guide", { section: "register" });
    render(Guide);
    const p = await screen.findByText("Each split line divides more.");
    await fireEvent.pointerDown(p);
    const toc = screen.getByRole("navigation", { name: "Contents" });
    expect(within(toc).getByRole("button", { name: "Splits" }).getAttribute("aria-current")).toBe("location");
  });

  it("a section clicked in the contents stays marked though it cannot reach the top (#88)", async () => {
    viewState.navigate("guide", { section: "register" });
    const { container } = render(Guide);
    await screen.findByRole("heading", { name: "Transfers" });
    const toc = screen.getByRole("navigation", { name: "Contents" });
    await fireEvent.click(within(toc).getByRole("button", { name: "Transfers" }));
    const page = sizePage(container, 400);
    top(container, "register/splits", -200);
    top(container, "register/transfers", 150);
    await fireEvent.scroll(page);
    expect(within(toc).getByRole("button", { name: "Transfers" }).getAttribute("aria-current")).toBe("location");
  });

  it("steps through the matches, then on to the next result, and back (#90)", async () => {
    viewState.navigate("guide", { section: "register/splits", q: "divides" });
    const { container } = render(Guide);
    expect(await screen.findByText("Match 1 of 2 · Result 1 of 2")).toBeTruthy();
    const now = () => container.querySelector(".doc mark.now");
    expect(now()?.closest("p")?.textContent).toBe("A split divides one transaction.");
    await fireEvent.click(screen.getByRole("button", { name: "Next match" }));
    expect(screen.getByText("Match 2 of 2 · Result 1 of 2")).toBeTruthy();
    expect(now()?.closest("p")?.textContent).toBe("Each split line divides more.");
    await fireEvent.click(screen.getByRole("button", { name: "Next match" }));
    expect(viewState.params.section).toBe("register/transfers");
    expect(await screen.findByText("Match 1 of 1 · Result 2 of 2")).toBeTruthy();
    expect(now()?.closest("p")?.textContent).toBe("A transfer divides nothing.");
    await fireEvent.click(screen.getByRole("button", { name: "Previous match" }));
    expect(await screen.findByText("Match 2 of 2 · Result 1 of 2")).toBeTruthy();
  });

  it("Enter with the same text steps; Shift+Enter steps back (#90)", async () => {
    viewState.navigate("guide", { section: "register/splits", q: "divides" });
    render(Guide);
    await screen.findByText("Match 1 of 2 · Result 1 of 2");
    const box = screen.getByRole("searchbox", { name: "Search the guide" });
    await fireEvent.submit(box.closest("form")!);
    expect(screen.getByText("Match 2 of 2 · Result 1 of 2")).toBeTruthy();
    await fireEvent.keyDown(box, { key: "Enter", shiftKey: true });
    expect(screen.getByText("Match 1 of 2 · Result 1 of 2")).toBeTruthy();
  });

  it("says what it searched for when a word was a typo (#92)", async () => {
    viewState.navigate("guide", { q: "divdes" });
    render(Guide);
    expect(await screen.findByText(/Showing results for/)).toBeTruthy();
    expect(screen.getByText("divides", { selector: "b" })).toBeTruthy();
  });

  it("with the zoom flag off, a click on a picture does nothing (#91)", async () => {
    viewState.navigate("guide");
    const { container } = render(Guide);
    await screen.findByRole("heading", { name: "Getting started" });
    expect(container.querySelector(".zoomable")).toBeNull();
    await fireEvent.click(container.querySelector(".doc figure.shot img")!);
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a picture opens full size; Escape closes it (#91)", async () => {
    guideFlags.zoom = true;
    onTestFinished(() => {
      guideFlags.zoom = false;
    });
    viewState.navigate("guide");
    const { container } = render(Guide);
    await screen.findByRole("heading", { name: "Getting started" });
    await fireEvent.click(container.querySelector(".doc figure.shot img")!);
    const dialog = await screen.findByRole("dialog", { name: "The register" });
    expect(dialog.querySelector("img")).toBeTruthy();
    // Sized to the picture, not the wide dialog width.
    expect(dialog.classList.contains("snug")).toBe(true);
    expect(dialog.classList.contains("fit")).toBe(false);
    await fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
