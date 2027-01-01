<script lang="ts">
  // File > Import > Entries… (CLI-030): a file of entries saved from
  // email, Signal, or a chat app, dropped here or chosen in the system
  // picker. Received entries go to Review Entries (CLI-040), which opens;
  // this window closes. A refused file says why and stays open.
  import Modal from "../Modal.svelte";
  import FileDrop from "../import/FileDrop.svelte";
  import { entriesState } from "../../state/entries.svelte";

  let { onclose }: { onclose: () => void } = $props();
  let busy = $state(false);

  async function take(receive: () => Promise<boolean>) {
    busy = true;
    try {
      if (await receive()) onclose();
    } finally {
      busy = false;
    }
  }
</script>

<Modal help="command-line/entry-files" title="Import entries" {onclose}>
  <div class="imp">
    <p class="note">
      A file of entries (<code>kansha-entries 1</code>) from a script or another computer. The entries wait in Review Entries; nothing
      reaches a register until you approve it.
    </p>
    <FileDrop
      label="Drop a file of entries here"
      disabled={busy}
      onchoose={() => void take(() => entriesState.importFile())}
      ondropfiles={(f) => void take(() => entriesState.importDropped(f[0]))}
      ondroppaths={(p) => void take(() => entriesState.importPath(p[0]))}
    />
    <div class="row">
      <button type="button" onclick={onclose}>Close</button>
    </div>
  </div>
</Modal>

<style>
  .imp {
    display: grid;
    gap: 0.5rem;
  }
  .row {
    display: flex;
    gap: 0.5rem;
  }
</style>
