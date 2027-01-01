// The help popup (#86): F1 shows the guide section for where you are,
// over whatever is open. Its own short trail of sections (links moved
// along), forgotten when it closes; the view's history is untouched.

class HelpPopupState {
  /** The sections shown, the last now; empty when closed. */
  trail = $state<string[]>([]);
  /** Opened over a dialog: no way out to the Guide view from here. */
  overDialog = $state(false);
  /** What had the focus, given back on closing. */
  #from: HTMLElement | null = null;

  get section(): string | null {
    return this.trail.at(-1) ?? null;
  }
  get isOpen(): boolean {
    return this.trail.length > 0;
  }

  open(section: string, overDialog: boolean) {
    this.#from = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.trail = [section];
    this.overDialog = overDialog;
  }

  /** A link in the popup: the section it names, in the popup. */
  go(section: string) {
    if (section !== this.section) this.trail = [...this.trail, section];
  }

  back() {
    if (this.trail.length > 1) this.trail = this.trail.slice(0, -1);
  }

  close() {
    this.trail = [];
    const from = this.#from;
    this.#from = null;
    from?.focus();
  }
}

export const helpPopup = new HelpPopupState();
