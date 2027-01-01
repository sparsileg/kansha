<script lang="ts">
  // Verify backup… (BAK-080): decrypt a backup with its passphrase, if it
  // has one, and run the integrity check on its database. Nothing is changed; a clean
  // result for one of this book's backups is recorded as the last full
  // verification.
  import { call, commands } from "../../api";
  import type { Manifest, VerifyResult } from "../../types/bindings";
  import Modal from "../Modal.svelte";
  import { madeBy } from "./madeby";
  import SchemaIssues from "./SchemaIssues.svelte";

  let { onclose, start = null }: { onclose: () => void; start?: string | null } = $props();

  let path = $state("");
  let manifest = $state<Manifest | null>(null);
  /** Made without a passphrase (SECU-015). */
  const plain = $derived(manifest?.encrypted === false);
  let passphrase = $state("");
  let result = $state<VerifyResult | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  async function choose() {
    const picked = await commands.pickBackupFile(start);
    if (picked !== null) {
      path = picked;
      manifest = null;
      result = null;
      error = null;
      try {
        manifest = await call(commands.backupManifest(path));
      } catch (err) {
        error = err instanceof Error ? err.message : String(err);
      }
    }
  }

  async function verify(e: Event) {
    e.preventDefault();
    busy = true;
    error = null;
    result = null;
    try {
      result = await call(commands.backupVerify(path, plain ? null : passphrase));
      passphrase = "";
    } catch (err) {
      error = err instanceof Error ? err.message : String(err);
    } finally {
      busy = false;
    }
  }
</script>

<Modal help="backups/backup-tools" title="Verify backup" {onclose}>
  <p class="row">
    <button type="button" onclick={choose}>Choose backup file…</button>
    {#if path}<span class="path">{path}</span>{/if}
  </p>
  {#if manifest}
    <form onsubmit={verify}>
      {#if plain}
        <span>This backup has no passphrase.</span>
      {:else}
        <label>
          Passphrase this backup was made with
          <input type="password" bind:value={passphrase} autocomplete="off" />
        </label>
      {/if}
      <button type="submit" disabled={busy || (!plain && passphrase === "")}>{busy ? "Checking…" : "Verify"}</button>
    </form>
  {/if}
  {#if result}
    {#if result.integrity.issues.length === 0}
      <p role="status"><strong>✓ The backup opens and passes the integrity check.</strong></p>
    {:else}
      <p role="alert">
        <strong>⚠ The backup opens, but its integrity check found {result.integrity.issues.length} problem(s).</strong>
      </p>
      <SchemaIssues report={result.integrity} />
    {/if}
    <p>Made {result.manifest.created_at} by Kansha {madeBy(result.manifest)}.</p>
  {/if}
  {#if error}<p role="alert"><strong>{error}</strong></p>{/if}
  <div class="buttons"><button type="button" onclick={onclose}>Close</button></div>
</Modal>

<style>
  .row {
    display: flex;
    gap: 0.5rem;
    align-items: center;
    flex-wrap: wrap;
  }
  .path {
    font-family: monospace;
    word-break: break-all;
  }
  form {
    display: flex;
    gap: 0.5rem;
    align-items: end;
    flex-wrap: wrap;
  }
  form label {
    display: flex;
    flex-direction: column;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
  }
</style>
