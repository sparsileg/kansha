<script lang="ts">
  // Remove passphrase… (SECU-015): the book is not encrypted any more.
  // Backups already made still need the passphrase they were made with.
  import { call, commands } from "../../api";
  import { attentionState } from "../../state/attention.svelte";
  import { bookState } from "../../state/book.svelte";
  import Modal from "../Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let passphrase = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);
  let done = $state(false);

  async function change(e: Event) {
    e.preventDefault();
    if (busy || passphrase === "") return;
    busy = true;
    error = null;
    try {
      await call(commands.passphraseRemove(passphrase));
      done = true;
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      passphrase = "";
      busy = false;
      // The book's kind and last backup; a late failure can leave it closed.
      attentionState.changed();
      await bookState.refresh();
    }
  }
</script>

<Modal help="backups/books-without-a-passphrase" title="Remove passphrase" {onclose}>
  {#if done}
    <p role="status">
      <strong>✓ Passphrase removed.</strong> The book opens without asking, and backups made from now on are not
      encrypted. Older backups still need the passphrase they were made with: keep your record of it.
    </p>
    <div class="buttons"><button type="button" onclick={onclose}>Close</button></div>
  {:else}
    <form onsubmit={change}>
      <p class="msg">
        <strong>⚠ Without a passphrase, anyone who can read this book's files can read everything in it.</strong> The same
        goes for backups made from now on, copies in a cloud folder included.
      </p>
      <p class="msg">
        Older backups still need the passphrase they were made with. The book is backed up first. Files imported earlier
        stay as they are kept now.
      </p>
      <label><span>Current passphrase</span><input type="password" bind:value={passphrase} autocomplete="off" /></label>
      {#if error}<p class="msg" role="alert"><strong>{error}</strong></p>{/if}
      <div class="buttons">
        <button type="submit" disabled={busy || passphrase === ""}>{busy ? "Removing…" : "Remove passphrase"}</button>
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
