import { expect, it } from "vitest";
import { best } from "./longest";

it("picks what sorting everything picks, equal scores included", () => {
  // A small generator, the same every run.
  let seed = 7;
  const next = () => (seed = (seed * 1103515245 + 12345) % 2147483648);
  for (let round = 0; round < 200; round++) {
    const items = Array.from({ length: next() % 40 }, (_, id) => ({ id, size: next() % 6 }));
    const sorted = [...items].sort((a, b) => b.size - a.size).slice(0, 5);
    expect(best(items, 5, (x) => x.size)).toEqual(sorted);
  }
});
