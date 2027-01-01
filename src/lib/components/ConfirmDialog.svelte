<script lang="ts">
  import { confirmState } from "../state/confirm.svelte";
  import Modal from "./Modal.svelte";
</script>

{#key confirmState.asked}{#if confirmState.message !== null}
  <Modal title="Confirm" top onclose={() => confirmState.answer(false)}>
    <p>{confirmState.message}</p>
    <div class="row">
      {#if confirmState.choices.length}
        {#each confirmState.choices as c, i (c)}<button type="button" data-autofocus={(i === 0 && !confirmState.deletes) || undefined} onclick={() => confirmState.answer(c)}>{c}</button>{/each}
      {:else}
        <button type="button" data-autofocus={!confirmState.deletes || undefined} onclick={() => confirmState.answer(true)}>OK</button>
      {/if}
      <!-- When something is deleted, Enter must not do it. -->
      <button type="button" data-autofocus={confirmState.deletes || undefined} onclick={() => confirmState.answer(false)}>Cancel</button>
    </div>
  </Modal>
{/if}{/key}

<style>
  .row {
    display: flex;
    gap: 0.5rem;
    justify-content: flex-end;
  }
</style>
