// A promise-based confirmation dialog, rendered once in App.svelte. Feeds
// `withConfirmation` (api) and the UI's own "are you sure?" prompts.

class ConfirmState {
  message = $state<string | null>(null);
  /** Buttons for `choose`; empty means OK and Cancel. */
  choices = $state<string[]>([]);
  /** The question deletes something: the focus starts on Cancel. */
  deletes = $state(false);
  /** Counts the questions: each is its own dialog, with its own focus. */
  asked = $state(0);
  #resolve: ((choice: string | null) => void) | null = null;

  ask = async (message: string, deletes = false): Promise<boolean> => (await this.#open(message, [], deletes)) === "OK";

  /** [`ask`] before something is deleted, merged away, or dropped
   * unsaved: Enter answers Cancel. */
  askDelete = (message: string): Promise<boolean> => this.ask(message, true);

  /** One of `choices`, or null for Cancel (Esc, or closing the dialog). */
  choose = (message: string, choices: string[], deletes = false): Promise<string | null> => this.#open(message, choices, deletes);

  #open(message: string, choices: string[], deletes: boolean): Promise<string | null> {
    this.#resolve?.(null);
    this.asked++;
    this.deletes = deletes;
    this.message = message;
    this.choices = choices;
    return new Promise((resolve) => {
      this.#resolve = resolve;
    });
  }

  /** `true` is OK, `false` Cancel; a string is one of the choices. */
  answer(choice: boolean | string): void {
    const r = this.#resolve;
    this.#resolve = null;
    this.message = null;
    this.choices = [];
    r?.(choice === true ? "OK" : choice === false ? null : choice);
  }
}

export const confirmState = new ConfirmState();
