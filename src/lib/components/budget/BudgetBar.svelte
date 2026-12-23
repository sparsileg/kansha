<script lang="ts">
  // One bar of actual against budget (BUD-060), its lengths from Rust.
  // The budget ends at the same line on every bar. The parts differ in
  // lightness and pattern, not only in color: solid is the actual, pale
  // the budget left, striped what went over. The words beside it say
  // the same, so it is hidden from screen readers.
  import type { Bar } from "../../types/bindings";

  interface Props {
    bar: Bar;
    /** Past the budget is no problem (income): solid, not striped. */
    extra?: boolean;
    /** Nothing is budgeted: said where the budget would be drawn. */
    none?: boolean;
  }
  let { bar, extra = false, none = false }: Props = $props();
</script>

<div class="bar" aria-hidden="true">
  {#if bar.budgeted}<i class="left" style:width="{bar.end / 10}%"></i>{/if}
  {#if none}<span class="none">No budget</span>{/if}
  {#if bar.used}<i class="actual" style:width="{bar.used / 10}%"></i>{/if}
  {#if bar.past}
    <i class="past {extra ? 'actual' : 'over'}" class:beyond={bar.beyond} style:left="{bar.end / 10}%" style:width={bar.beyond ? null : `${bar.past / 10}%`}
    ></i>
  {/if}
  {#if bar.beyond}<i class="arrow" class:extra></i>{/if}
  <i class="end" style:left="{bar.end / 10}%"></i>
</div>

<style>
  .bar {
    position: relative;
    height: 1.2em;
    /* A length, so smaller text inside is still centered. */
    line-height: 1.2em;
  }
  .bar i {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    box-sizing: border-box;
  }
  .bar .none {
    display: block;
    font-size: var(--fs-small);
    white-space: nowrap;
  }
  .bar .left {
    border: 1px solid var(--good);
    background: color-mix(in srgb, var(--good) 18%, var(--bg));
  }
  .bar .actual {
    background: var(--good);
  }
  .bar .over {
    border: 1px solid var(--bad);
    background: repeating-linear-gradient(135deg, var(--bad) 0 4px, var(--bg) 4px 8px);
  }
  /* Wide enough that a dollar over still shows beside the line. */
  .bar .past {
    min-width: 10px;
  }
  /* Off the edge: it stops short of the arrow. */
  .bar .beyond {
    right: 0.9em;
  }
  .bar .arrow {
    left: auto;
    right: 0;
    width: 0.7em;
    background: var(--bad);
    clip-path: polygon(0 10%, 100% 50%, 0 90%);
  }
  .bar .arrow.extra {
    background: var(--good);
  }
  .bar .end {
    top: -0.2em;
    bottom: -0.2em;
    width: 3px;
    margin-left: -1.5px;
    background: var(--fg);
  }
</style>
