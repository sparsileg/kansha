// The words around rolling an import back (MIG-080), shared by the QIF,
// the Vanguard/Fidelity and the bank download windows: all list every
// past import.
import { formatCount } from "../../format/money";
import type { ImportBatch, RollbackResult } from "../../types/bindings";

/** The question before rolling `b` back. A CSV import may have updated register entries (#101). */
export function rollbackQuestion(b: ImportBatch): string {
  if (b.format === "ofx" || b.format === "qfx") {
    // A download's rows went to Review entries (MIG-207).
    // Matched rows (#107) leave the entries they matched, cleared as before.
    const matched = b.matched ? ` The ${formatCount(b.matched)} entries its rows matched stay, their cleared mark as it was before.` : "";
    return `Roll back the import of ${b.source_file}? Its rows leave Review entries, ${formatCount(b.in_review)} still waiting there, and the ${formatCount(b.txns)} transactions approved from them are deleted.${matched} The book is backed up first.`;
  }
  const what =
    b.format === "csv"
      ? "with the securities it created that nothing else uses; register entries it updated get their old figures back"
      : "with the accounts, categories, payees, tags, and securities it created that nothing else uses";
  return `Roll back the import of ${b.source_file}? Its ${formatCount(b.txns)} transactions are deleted, ${what}. The book is backed up first.`;
}

/** What a rollback did, restored register entries included (#101). */
export function rollbackDone(r: RollbackResult): string {
  const restored = r.restored ? `, ${formatCount(r.restored)} updated entries restored` : "";
  if (r.entries || r.matched) {
    const matched = r.matched ? `, ${formatCount(r.matched)} matched entries unmatched` : "";
    return `Rolled back: ${formatCount(r.entries)} rows removed from Review entries, ${formatCount(r.transactions)} approved transactions deleted${matched}.`;
  }
  return `Rolled back: ${formatCount(r.transactions)} transactions deleted${restored}; ${formatCount(r.removed)} created records removed, ${formatCount(r.kept)} kept (in use).`;
}
