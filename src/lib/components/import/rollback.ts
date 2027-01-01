// The words around rolling an import back (MIG-080), shared by the QIF,
// the Vanguard/Fidelity and the bank download windows: all list every
// past import.
import { displayDate } from "../../format/date";
import { formatCount } from "../../format/money";
import { confirmState } from "../../state/confirm.svelte";
import type { ImportBatch, RollbackBlocker, RollbackCheck, RollbackResult } from "../../types/bindings";

/** The confirm button when the rollback loses changes made by hand (#113). */
export const LOSE_CHANGES = "Roll back and lose the changes";

/** The transactions changed by hand since the import (#113), up to five named. */
function editedText(c: RollbackCheck | null): string {
  if (!c || c.edited === 0) return "";
  const listed = c.examples.map((e) => `${displayDate(e.date)} ${e.payee || "(no payee)"}, ${e.account}`).join("; ");
  const more = c.edited > c.examples.length ? `; and ${formatCount(c.edited - c.examples.length)} more` : "";
  const n = c.edited === 1 ? "1 of them was" : `${formatCount(c.edited)} of them were`;
  return ` ${n} changed by hand since, and those changes are lost too: ${listed}${more}.`;
}

/** The question before rolling `b` back. A CSV import may have updated register entries (#101). */
export function rollbackQuestion(b: ImportBatch, check: RollbackCheck | null = null): string {
  const edited = editedText(check);
  if (b.card) {
    // A download's rows went to Review entries (MIG-207).
    // Matched rows (#107) leave the entries they matched, cleared as before.
    const matched = b.matched ? ` The ${formatCount(b.matched)} entries its rows matched stay, their cleared mark as it was before.` : "";
    return `Roll back the import of ${b.source_file}? Its rows leave Review entries, ${formatCount(b.in_review)} still waiting there, and the ${formatCount(b.txns)} transactions approved from them are deleted, with the categories and splits chosen for them in Review entries.${edited}${matched} The book is backed up first.`;
  }
  const what =
    b.format === "csv"
      ? "with the securities it created that nothing else uses; register entries it updated get their old figures back"
      : "with the accounts, categories, payees, tags, and securities it created that nothing else uses";
  return `Roll back the import of ${b.source_file}? Its ${formatCount(b.txns)} transactions are deleted, ${what}.${edited} The book is backed up first.`;
}

/** Ask before rolling `b` back; the button names the loss when there is one (#113). */
export async function confirmRollback(b: ImportBatch, check: RollbackCheck): Promise<boolean> {
  const q = rollbackQuestion(b, check);
  if (check.edited === 0) return confirmState.askDelete(q);
  return (await confirmState.choose(q, [LOSE_CHANGES], true)) === LOSE_CHANGES;
}

/** Why an older import cannot be rolled back yet (MIG-080, #114). */
export function blockedText(n: RollbackBlocker): string {
  const when = n.committed_at ? ` (${displayDate(n.committed_at.slice(0, 10))})` : "";
  return n.account
    ? `Roll back ${n.source_file}${when} first: it imported into ${n.account} after this one.`
    : `Roll back ${n.source_file}${when} first: it was imported after this one.`;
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
