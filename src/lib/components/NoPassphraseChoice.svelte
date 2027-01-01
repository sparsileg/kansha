<script lang="ts">
  // "No passphrase" for a new book (SECU-015): off until ticked, with what
  // it means beside it. Empty passphrase fields are never this choice.
  let { checked = $bindable() }: { checked: boolean } = $props();
</script>

<label><input type="checkbox" bind:checked /> No passphrase: do not encrypt this book</label>
{#if checked}
  <p role="status">
    <strong>⚠ Anyone who can read this book's files can read everything in it.</strong> The same goes for its backups,
    copies in a cloud folder included. Kansha opens the book without asking. You can set a passphrase later in Settings.
  </p>
{/if}

<style>
  label,
  p {
    display: block;
    margin: 0;
    grid-column: 1 / -1;
  }
</style>
