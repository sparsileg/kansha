<script module lang="ts">
  /** Below this, a word on how short it is (SECU-030). Never refused. */
  export const SHORT_PASSPHRASE = 12;
</script>

<script lang="ts">
  // Under a new passphrase that is short: whoever gets a backup can try
  // passphrases without limit, and only its length stands in the way.
  let { text }: { text: string } = $props();
  const short = $derived(text.trim() !== "" && [...text.trim()].length < SHORT_PASSPHRASE);
</script>

{#if short}
  <p role="status">
    ⚠ This passphrase is short. Whoever gets hold of a backup can try as many as they like. Four or five words with
    spaces between them ({SHORT_PASSPHRASE} characters or more) are much harder to guess.
  </p>
{/if}

<style>
  p {
    margin: 0;
    grid-column: 1 / -1;
  }
</style>
