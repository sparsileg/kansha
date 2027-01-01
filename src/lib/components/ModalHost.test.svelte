<script lang="ts">
  // For Modal.test.ts: a page with a button, a dialog with a field, and
  // the Confirm dialog above both.
  import { confirmState } from "../state/confirm.svelte";
  import ConfirmDialog from "./ConfirmDialog.svelte";
  import Modal from "./Modal.svelte";

  let { fields = true }: { fields?: boolean } = $props();
  let open = $state(false);
  let working = $state(false);

  async function save() {
    working = true;
    await confirmState.ask("Save anyway?");
    working = false;
  }
</script>

<button type="button" onclick={() => (open = true)}>Open</button>
{#if open}
  <Modal title="Name" onclose={() => (open = false)}>
    {#if fields}<input aria-label="Name" />{/if}
    <button type="button" disabled={working} onclick={() => void save()}>Save</button>
    <button type="button" onclick={() => (open = false)}>Done</button>
  </Modal>
{/if}
<ConfirmDialog />
