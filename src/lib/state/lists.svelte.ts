// Reference data the whole UI reads: today, accounts and their balances,
// categories, tags. Loaded from IPC; all figures stay canonical strings.

import { call, commands } from "../api";
import type {
  AccountBar,
  Account,
  AccountBalance,
  AccountId,
  Category,
  CategoryId,
  Insight,
  SpendingCard,
  Payee,
  Tag,
  TagId,
  TaxLine,
  TaxLineId,
} from "../types/bindings";

class ListsState {
  /** The Rust clock's today (ISO); empty until `loadAll` finishes. */
  today = $state("");
  accounts = $state<Account[]>([]);
  balances = $state<AccountBalance[]>([]);
  /** Net worth today, from Rust, for the foot of the account list;
   * `null` until loaded or when it could not be. */
  netWorth = $state<string | null>(null);
  /** Each account list section's total, from Rust, by section id. */
  sectionTotals = $state<Record<string, string>>({});
  categories = $state<Category[]>([]);
  tags = $state<Tag[]>([]);
  payees = $state<Payee[]>([]);
  /** Tax form lines (CAT-050): built in, loaded once. */
  taxLines = $state<TaxLine[]>([]);
  /** Insights (INS-010), in tab order. */
  insights = $state<Insight[]>([]);
  /** Spending cards (CARD-060), by name. */
  spendingCards = $state<SpendingCard[]>([]);
  loaded = $state(false);
  error = $state<string | null>(null);

  accountById = $derived(new Map(this.accounts.map((a) => [a.id, a])));
  balanceById = $derived(new Map(this.balances.map((b) => [b.account, b])));
  categoryById = $derived(new Map(this.categories.map((c) => [c.id, c])));
  tagById = $derived(new Map(this.tags.map((t) => [t.id, t])));
  payeeById = $derived(new Map(this.payees.map((p) => [p.id, p])));

  /** An empty book: the shell offers "Load sample data" (D-130). */
  isEmptyBook = $derived(this.loaded && this.accounts.length === 0);

  account(id: AccountId): Account | undefined {
    return this.accountById.get(id);
  }
  balance(id: AccountId): AccountBalance | undefined {
    return this.balanceById.get(id);
  }
  category(id: CategoryId): Category | undefined {
    return this.categoryById.get(id);
  }
  tag(id: TagId): Tag | undefined {
    return this.tagById.get(id);
  }

  payee(id: number): Payee | undefined {
    return this.payeeById.get(id);
  }

  /** "Form: Line" for a tax line. */
  taxLineLabel(id: TaxLineId): string {
    const t = this.taxLines.find((x) => x.id === id);
    return t ? `${t.form}: ${t.line}` : "";
  }

  /** "Parent:Child" path, as the register's Category column shows it. */
  categoryPath(id: CategoryId): string {
    const names: string[] = [];
    for (let c = this.categoryById.get(id); c; ) {
      names.unshift(c.name);
      c = c.parent === null ? undefined : this.categoryById.get(c.parent);
    }
    return names.join(":");
  }

  /** The category and every subcategory under it, at any depth. */
  withSubcategories(id: CategoryId): CategoryId[] {
    const out = [id];
    for (let i = 0; i < out.length; i++) {
      for (const c of this.categories) if (c.parent === out[i]) out.push(c.id);
    }
    return out;
  }

  async loadAll(): Promise<void> {
    try {
      // Its figures can fail alone (amounts too large to add up); the
      // lists are still needed to find and correct them.
      const bar = this.readBar();
      const [today, accounts, categories, tags, payees, taxLines, insights, spendingCards] = await Promise.all([
        call(commands.today()),
        call(commands.accountList()),
        call(commands.categoryList()),
        call(commands.tagList()),
        call(commands.payeeList()),
        call(commands.taxLineList()),
        call(commands.insightList()),
        call(commands.spendingCardList()),
      ]);
      this.today = today;
      this.accounts = accounts;
      this.categories = categories;
      this.tags = tags;
      this.payees = payees;
      this.taxLines = taxLines;
      this.insights = insights;
      this.spendingCards = spendingCards;
      this.error = await bar;
    } catch (e) {
      this.error = e instanceof Error ? e.message : String(e);
    } finally {
      this.loaded = true;
    }
  }

  /** Ask for the date again: the window can stay open past midnight, and
   * the computer can sleep over it. A failed read keeps the old one. */
  async refreshToday(): Promise<void> {
    if (!this.loaded) return;
    try {
      const today = await call(commands.today());
      if (today !== this.today) this.today = today;
    } catch {
      /* asked again soon */
    }
  }

  async loadCategories(): Promise<void> {
    this.categories = await call(commands.categoryList());
  }

  /** The insights and the spending cards they can show. */
  async loadInsights(): Promise<void> {
    [this.insights, this.spendingCards] = await Promise.all([call(commands.insightList()), call(commands.spendingCardList())]);
  }

  async loadPayees(): Promise<void> {
    this.payees = await call(commands.payeeList());
  }

  /** The payees read again after a write that is already stored. A failed
   * read must not look like a failed save (a second Save would store it
   * twice), so it is a note to show, or null. */
  async refreshPayees(): Promise<string | null> {
    try {
      await this.loadPayees();
      return null;
    } catch (e) {
      return `Saved, but the payee list could not be read: ${e instanceof Error ? e.message : String(e)}`;
    }
  }

  /** After any ledger write: balances change, the lists do not. One
   * call brings the account bar's balances, section totals, and net
   * worth. */
  async loadBalances(): Promise<void> {
    this.error = (await this.readBar()) ?? this.error;
  }

  /** Read the account bar's figures; the message when they fail. */
  private async readBar(): Promise<string | null> {
    try {
      this.setBar(await call(commands.accountBar()));
      return null;
    } catch (e) {
      return e instanceof Error ? e.message : String(e);
    }
  }

  /** The account bar's figures (ACCT-230, ACCT-240). */
  private setBar(bar: AccountBar): void {
    this.balances = bar.balances;
    this.sectionTotals = Object.fromEntries(bar.section_totals.map((r) => [r.section, r.total]));
    this.netWorth = bar.net_worth;
  }
}

export const listsState = new ListsState();
