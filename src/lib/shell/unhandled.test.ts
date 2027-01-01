import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ApiError, call } from "../api";
import { statusState } from "../state/status.svelte";
import { showUnhandled } from "./unhandled";

type Listener = (reason: unknown) => void;
/** Node's, under vitest; the app's own types do not have it. */
const node = (globalThis as unknown as {
  process: {
    listeners(event: string): Listener[];
    removeAllListeners(event: string): void;
    on(event: string, l: Listener): void;
  };
}).process;

let stop = () => {};
// jsdom does not raise the event itself; Node does, on the node. Pass
// it on, as the webview would.
const pass = (reason: unknown) => {
  window.dispatchEvent(Object.assign(new Event("unhandledrejection"), { reason }));
};
/** Vitest's own listeners would fail the run for the rejection meant here. */
let others: Listener[] = [];

const settled = () => new Promise((r) => setTimeout(r, 0));
const refused = () => Promise.resolve({ status: "error" as const, error: { kind: "invalid" as const, message: "No such type." } });

beforeEach(() => {
  others = node.listeners("unhandledRejection");
  node.removeAllListeners("unhandledRejection");
  node.on("unhandledRejection", pass);
  vi.spyOn(console, "error").mockImplementation(() => {});
  statusState.clear();
  stop = showUnhandled(window);
});
afterEach(() => {
  stop();
  node.removeAllListeners("unhandledRejection");
  for (const l of others) node.on("unhandledRejection", l);
  statusState.clear();
  vi.restoreAllMocks();
});

describe("errors nobody waits for (#141)", () => {
  it("a command's error shows its own message as an alert", async () => {
    void call(refused());
    await settled();
    expect(statusState.message).toEqual({ text: "No such type.", kind: "alert" });
  });

  it("any other error shows plain words, and its detail in the console", async () => {
    const fault = new TypeError("x is undefined");
    void Promise.reject(fault);
    await settled();
    expect(statusState.message?.text).toMatch(/^Something went wrong/);
    expect(console.error).toHaveBeenCalledWith("not handled:", fault);
  });

  it("an error the screen handles does not appear a second time", async () => {
    let shown = "";
    void call(refused()).catch((e: unknown) => (shown = (e as ApiError).message));
    await settled();
    expect(shown).toBe("No such type.");
    expect(statusState.message).toBeNull();
  });
});
