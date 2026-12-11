// The User's Guide inside the app (UI-048, #84): read once from the
// bundled JSON, then kept.

import { call, commands } from "../api";
import type { Guide } from "../types/bindings";

class GuideState {
  /** `undefined` until read; `null` when this build has no guide. */
  guide = $state<Guide | null | undefined>(undefined);
  error = $state<string | null>(null);
  #loading: Promise<void> | null = null;

  load(): Promise<void> {
    if (this.guide !== undefined) return Promise.resolve();
    this.#loading ??= call(commands.helpGuide()).then(
      (g) => {
        this.guide = g;
        this.error = null;
      },
      (e) => {
        this.error = e instanceof Error ? e.message : String(e);
        this.#loading = null;
      },
    );
    return this.#loading;
  }

  /** Forget it (tests). */
  reset() {
    this.guide = undefined;
    this.error = null;
    this.#loading = null;
  }
}

export const guideState = new GuideState();
