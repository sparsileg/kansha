<script lang="ts">
  // What in a backup's tables, views, and triggers is not as Kansha makes
  // it (INT-030): it could change figures by itself after a restore.
  import type { IntegrityReport } from "../../types/bindings";

  let { report }: { report: IntegrityReport } = $props();
  const found = $derived(report.issues.filter((i) => i.check === "schema"));
</script>

{#if found.length > 0}
  <p>Something other than Kansha changed how this book works. Use another backup if there is one:</p>
  <ul>
    {#each found as i, n (n)}<li>{i.detail}</li>{/each}
  </ul>
{/if}
