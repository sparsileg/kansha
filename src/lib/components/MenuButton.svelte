<script lang="ts">
  /** A small ☰ button that opens a menu (UI-075); a gear (GearButton)
   * opens settings directly. The click stays here, so the menu it opens
   * is not closed by the same click. */
  let {
    label,
    small = false,
    onclick,
  }: { label: string; /** Text-sized, for a table heading or a tab. */ small?: boolean; onclick: (e: MouseEvent) => void } = $props();
</script>

<button
  type="button"
  class="menu-button"
  class:small
  aria-label={label}
  aria-haspopup="menu"
  title={label}
  onclick={(e) => {
    e.stopPropagation();
    onclick(e);
  }}
>
  <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 6h16M4 12h16M4 18h16" /></svg>
</button>

<style>
  .menu-button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0.15rem;
    background: none;
    border: none;
    color: inherit;
    cursor: pointer;
    border-radius: var(--btn-radius);
  }
  .menu-button:hover {
    background: var(--hover-bg);
  }
  svg {
    width: 1.1rem;
    height: 1.1rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 2.4;
    stroke-linecap: round;
  }
  .small {
    vertical-align: middle;
    /* Never makes the row it is in taller. */
    margin-block: -0.4em;
  }
  .small svg {
    width: 0.95em;
    height: 0.95em;
  }
</style>
