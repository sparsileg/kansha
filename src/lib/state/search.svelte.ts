// The search (UI-070): one window, so its results wait in the dock while
// the matches are looked at and changed. A new search replaces the one
// before; the history entry of each keeps its text, so Back returns to it.

import type { AccountId } from "../types/bindings";
import type { Entry, ViewParams } from "./view.svelte";
import { windowState } from "./windows.svelte";

export const SEARCH_WINDOW = "search";

/** A history entry that shows a search. */
export const isSearch = (e: Entry): boolean => e.view === "window" && e.params.q !== undefined;

export const searchName = (text: string): string => `Search "${text}"`;

class SearchState {
  text = $state("");
  /** The one account searched; null for all. */
  account = $state<AccountId | null>(null);
  /** Goes up when the book changed: the results are read again. */
  version = $state(0);
  /** How far down the results were scrolled. */
  scroll = 0;

  constructor() {
    windowState.register(SEARCH_WINDOW, {
      params: () => this.params(),
      keep: () => this.params(),
      reopen: (kept) => {
        this.restore(kept as ViewParams);
        return this.#window();
      },
    });
  }

  /** Search for `text`, in the search window. */
  open(text: string, account: AccountId | null = null): void {
    this.#set(text, account);
    this.version++;
    windowState.show(this.#window());
  }

  /** Back or Forward came to a search: the window shows that one. */
  restore(p: ViewParams): void {
    this.#set(p.q ?? "", p.account ?? null);
  }

  params(): ViewParams {
    return this.account === null ? { q: this.text } : { q: this.text, account: this.account };
  }

  #set(text: string, account: AccountId | null): void {
    if (text === this.text && account === this.account) return;
    this.text = text;
    this.account = account;
    this.scroll = 0;
  }

  #window(): number {
    const open = windowState.wins.find((w) => w.kind === SEARCH_WINDOW);
    return open?.id ?? windowState.add(SEARCH_WINDOW, () => searchName(this.text));
  }
}

export const searchState = new SearchState();
