<script lang="ts">
  import { holdFocus } from "../ui/focus";

  export interface MenuItem {
    label: string;
    action: () => void;
    disabled?: boolean;
    /** A line above it: it starts a group. */
    divider?: boolean;
  }

  let {
    x,
    y,
    items,
    onclose,
  }: { x: number; y: number; items: MenuItem[]; onclose: () => void } = $props();

  let menu: HTMLDivElement;
  let left = $state(0);
  let top = $state(0);

  // Keep the whole menu inside the window: shift left/up when it would overflow.
  $effect(() => {
    const { width, height } = menu.getBoundingClientRect();
    const pad = 4;
    left = Math.max(pad, Math.min(x, window.innerWidth - width - pad));
    top = Math.max(pad, Math.min(y, window.innerHeight - height - pad));
  });

  // The focus goes back when the menu closes, before the chosen item's
  // action, which may open a dialog that remembers it (NFR-080).
  let giveBack = () => {};
  $effect(() => {
    giveBack = holdFocus(menu);
    menu.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
    return () => giveBack();
  });

  function choose(it: MenuItem) {
    giveBack();
    giveBack = () => {};
    onclose();
    it.action();
  }

  function onkeydown(e: KeyboardEvent) {
    const btns = [...menu.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
    const i = btns.indexOf(document.activeElement as HTMLButtonElement);
    if (e.key === "Escape" || e.key === "Tab") {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    } else if (e.key === "ArrowDown") {
      e.preventDefault();
      btns[(i + 1) % btns.length]?.focus();
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      btns[(i - 1 + btns.length) % btns.length]?.focus();
    }
  }
</script>

<svelte:window onclick={onclose} />

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="menu"
  role="menu"
  tabindex="-1"
  style="left: {left}px; top: {top}px"
  bind:this={menu}
  {onkeydown}
>
  {#each items as it (it.label)}
    <button
      type="button"
      role="menuitem"
      class:divider={it.divider}
      disabled={it.disabled}
      onclick={() => choose(it)}>{it.label}</button
    >
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 60;
    background: var(--popup-bg);
    color: inherit;
    border: 1px solid var(--popup-border);
    border-radius: 4px;
    display: flex;
    flex-direction: column;
    min-width: 11rem;
    padding: 0.2rem;
    box-shadow: var(--shadow-popup);
  }
  button {
    text-align: left;
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    padding: 0.25rem 0.5rem;
    cursor: pointer;
  }
  button:hover:not(:disabled),
  button:focus {
    background: var(--hover-bg);
    outline: none;
  }
  .divider {
    border-top: 1px solid var(--popup-border);
  }
  button:disabled {
    opacity: 0.5;
    cursor: default;
  }
</style>
