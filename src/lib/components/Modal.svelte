<script lang="ts">
  import type { Snippet } from "svelte";
  import { firstFocus, holdFocus, isTopmost, keepTabInside } from "../ui/focus";

  let {
    title,
    onclose,
    wide = false,
    fit = false,
    snug = false,
    modeless = false,
    top = false,
    help,
    bar,
    children,
  }: {
    title: string;
    onclose: () => void;
    wide?: boolean;
    /** As wide as its widest row (up to the window), never narrower than `wide`. */
    fit?: boolean;
    /** As wide as its content, however narrow (up to the window); the
     * title wraps to that width: a picture shown at its own size. */
    snug?: boolean;
    /** The page behind stays usable: no dimming, clicks outside the
     * dialog reach the page. */
    modeless?: boolean;
    /** Above every other dialog, menu, and drop-down: the Confirm dialog,
     * which other dialogs open. */
    top?: boolean;
    /** The User's Guide section for this dialog ("register/splits"):
     * F1 opens it (#86). A test checks each is in the guide. */
    help?: string;
    /** Controls kept under the title, not scrolled with the rest. */
    bar?: Snippet;
    children: Snippet;
  } = $props();

  let dialog: HTMLDivElement;
  let content: HTMLDivElement;
  // Before anything in the content takes the focus.
  const from = document.activeElement;

  // The focus starts on the first field, else on the button marked
  // `data-autofocus` or the first one, never on the X; with neither, on
  // the dialog itself, so Esc works. It goes back when the dialog closes
  // (NFR-080).
  $effect(() => {
    const giveBack = holdFocus(dialog, from);
    if (!dialog.contains(document.activeElement)) {
      (firstFocus(content) ?? dialog).focus({ preventScroll: true });
    }
    return giveBack;
  });

  function onkeydown(e: KeyboardEvent) {
    if (!modeless) keepTabInside(e, dialog);
    if (e.key === "Escape") {
      e.stopPropagation();
      onclose();
    }
  }

  // The control that had the focus is gone (a row put away, a button
  // disabled): the keys still work in the dialog on top.
  function onWindowKey(e: KeyboardEvent) {
    if (e.target === document.body && !e.defaultPrevented && !modeless && isTopmost(dialog)) onkeydown(e);
  }
</script>

<svelte:window onkeydown={onWindowKey} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="backdrop" class:modeless class:top {onkeydown}>
  <div
    class="modal"
    class:wide
    class:fit
    class:snug
    role="dialog"
    aria-modal={!modeless}
    aria-label={title}
    data-help={help}
    tabindex="-1"
    bind:this={dialog}
  >
    <header>
      <h2>{title}</h2>
      <button type="button" aria-label="Close" onclick={onclose}>×</button>
    </header>
    {#if bar}<div class="bar">{@render bar()}</div>{/if}
    <!-- Only this scrolls: the title, the X, and the bar stay put. -->
    <div class="content" bind:this={content}>{@render children()}</div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    display: flex;
    align-items: flex-start;
    justify-content: center;
    padding-top: 4vh;
    z-index: 50;
  }
  .backdrop.top {
    z-index: 90;
  }
  .backdrop.modeless {
    background: none;
    pointer-events: none;
  }
  .backdrop.modeless .modal {
    pointer-events: auto;
    box-shadow: var(--shadow-popup);
  }
  .modal {
    background: var(--popup-bg);
    color: inherit;
    border: 1px solid var(--popup-border);
    border-radius: 6px;
    padding: 1rem;
    width: min(34rem, 94vw);
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  /* Focused only when it has no control to focus. */
  .modal:focus {
    outline: none;
  }
  .content {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    /* Room for focus rings at the edges, which the scroll would clip. */
    padding: 3px;
    margin: -3px;
  }
  .modal.snug .content {
    overflow: hidden;
  }
  .bar {
    flex: none;
  }
  .modal.wide {
    width: min(56rem, 96vw);
  }
  .modal.fit {
    width: max-content;
    min-width: min(56rem, 96vw);
    max-width: 96vw;
  }
  .modal.snug {
    width: max-content;
    max-width: 96vw;
    overflow: hidden;
  }
  /* The title does not widen a snug dialog; it wraps instead. */
  .modal.snug header {
    width: 0;
    min-width: 100%;
  }
  header {
    flex: none;
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  h2 {
    margin: 0 0 0.5rem;
    font-size: var(--fs-heading);
  }
</style>
