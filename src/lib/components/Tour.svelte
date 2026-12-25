<script lang="ts">
  // The tour (UI-076, #62): a frame around what the step is about, and a
  // box of text beside it. The page behind is inert (App.svelte): the
  // tour only shows.
  import { onMount } from "svelte";
  import { confirmState } from "../state/confirm.svelte";
  import { dialogState } from "../state/dialogs.svelte";
  import { helpPopup } from "../state/helpPopup.svelte";
  import { listsState } from "../state/lists.svelte";
  import { tourState } from "../state/tour.svelte";
  import { place, type Box } from "../tour/place";
  import { missingAccounts, showing, STEPS } from "../tour/steps";

  const step = $derived(tourState.step ?? STEPS[0]);
  const first = $derived(tourState.index === 0);
  const now = $derived(showing(step));
  const target = $derived(now.target);
  const text = $derived(now.text);
  const missing = $derived(first ? missingAccounts(listsState.accounts) : []);

  let box: HTMLElement | undefined = $state();
  let main: HTMLButtonElement | undefined = $state();
  let frame = $state<Box | null>(null);
  let at = $state({ left: 0, top: 0 });

  const MARGIN = 4;
  /** The target's frame, a little outside it but inside the window. */
  function measure(): Box | null {
    const el = target === undefined ? null : document.querySelector(`[data-tour="${target}"]`);
    if (!el) return null;
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) return null;
    const left = Math.max(MARGIN, r.left - MARGIN);
    const top = Math.max(MARGIN, r.top - MARGIN);
    return {
      left,
      top,
      width: Math.min(window.innerWidth - MARGIN, r.right + MARGIN) - left,
      height: Math.min(window.innerHeight - MARGIN, r.bottom + MARGIN) - top,
    };
  }
  const same = (a: object | null, b: object | null) => JSON.stringify(a) === JSON.stringify(b);

  // Screens load, panels slide, and the window is resized: follow the
  // target while the tour is open.
  onMount(() => {
    let id = 0;
    const follow = () => {
      const f = measure();
      if (!same(f, frame)) frame = f;
      if (box) {
        const p = place(f, { width: box.offsetWidth, height: box.offsetHeight }, { width: window.innerWidth, height: window.innerHeight });
        if (!same(p, at)) at = p;
      }
      id = requestAnimationFrame(follow);
    };
    follow();
    return () => cancelAnimationFrame(id);
  });

  // Each step starts on its main button, so Enter goes on.
  $effect(() => {
    void tourState.index;
    main?.focus();
  });

  // Wherever the focus is: Esc ends the tour, and Undo waits (it is the
  // one key that would change the book). A dialog over the tour has its
  // own keys.
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (helpPopup.isOpen || confirmState.message !== null) return;
      const undo = (e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "z";
      if (e.key !== "Escape" && !undo) return;
      e.preventDefault();
      e.stopPropagation();
      if (!undo) void tourState.end();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  async function addAccounts() {
    await tourState.end();
    dialogState.newAccount();
  }
</script>

<div class="tour no-print" class:plain={!frame}>
  {#if frame}
    <div class="frame" style="left: {frame.left}px; top: {frame.top}px; width: {frame.width}px; height: {frame.height}px"></div>
  {/if}
  <div
    class="box"
    role="dialog"
    aria-modal="true"
    aria-labelledby="tour-title"
    aria-describedby="tour-text"
    data-help="getting-started/take-the-tour"
    style="left: {at.left}px; top: {at.top}px"
    bind:this={box}
  >
    <div id="tour-text" aria-live="polite">
      <h2 id="tour-title">{step.title}</h2>
      <p>{text}</p>
      {#if missing.length > 0}
        <p>The tour shows more if your book has a few accounts. We suggest adding:</p>
        <ul>
          {#each missing as m (m)}<li>{m}</li>{/each}
        </ul>
        <p>You can add them first, or take the tour now. To try Kansha with made-up accounts, make a practice book: <b>File &gt; New…</b>, then <b>Load sample data</b>.</p>
      {/if}
    </div>
    <p class="more">
      More in the guide:
      <button type="button" class="link" onclick={() => void tourState.openGuide(step.guide.section)}>{step.guide.name}</button>
    </p>
    <div class="buttons">
      <span class="count">{(tourState.index ?? 0) + 1} of {STEPS.length}</span>
      {#if first}
        {#if missing.length > 0}<button type="button" onclick={() => void addAccounts()}>Add accounts first</button>{/if}
        <button type="button" onclick={() => void tourState.end()}>Cancel</button>
        <button type="button" bind:this={main} onclick={() => void tourState.next()}>Take the tour</button>
      {:else}
        {#if !tourState.isLast}<button type="button" onclick={() => void tourState.end()}>Skip</button>{/if}
        <button type="button" onclick={() => void tourState.back()}>Back</button>
        <button type="button" bind:this={main} onclick={() => void tourState.next()}>{tourState.isLast ? "Done" : "Next"}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .tour {
    position: fixed;
    inset: 0;
    z-index: 60;
    overflow: hidden;
  }
  .tour.plain {
    background: var(--backdrop);
  }
  /* The tour has colors of its own, so it stands out from the page. The
     outline and the dimming around it both mark the place; color
     alone never does. */
  .frame {
    position: absolute;
    box-sizing: border-box;
    border: 4px solid var(--tour-line);
    border-radius: 6px;
    box-shadow: 0 0 0 200vmax var(--backdrop);
  }
  .box {
    position: absolute;
    box-sizing: border-box;
    width: min(28rem, 94vw);
    max-height: 94vh;
    overflow-y: auto;
    padding: 1rem;
    background: var(--tour-bg);
    color: var(--tour-fg);
    border: 4px solid var(--tour-line);
    border-radius: 6px;
    box-shadow: var(--shadow-popup);
    line-height: 1.5;
  }
  h2 {
    margin: 0 0 0.5rem;
    font-size: var(--fs-heading);
  }
  p,
  ul {
    margin: 0 0 0.6rem;
  }
  .more {
    font-size: var(--fs-small);
  }
  .link {
    padding: 0 0.2rem;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }
  .count {
    margin-right: auto;
    font-size: var(--fs-small);
  }
</style>
