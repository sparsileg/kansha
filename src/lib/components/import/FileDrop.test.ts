import { fireEvent, render, screen } from "@testing-library/svelte";
import { describe, expect, it, vi } from "vitest";
import FileDrop from "./FileDrop.svelte";
import { droppedPaths } from "./dropped";

// Tauri's own drop events, as the app gets them.
type Drop = { payload: { type: string; paths: string[]; position: { x: number; y: number } } };
let native: ((e: Drop) => void) | null = null;
vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: (h: (e: Drop) => void) => {
      native = h;
      return Promise.resolve(() => (native = null));
    },
  }),
}));

// A stand-in DataTransfer: jsdom has none.
function data(files: File[], uris = ""): DataTransfer {
  return {
    files,
    types: files.length ? ["Files"] : ["text/uri-list"],
    getData: (t: string) => (t === "text/uri-list" ? uris : ""),
  } as unknown as DataTransfer;
}

describe("FileDrop", () => {
  it("names the file dropped and hands it on", async () => {
    const ondropfiles = vi.fn();
    render(FileDrop, { label: "Drop a file here", onchoose: () => {}, ondropfiles, ondroppaths: () => {} });
    const f = new File(["x"], "card.qfx");
    await fireEvent.drop(screen.getByRole("region", { name: "Drop a file here" }), { dataTransfer: data([f]) });
    expect(ondropfiles).toHaveBeenCalledWith([f]);
    expect(screen.getByRole("status").textContent).toContain("Dropped: card.qfx");
  });

  it("takes a drop of file links as paths", async () => {
    const ondroppaths = vi.fn();
    render(FileDrop, { label: "Drop a file here", onchoose: () => {}, ondropfiles: () => {}, ondroppaths });
    await fireEvent.drop(screen.getByRole("region", { name: "Drop a file here" }), {
      dataTransfer: data([], "file:///home/u/Downloads/My%20Card.qfx\r\n"),
    });
    expect(ondroppaths).toHaveBeenCalledWith(["/home/u/Downloads/My Card.qfx"]);
    expect(screen.getByRole("status").textContent).toContain("Dropped: My Card.qfx");
  });

  it("says so when a drop brings nothing it can read", async () => {
    const ondropfiles = vi.fn();
    render(FileDrop, { label: "Drop a file here", onchoose: () => {}, ondropfiles, ondroppaths: () => {} });
    await fireEvent.drop(screen.getByRole("region", { name: "Drop a file here" }), { dataTransfer: data([]) });
    expect(ondropfiles).not.toHaveBeenCalled();
    expect(screen.getByRole("status").textContent).toContain("no file Kansha can read");
  });
});

describe("FileDrop in the app", () => {
  it("takes the paths Tauri hands over for a drop on the area, and ignores one elsewhere", async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    try {
      const ondroppaths = vi.fn();
      render(FileDrop, { label: "Drop a file here", onchoose: () => {}, ondropfiles: () => {}, ondroppaths });
      const region = screen.getByRole("region", { name: "Drop a file here" });
      region.getBoundingClientRect = () => ({ left: 10, top: 10, right: 110, bottom: 60 }) as DOMRect;
      await vi.waitFor(() => expect(native).not.toBeNull());
      native!({ payload: { type: "drop", paths: ["/home/u/Downloads/card.ofx"], position: { x: 500, y: 500 } } });
      expect(ondroppaths).not.toHaveBeenCalled();
      native!({ payload: { type: "drop", paths: ["/home/u/Downloads/card.ofx"], position: { x: 50, y: 30 } } });
      expect(ondroppaths).toHaveBeenCalledWith(["/home/u/Downloads/card.ofx"]);
      expect((await screen.findByRole("status")).textContent).toContain("Dropped: card.ofx");
    } finally {
      delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    }
  });
});

describe("droppedPaths", () => {
  it("drops the leading slash of a Windows path", () => {
    expect(droppedPaths(data([], "file:///C:/Users/u/a.ofx"))).toEqual(["C:/Users/u/a.ofx"]);
  });
});
