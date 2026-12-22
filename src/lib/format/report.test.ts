import { describe, expect, it } from "vitest";
import type { Column } from "../types/bindings";
import { columnHeading } from "./report";

describe("columnHeading (BUD-090)", () => {
  const col = (id: string, label: string): Column => ({ id, label, kind: "money", from: null, to: null });

  it("puts a budget column's period on its own line", () => {
    expect(columnHeading(col("p3_budget", "Oct 2026 so far: Budget"))).toEqual(["Oct 2026 so far", "Budget"]);
    expect(columnHeading(col("p0_actual", "Actual so far"))).toEqual(["Actual so far"]);
  });

  it("leaves other labels alone", () => {
    expect(columnHeading(col("tag", "Trip: Work"))).toEqual(["Trip: Work"]);
  });
});
