<script lang="ts">
  // The dock: one label per open window (any kind). Clicking a label
  // brings that window to the top; clicking the one on top puts it back in
  // the dock. The window on top is marked by a heavy border and bold text,
  // not by color alone. The labels stay on one row: as it fills, each is
  // cut with "…" in proportion to its length; the tooltip has it whole.
  import { windowState } from "../../state/windows.svelte";

  const labels = $derived(windowState.dockLabels());
</script>

{#if windowState.wins.length}
  <nav class="dock no-print" aria-label="Open windows">
    {#each windowState.wins as w (w.id)}
      {@const label = labels.get(w.id) ?? ""}
      {@const top = windowState.shown === w.id}
      <span class="item" class:top>
        <button
          type="button"
          class="show"
          aria-current={top ? "page" : undefined}
          title={top ? `Minimize ${label}` : `Show ${label}`}
          onclick={() => (top ? windowState.minimize() : windowState.show(w.id))}><span class="text">{label}</span></button
        >
        <button type="button" class="x" aria-label="Close {label}" title="Close" onclick={() => void windowState.close(w.id)}
          >×</button
        >
      </span>
    {/each}
  </nav>
{/if}

<style>
  .dock {
    display: flex;
    /* Only once every label is at its least width. */
    overflow-x: auto;
    gap: 0.35rem;
    padding: 0.25rem 0.5rem;
    border-top: 1px solid var(--line);
    background: var(--tabs-bg);
    color: var(--tabs-fg);
  }
  /* Shrinks by its share of the row; never below × and a few letters. */
  .item {
    display: flex;
    flex: 0 1 auto;
    min-width: 4.5rem;
    align-items: stretch;
    border: 1px solid var(--line);
    border-radius: var(--btn-radius);
    /* The two buttons inside share the rounded edge. */
    overflow: hidden;
  }
  .item.top {
    border: 2px solid currentColor;
    font-weight: 700;
  }
  /* Button text at the browser's button size, like the navigation bar. */
  .item button {
    background: none;
    border: 0;
    color: inherit;
    font-weight: inherit;
    cursor: pointer;
    padding: 0.15rem 0.5rem;
    border-radius: 0;
  }
  .item .show {
    min-width: 0;
  }
  .text {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item .x {
    flex: none;
    padding: 0.15rem 0.4rem;
    border-left: 1px solid var(--line);
  }
  .item button:hover {
    background: var(--hover-bg);
  }
</style>
