// The tour (UI-076, #62): which step shows, and the way back to where
// the user was. Nothing about it is saved.

import { STEPS, type TourStep } from "../tour/steps";
import { registerState } from "./register.svelte";
import { viewState, type Entry } from "./view.svelte";
import { windowState } from "./windows.svelte";

interface Start {
  entries: Entry[];
  index: number;
  register: number | null;
  /** The windows open then; the tour closes the one it opened. */
  windows: number[];
  focus: HTMLElement | null;
}

class TourState {
  /** The step showing; `null` when there is no tour. */
  index = $state<number | null>(null);
  #start: Start | null = null;

  get step(): TourStep | null {
    return this.index === null ? null : STEPS[this.index];
  }
  get isOpen(): boolean {
    return this.index !== null;
  }
  get isLast(): boolean {
    return this.index === STEPS.length - 1;
  }

  start(): void {
    if (this.isOpen) return;
    this.#start = {
      entries: $state.snapshot(viewState.entries) as Entry[],
      index: viewState.index,
      register: registerState.accountId,
      windows: windowState.wins.map((w) => w.id),
      focus: document.activeElement instanceof HTMLElement ? document.activeElement : null,
    };
    this.index = 0;
  }

  async #go(i: number): Promise<void> {
    this.index = i;
    await STEPS[i].show?.();
  }

  async next(): Promise<void> {
    if (this.index === null) return;
    if (this.isLast) await this.end();
    else await this.#go(this.index + 1);
  }

  async back(): Promise<void> {
    if (this.index !== null && this.index > 0) await this.#go(this.index - 1);
  }

  /** Done, Skip, or Esc: back to the screen the tour started from, its
   * Back and Forward history too. */
  async end(): Promise<void> {
    const s = this.#start;
    this.index = null;
    this.#start = null;
    if (!s) return;
    for (const w of windowState.wins.filter((w) => w.kind === "investments" && !s.windows.includes(w.id))) {
      await windowState.close(w.id);
    }
    viewState.entries = s.entries;
    viewState.index = s.index;
    if (s.register !== null && s.register !== registerState.accountId) await registerState.open(s.register);
    if (s.focus?.isConnected) s.focus.focus();
  }

  /** A guide link: the tour is over; Back returns to where it began. */
  async openGuide(section: string): Promise<void> {
    await this.end();
    viewState.navigate("guide", { section });
  }
}

export const tourState = new TourState();
