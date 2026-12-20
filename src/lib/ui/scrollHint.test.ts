import { describe, expect, it } from "vitest";
import { fadeMask, hiddenRows } from "./scrollHint";

const rows = (n: number, h = 20, start = 0) =>
  Array.from({ length: n }, (_, i) => ({ top: start + i * h, bottom: start + (i + 1) * h }));

describe("what a scrolling box hides", () => {
  it("nothing when everything fits", () => {
    expect(hiddenRows(rows(5), 0, 100)).toEqual({ above: 0, below: 0 });
  });

  it("rows past the bottom, a cut row included", () => {
    expect(hiddenRows(rows(10), 0, 110)).toEqual({ above: 0, below: 5 });
  });

  it("rows scrolled past the top", () => {
    expect(hiddenRows(rows(10), 60, 100)).toEqual({ above: 3, below: 2 });
  });

  it("at the end nothing is below", () => {
    expect(hiddenRows(rows(10), 100, 100)).toEqual({ above: 5, below: 0 });
  });
});

describe("rows fade out toward a hiding edge", () => {
  it("no mask when nothing is hidden", () => {
    expect(fadeMask({ above: 0, below: 0 }, 20, 10)).toEqual({});
  });

  it("fades the bottom only, scrollbar kept", () => {
    const m = fadeMask({ above: 0, below: 3 }, 20, 10);
    expect(m["mask-image"]).toContain("#000 calc(100% - 96px), transparent 100%");
    expect(m["mask-image"]).not.toContain("transparent 20px");
    expect(m["mask-size"]).toBe("calc(100% - 10px) 100%, 10px 100%");
  });

  it("fades in under the header when rows are above", () => {
    const m = fadeMask({ above: 2, below: 0 }, 20, 0, 30);
    expect(m["mask-image"]).toContain("#000 20px, transparent 20px, #000 50px");
    expect(m["mask-image"]).toContain("#000 100%");
  });
});
