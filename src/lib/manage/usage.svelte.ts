// The Used column of Tools > Payees, Categories, and Tags (#80): how many
// times each one is used, counted by Rust. Reloaded whenever the list it
// sits beside changes. Create it while a component initializes.
import type { Usage } from "../types/bindings";

export class UsageCounts {
  #counts = $state(new Map<number, number>());
  /** False until the first counts arrive: no row is marked unused yet. */
  loaded = $state(false);
  #fetch: () => Promise<Usage[]>;

  constructor(fetch: () => Promise<Usage[]>, watch: () => unknown) {
    this.#fetch = fetch;
    $effect(() => {
      watch();
      void this.reload();
    });
  }

  async reload(): Promise<void> {
    try {
      const list = await this.#fetch();
      this.#counts = new Map(list.map((u) => [u.id, u.used]));
      this.loaded = true;
    } catch {
      // The column keeps what it had; the list itself still works.
    }
  }

  /** Times `id` is used; one Rust didn't list is used 0 times. */
  used(id: number): number {
    return this.#counts.get(id) ?? 0;
  }
}

