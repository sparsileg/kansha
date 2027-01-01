// The book's settings (SET-030 … SET-070), stored in the book by Rust
// (`settings_get` / `settings_set`), so they travel with the data and are
// restored with it. Theme and font size are per computer: theme.svelte.ts.
//
// Until a book opens, the defaults apply. A change applies at once; if
// saving fails, it still applies for this session and `error` says so.

import { call, commands } from "../api";
import type { Settings } from "../types/bindings";

export const DEFAULT_SETTINGS: Settings = {
  date_format: "mdy",
  week_start: "sunday",
  startup: "insights",
  integrity_at_startup: false,
  nav_items: null,
  account_panel_open: true,
  account_panel_side: "left",
  account_panel_width: 0,
  invest_views: null,
  stale_price_days: 7,
  default_lot_method: "fifo",
  price_download: false,
  currency_lookup: false,
  holdings_export_folder: null,
  holdings_export_auto: false,
  upcoming_days: 14,
  spending_rows: 10,
  trend_years: 1,
  trend_fitted: false,
  backup_folder: null,
  backup_keep_last: 10,
  backup_keep_months: 12,
  backup_timeout_minutes: 5,
  gray_reconciled: true,
  capitalize_names: false,
  suggest_payees_months: 0,
  first_split_category: null,
  budget_card: { budget: null, period: "month", list: "over", rows: 3, categories: [] },
  warn_out_of_date: true,
  warn_check_reuse: true,
  confirm_save_change: false,
  warn_uncategorized: true,
  account_bar_cents: true,
  entry_sound: false,
};

const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

class BookSettings {
  value = $state<Settings>({ ...DEFAULT_SETTINGS });
  error = $state<string | null>(null);
  /** The value is the book's own, not the defaults. */
  private read = false;

  async load(): Promise<void> {
    try {
      this.value = await call(commands.settingsGet());
      this.read = true;
      this.error = null;
    } catch (e) {
      this.read = false;
      this.error = message(e);
    }
  }

  /** Change some settings and store them. Resolves to the error message
   * when storing failed (the change still applies for this session). All
   * of them are stored together, so nothing is while the book's own could
   * not be read: they are read again first. */
  async update(patch: Partial<Settings>): Promise<string | null> {
    this.value = { ...this.value, ...patch };
    if (!this.read) {
      await this.load();
      if (!this.read) return this.error;
      this.value = { ...this.value, ...patch };
    }
    const next = this.value;
    try {
      this.value = await call(commands.settingsSet(next));
      this.error = null;
    } catch (e) {
      this.error = message(e);
    }
    return this.error;
  }

  /** Back to the defaults, as a book's own (tests). */
  reset() {
    this.value = { ...DEFAULT_SETTINGS };
    this.read = true;
    this.error = null;
  }
}

export const bookSettings = new BookSettings();
