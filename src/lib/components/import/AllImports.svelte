<script lang="ts">
  // All imports, QIF and Vanguard or Fidelity alike (MIG-080), newest
  // first. An import can be rolled back unless a newer one still in
  // place imported into the same accounts; Rust says which, and names
  // the newer one (#114). The ten newest show until Show all is clicked.
  import type { ImportBatch } from "../../types/bindings";
  import { blockedText } from "./rollback";

  let {
    batches,
    busy,
    rolledBack,
    onrollback,
    onback,
  }: {
    batches: ImportBatch[];
    busy: boolean;
    rolledBack: string | null;
    onrollback: (b: ImportBatch) => void;
    onback: () => void;
  } = $props();

  const SHOWN = 10;
  let all = $state(false);
  const shown = $derived(all ? batches : batches.slice(0, SHOWN));
</script>

{#if batches.length === 0}<p>None yet.</p>{/if}
<div class="scroll">
  <table>
    <thead><tr><th>#</th><th>File</th><th>Status</th><th>Imported</th><th class="num">Transactions</th><th></th></tr></thead>
    <tbody>
      {#each shown as b (b.id)}
        <tr>
          <td>{b.id}</td><td>{b.source_file}</td><td>{b.status.replace("_", " ")}</td>
          <td>{b.committed_at ?? b.created_at}</td><td class="num">{b.txns}</td>
          <td>
            {#if b.can_roll_back}
              <button type="button" onclick={() => onrollback(b)} disabled={busy}>Roll back…</button>
            {:else if b.blocked_by}
              <span class="note">{blockedText(b.blocked_by)}</span>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
{#if batches.length > SHOWN && !all}
  <p><button type="button" onclick={() => (all = true)}>Show all {batches.length} imports</button></p>
{/if}
<p class="note">An import can be rolled back unless a newer one imported into the same accounts; roll that one back first.</p>
{#if rolledBack}<p role="status">✓ {rolledBack}</p>{/if}
<div class="buttons"><button type="button" onclick={onback}>Back</button></div>

<style>
  .scroll {
    max-height: 30vh;
    overflow: auto;
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 0.1rem 0.5rem;
    vertical-align: top;
  }
  .num {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  /* Prose wraps to the width the table sets, never widens the dialog. */
  p {
    contain: inline-size;
  }
  .note {
    opacity: 0.8;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
</style>
