// The words around rolling an import back (MIG-080), shared by the QIF
// and the Vanguard/Fidelity windows: both list every past import.
import type { ImportBatch, RollbackResult } from "../../types/bindings";

/** The question before rolling `b` back. A CSV import may have updated register entries (#101). */
export function rollbackQuestion(b: ImportBatch): string {
  const what =
    b.format === "csv"
      ? "with the securities it created that nothing else uses; register entries it updated get their old figures back"
      : "with the accounts, categories, payees, tags, and securities it created that nothing else uses";
  return `Roll back the import of ${b.source_file}? Its ${b.txns} transactions are deleted, ${what}. The book is backed up first.`;
}

/** What a rollback did, restored register entries included (#101). */
export function rollbackDone(r: RollbackResult): string {
  const restored = r.restored ? `, ${r.restored} updated entries restored` : "";
  return `Rolled back: ${r.transactions} transactions deleted${restored}; ${r.removed} created records removed, ${r.kept} kept (in use).`;
}
