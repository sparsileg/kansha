<script lang="ts">
  // The summary band over both budget views (BUD-040): expenses only,
  // for the range shown. Over budget is said in words, and what went
  // over is striped, never by color alone.
  import { formatMoneyWhole } from "../../format/money";
  import type { Summary } from "../../types/bindings";

  import BudgetBar from "./BudgetBar.svelte";

  let { summary }: { summary: Summary } = $props();
</script>

<div class="summary" aria-label="Spending summary">
  <div class="spent">
    <span class="cap">SPENDING</span>
    <strong>${formatMoneyWhole(summary.spending)}</strong>
    <span class="range">{summary.range}</span>
  </div>
  <div class="meter">
    <!-- Ends where the bar's budget does. -->
    <span class="budget-label" style:width="{summary.bar.end / 10}%">Budget: ${formatMoneyWhole(summary.budget)}</span>
    <BudgetBar bar={summary.bar} />
    <span class:over-text={summary.over}>
      {#if summary.over}⚠ ${formatMoneyWhole(summary.amount)} OVER{:else}${formatMoneyWhole(summary.amount)} LEFT{/if}
    </span>
  </div>
</div>

<style>
  .over-text {
    color: var(--bad);
    font-weight: 700;
  }
  .summary {
    display: flex;
    gap: 1.5rem;
    align-items: center;
    padding: 0.4rem 0.6rem;
    border: 1px solid var(--line);
    border-radius: 4px;
  }
  .spent {
    display: grid;
  }
  .cap {
    font-size: var(--fs-header);
    letter-spacing: 0.05em;
  }
  .range {
    font-size: var(--fs-register);
    opacity: 0.85;
  }
  .meter {
    flex: 1;
    display: grid;
    gap: 0.25rem;
  }
  .budget-label {
    min-width: max-content;
    text-align: right;
  }
</style>
