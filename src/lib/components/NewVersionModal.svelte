<script lang="ts">
  // Help > Check for a New Version… (UI-077, #129): asks GitHub once,
  // when opened, and says whether a newer Kansha is out. Installs
  // nothing: the button opens the downloads page in the browser.
  import { onMount } from "svelte";
  import Modal from "./Modal.svelte";
  import { call, commands } from "../api";
  import type { VersionCheck } from "../types/bindings";

  let { onclose }: { onclose: () => void } = $props();

  let found = $state<VersionCheck | null>(null);
  let error = $state<string | null>(null);

  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

  onMount(async () => {
    try {
      found = await call(commands.checkNewVersion());
    } catch (e) {
      error = message(e);
    }
  });

  async function openDownloads() {
    if (!found) return;
    try {
      const { openUrl } = await import("@tauri-apps/plugin-opener");
      await openUrl(found.downloads);
      onclose();
    } catch {
      error = `No browser opened. The downloads page is ${found.downloads}`;
    }
  }
</script>

<Modal help="introduction/new-versions" title="Check for a new version" {onclose}>
  <div role="status">
    {#if found?.newer}
      <p><strong>Version {found.newer} is available.</strong> You have {found.current}.</p>
      <p>Kansha doesn't install it for you. The downloads page opens in your browser.</p>
    {:else if found}
      <p>You have the latest version, {found.current}.</p>
    {:else if !error}
      <p>Asking GitHub…</p>
    {/if}
  </div>
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <p class="buttons">
    <button type="button" onclick={onclose}>Close</button>
    {#if found?.newer}<button type="button" onclick={openDownloads}>Open downloads page</button>{/if}
  </p>
</Modal>

<style>
  .err {
    color: var(--bad);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-bottom: 0;
  }
</style>
