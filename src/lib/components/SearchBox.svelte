<script lang="ts">
  import type { HTMLInputAttributes } from "svelte/elements";

  /** A search box that looks like one at rest too: an edge, rounded
   * ends, the page's background, and a magnifying glass (#94). The
   * navigation bar's and the guide's. Other attributes go to the input;
   * the box fills its wrapper, which the parent sizes. Focus colors come
   * from base.css. */
  let { value = $bindable(""), ...rest }: Omit<HTMLInputAttributes, "type" | "value"> & { value?: string } = $props();
</script>

<span class="searchbox">
  <svg class="glass" viewBox="0 0 16 16" aria-hidden="true">
    <circle cx="6.5" cy="6.5" r="4.5" fill="none" stroke="currentColor" stroke-width="1.8" />
    <line x1="10" y1="10" x2="14.5" y2="14.5" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" />
  </svg>
  <input type="search" bind:value {...rest} />
</span>

<style>
  .searchbox {
    position: relative;
    display: block;
  }
  .glass {
    position: absolute;
    left: 0.55rem;
    top: 50%;
    width: 1em;
    height: 1em;
    transform: translateY(-50%);
    color: var(--fg);
    opacity: 0.7;
    pointer-events: none;
    z-index: 2;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    padding: 0.35rem 0.6rem 0.35rem 1.9rem;
    border: 1px solid var(--btn-border);
    border-radius: 1rem;
    font: inherit;
  }
  input:not(:focus) {
    background: var(--bg);
    color: var(--fg);
  }
</style>
