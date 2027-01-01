<script lang="ts">
  // A box that scrolls on its own and says so: the table header stays put,
  // rows fade out toward an edge that hides more, and a line under the box counts
  // them ("▼ 32 more rows: scroll to see them"), so a long list never looks
  // complete when it is not.
  import type { Snippet } from "svelte";
  import { fadeMask, hiddenRows, type Hidden } from "../ui/scrollHint";

  let { max = "30vh", label, children }: { max?: string; label?: string; children: Snippet } = $props();

  let box = $state<HTMLDivElement | null>(null);
  let hidden = $state<Hidden>({ above: 0, below: 0 });
  let head = $state(0);
  let bar = $state(0);
  const mask = $derived(
    Object.entries(fadeMask(hidden, head, bar))
      .map(([k, v]) => `${k}: ${v}; -webkit-${k}: ${v};`)
      .join(" "),
  );

  function measure() {
    if (!box) return;
    head = box.querySelector("thead")?.getBoundingClientRect().height ?? 0;
    bar = box.offsetWidth - box.clientWidth;
    const base = box.getBoundingClientRect().top - box.scrollTop + head;
    const rows = [...box.querySelectorAll("tbody > tr")].map((tr) => {
      const r = tr.getBoundingClientRect();
      return { top: r.top - base, bottom: r.bottom - base };
    });
    hidden = hiddenRows(rows, box.scrollTop, box.clientHeight - head);
  }

  $effect(() => {
    if (!box || typeof ResizeObserver === "undefined") return;
    const el = box;
    const ro = new ResizeObserver(measure);
    ro.observe(el);
    const mo = new MutationObserver(measure);
    mo.observe(el, { childList: true, subtree: true });
    measure();
    return () => {
      ro.disconnect();
      mo.disconnect();
    };
  });

  function more() {
    box?.scrollBy({ top: box.clientHeight * 0.8, behavior: "smooth" });
  }
</script>

<div class="wrap">
  <div class="box" style="max-height: {max}; {mask}" bind:this={box} onscroll={measure} role="region" aria-label={label}>
    {@render children()}
  </div>
</div>
{#if hidden.below > 0}
  <button type="button" class="more" onclick={more}>
    ▼ {hidden.below} more {hidden.below === 1 ? "row" : "rows"} below: scroll to see {hidden.below === 1 ? "it" : "them"}
  </button>
{:else if hidden.above > 0}
  <p class="end">End of the list ({hidden.above} above)</p>
{/if}

<style>
  .wrap {
    border: 1px solid var(--line-soft);
  }
  .box {
    overflow: auto;
  }
  .box :global(thead th) {
    position: sticky;
    top: 0;
    background: var(--head-bg);
    color: var(--head-fg);
    z-index: 1;
  }
  .more {
    display: block;
    width: 100%;
    margin: 0;
    border: 1px solid var(--line-soft);
    border-top: none;
    background: var(--row-alt);
    font-size: var(--fs-small);
    font-weight: bold;
    cursor: pointer;
  }
  .end {
    margin: 0;
    font-size: var(--fs-small);
    opacity: 0.7;
    text-align: center;
  }
</style>
