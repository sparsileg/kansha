import { describe, expect, it } from "vitest";
import type { ImportBatch } from "../../types/bindings";
import { rollbackQuestion } from "./rollback";

const batch = (over: Partial<ImportBatch>): ImportBatch => ({
  id: 1, source_file: "f", format: "qfx", status: "committed", created_at: "2026-12-01", committed_at: "2026-12-01",
  rolled_back_at: null, source_sha256: null, archive_path: null, txns: 3, in_review: 0, matched: 0, card: false,
  can_roll_back: true, ...over,
});

describe("rollbackQuestion", () => {
  it("speaks of Review entries for a card download only", () => {
    expect(rollbackQuestion(batch({ card: true, source_file: "card.qfx" }))).toContain("Review entries");
    // A Vanguard QFX (MIG-208) shares the format but deletes transactions.
    const q = rollbackQuestion(batch({ source_file: "vanguard.qfx" }));
    expect(q).not.toContain("Review entries");
    expect(q).toContain("3 transactions are deleted");
  });
});
