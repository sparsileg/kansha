import { describe, expect, it, vi } from "vitest";
import { ApiError, DECLINED, call, withConfirmation } from "./index";
import "../format/date";

const ok = <T>(data: T) => Promise.resolve({ status: "ok" as const, data });
const err = (kind: "invalid" | "confirmation_required", message: string) =>
  Promise.resolve({ status: "error" as const, error: { kind, message } });

describe("call", () => {
  it("returns data on ok", async () => {
    expect(await call(ok(5))).toBe(5);
  });

  it("throws ApiError carrying the kind", async () => {
    const e = (await call(err("invalid", "nope")).catch((x) => x)) as ApiError;
    expect(e).toBeInstanceOf(ApiError);
    expect(e.kind).toBe("invalid");
    expect(e.message).toBe("nope");
  });

  it("shows dates in the message in the user's format (SET-030)", async () => {
    const e = (await call(err("invalid", "no price on 2026-03-05")).catch((x) => x)) as ApiError;
    expect(e.message).toBe("no price on 03/05/2026");
  });
});

it("a value the command could not read gives the reason alone (FA-62)", async () => {
  const text = 'invalid args `fields` for command `security_update`: invalid rate "abc": not a number';
  const e = (await call(Promise.resolve({ status: "error" as const, error: text })).catch((x) => x)) as ApiError;
  expect(e.message).toBe('invalid rate "abc": not a number');
});

describe("withConfirmation", () => {
  it("repeats with confirmed=true after the user agrees", async () => {
    const run = vi.fn((c: boolean) =>
      c ? ok("done") : err("confirmation_required", "sure?"),
    );
    const ask = vi.fn(async () => true);
    expect(await withConfirmation(run, ask)).toBe("done");
    expect(ask).toHaveBeenCalledWith("sure?");
    expect(run.mock.calls).toEqual([[false], [true]]);
  });

  it("returns DECLINED and does not repeat when declined", async () => {
    const run = vi.fn(() => err("confirmation_required", "sure?"));
    expect(await withConfirmation(run, async () => false)).toBe(DECLINED);
    expect(run).toHaveBeenCalledTimes(1);
  });

  it("a successful command with no data is not a decline", async () => {
    expect(await withConfirmation(() => ok(null), async () => false)).toBeNull();
  });

  it("rethrows other errors without asking", async () => {
    const ask = vi.fn(async () => true);
    await expect(
      withConfirmation(() => err("invalid", "bad"), ask),
    ).rejects.toBeInstanceOf(ApiError);
    expect(ask).not.toHaveBeenCalled();
  });
});
