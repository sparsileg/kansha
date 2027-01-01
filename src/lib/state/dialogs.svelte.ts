// Which modal dialogs are open. Rendered once in App.svelte.

import type { Account, AccountId, IntegrityReport, ScheduleFields, ScheduleId } from "../types/bindings";

class DialogState {
  /** `undefined` closed; `null` new account; an account to edit. */
  account = $state<Account | null | undefined>(undefined);
  /** Transaction or account whose audit history is shown (AUD-020). */
  history = $state<{ entity: "txn" | "account"; id: number } | null>(null);
  integrity = $state(false);
  /** The result an automatic check already has, shown without running
   * again; `null` for File > Integrity Check, which runs its own. */
  integrityReport = $state<IntegrityReport | null>(null);
  settings = $state(false);
  /** Help > About Kansha. */
  about = $state(false);
  /** Help > Check for a New Version… (UI-077). */
  newVersion = $state(false);
  /** File > New… (a named book). */
  newBook = $state(false);
  /** Edit > Find/Replace… (REG-170). */
  findReplace = $state(false);
  /** Edit > Data Cleanup… (PAY-035). */
  dataCleanup = $state(false);
  /** File > Rename Book…. */
  renameBook = $state(false);
  /** File > Restore… (BAK-070). */
  restore = $state(false);
  /** Settings > Verify backup… (BAK-080). */
  verify = $state(false);
  /** Settings > Change backup passphrase… (SECU-040). */
  passphrase = $state(false);
  /** Settings > Remove passphrase… (SECU-015). */
  removePassphrase = $state(false);
  /** Settings > Set a passphrase… (SECU-015). */
  setPassphrase = $state(false);
  /** Settings > Show database key… (SECU-020). */
  dbKey = $state(false);
  /** File > Import > Prices… (PRC-030). */
  priceImport = $state(false);
  /** File > Import > QIF… (Quicken QIF, MIG). */
  qifImport = $state(false);
  /** File > Import > Vanguard or Fidelity… (MIG-205, MIG-206). */
  vanguardImport = $state(false);
  /** File > Import > Bank or Card (OFX/QFX)… (MIG-207). */
  bankImport = $state(false);
  /** File > Import > Entries… (CLI-030). */
  entriesImport = $state(false);
  /** File > Export > Investment Transactions (CSV)… (INV-080). */
  investmentExport = $state(false);
  /** File > Export > All Transactions (CSV)… (RPT-055). */
  allExport = $state(false);
  /** The Navigation Bar dialog (which buttons, in what order). */
  navbar = $state(false);
  /** Due, overdue, and auto-entered items (REC-130, REC-070). */
  due = $state(false);
  /** Schedule form: `id` set when editing; `fields` seeds a new one
   * ("Schedule this", a calendar day). `undefined` closed. */
  schedule = $state<{ id: ScheduleId | null; fields: ScheduleFields | null; start: string | null } | undefined>(undefined);

  /** The loan screen for a Loan/Mortgage account (LOAN-010). */
  loan = $state<AccountId | undefined>(undefined);

  newSchedule(start: string | null = null, fields: ScheduleFields | null = null) {
    this.schedule = { id: null, fields, start };
  }
  editSchedule(id: ScheduleId, fields: ScheduleFields) {
    this.schedule = { id, fields, start: null };
  }

  newAccount() {
    this.account = null;
  }
  editAccount(a: Account) {
    this.account = a;
  }
  closeAccount() {
    this.account = undefined;
  }
}

export const dialogState = new DialogState();
