import { describe, expect, it } from "vitest";
import type { ImportBatch } from "../../types/bindings";
import { rollbackQuestion } from "./rollback";

const batch = (over: Partial<ImportBatch>): ImportBatch => ({
  id: 1, source_file: "f", format: "qfx", status: "committed", created_at: "2026-12-01", committed_at: "2026-12-01",
  rolled_back_at: null, source_sha256: null, archive_path: null, txns: 3, in_review: 0, matched: 0, card: false,
  can_roll_back: true, blocked_by: null, ...over,
});

describe("rollbackQuestion", () => {
  it("speaks of Review entries for a card download only", () => {
    expect(rollbackQuestion(batch({ card: true, source_file: "card.qfx" }))).toContain("Review entries");
    // A Vanguard QFX (MIG-208) shares the format but deletes transactions.
    const q = rollbackQuestion(batch({ source_file: "vanguard.qfx" }));
    expect(q).not.toContain("Review entries");
    expect(q).toContain("3 transactions are deleted");
  });

  it("says that categories and splits chosen in Review entries go with a card download (#113)", () => {
    expect(rollbackQuestion(batch({ card: true }))).toContain("with the categories and splits chosen for them in Review entries");
  });

  it("names one transaction changed by hand and leaves out the list when none was", () => {
    const one = { batch: 1, edited: 1, examples: [{ txn: 4, date: "2026-03-02", payee: "Shop", account: "Card" }] };
    expect(rollbackQuestion(batch({}), one)).toMatch(/1 of them was changed by hand since, and those changes are lost too: .*Shop, Card\./);
    expect(rollbackQuestion(batch({}), { batch: 1, edited: 0, examples: [] })).not.toContain("by hand");
  });
});
