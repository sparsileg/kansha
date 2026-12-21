// Panels: views that open as single windows, so they can wait in the dock
// (UI-040). Each kind has one window at most. Review entries (CLI-040) is
// one too: it is opened from File and by itself, not from the startup
// setting.

import { windowState } from "../state/windows.svelte";

export type PanelKind = "calendar" | "scheduled" | "accounts" | "reconcile" | "investments" | "review";

export const PANELS: Record<PanelKind, string> = {
  calendar: "Calendar",
  scheduled: "Reminders",
  accounts: "Accounts",
  reconcile: "Reconcile",
  investments: "Investments",
  review: "Review entries",
};

export function openPanel(kind: PanelKind): void {
  windowState.openSingle(kind, PANELS[kind]);
}

export const isPanel = (kind: string | null): kind is PanelKind => kind !== null && kind in PANELS;
