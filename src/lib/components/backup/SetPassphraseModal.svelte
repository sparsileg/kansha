<script lang="ts">
  // Set a passphrase… (SECU-015): encrypt a book that has none. Backups
  // already made stay readable by anyone.
  import { call, commands } from "../../api";
  import { attentionState } from "../../state/attention.svelte";
  import { bookState } from "../../state/book.svelte";
  import Modal from "../Modal.svelte";
  import PassphraseHint from "../PassphraseHint.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let passphrase = $state("");
  let again = $state("");

  const mismatch = $derived(again !== "" && passphrase !== again);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let done = $state(false);

  async function change(e: Event) {
    e.preventDefault();
    if (busy || passphrase.trim() === "" || passphrase !== again) return;
    busy = true;
    error = null;
    try {
      await call(commands.passphraseSet(passphrase));
      done = true;
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      passphrase = again = "";
      busy = false;
      // The book's kind and last backup; a late failure can leave it closed.
      attentionState.changed();
      await bookState.refresh();
    }
  }
</script>

<Modal help="backups/books-without-a-passphrase" title="Set a passphrase" {onclose}>
  {#if done}
    <p role="status">
      <strong>✓ Passphrase set.</strong> The book and the backups made from now on are encrypted. Older backups are
      not: anyone who can read them can read everything in them. Delete them when you no longer need them.
    </p>
    <div class="buttons"><button type="button" onclick={onclose}>Close</button></div>
  {:else}
    <form onsubmit={change}>
      <label><span>Passphrase</span><input type="password" bind:value={passphrase} autocomplete="new-password" /></label>
      <label><span>Again</span><input type="password" bind:value={again} autocomplete="new-password" /></label>
      <PassphraseHint text={passphrase} />
      {#if mismatch}<p class="msg" role="alert"><strong>The passphrases do not match.</strong></p>{/if}
      <p class="msg">
        <strong>⚠ This passphrase opens the book and every backup made from now on. If it is lost, they cannot be
          recovered.</strong>
        Record it durably now, for example in a password manager. It is typed each time Kansha starts.
      </p>
      <p class="msg">
        Older backups, and files imported earlier, stay as they are: anyone can still read them. The book is backed up
        first, also without a passphrase.
      </p>
      {#if error}<p class="msg" role="alert"><strong>{error}</strong></p>{/if}
      <div class="buttons">
        <button type="submit" disabled={busy || passphrase.trim() === "" || passphrase !== again}>{busy ? "Encrypting…" : "Set passphrase"}</button>
        <button type="button" onclick={onclose} disabled={busy}>Cancel</button>
      </div>
    </form>
  {/if}
</Modal>

<style>
  form {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 0.5rem 0.75rem;
    align-items: center;
  }
  label {
    display: contents;
  }
  label span {
    text-align: right;
  }
  .msg,
  .buttons {
    grid-column: 1 / -1;
    margin: 0;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
  }
</style>
