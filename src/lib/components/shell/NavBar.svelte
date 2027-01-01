<script lang="ts">
  import SearchBox from "../SearchBox.svelte";
  import { isCurrent, runAction } from "../../shell/actions";
  import { arrowTitle, canGo, go, leaveSearch } from "../../shell/history";
  import { navIcon } from "../../shell/icons";
  import { navCatalog, resolveNav } from "../../shell/navitems";
  import { listsState } from "../../state/lists.svelte";
  import { scheduleState } from "../../state/schedule.svelte";
  import { registerState } from "../../state/register.svelte";
  import { SEARCH_WINDOW, searchState } from "../../state/search.svelte";
  import { settingsState } from "../../state/settings.svelte";
  import { viewState } from "../../state/view.svelte";
  import { windowState } from "../../state/windows.svelte";

  // The buttons and their order are the user's (Edit > Navigation Bar).
  const entries = $derived(resolveNav(settingsState.navItems, navCatalog(listsState.accounts)));

  // Search: Enter shows the matches in the search window. Inside an account
  // the search can be limited to that account.
  let q = $state("");
  let thisAccount = $state(false);
  const inAccount = $derived(viewState.current === "account" && registerState.accountId !== null);
  const accountName = $derived(
    registerState.accountId === null ? "" : (listsState.account(registerState.accountId)?.name ?? ""),
  );

  // Showing a search: the box shows its text.
  const searching = $derived(windowState.shownKind === SEARCH_WINDOW);
  $effect(() => {
    if (searching) q = searchState.text;
  });

  function search(e: Event) {
    e.preventDefault();
    const text = q.trim();
    if (text === "") return;
    searchState.open(text, thisAccount && inAccount ? registerState.accountId : null);
  }

  // Emptying the box while a search shows (typing or its clear button)
  // closes it and goes back to where the search was made from: the register unfiltered.
  function cleared() {
    if (q.trim() === "" && searching) void leaveSearch();
  }
</script>

<!--
  Back and Forward (UI-025), then quick jumps. Each jump has a text label
  as well as an icon. Greyed ones are planned or have nowhere to go.
-->
<div class="navbar" role="toolbar" aria-label="Quick jump">
  {#each [-1, 1] as const as d (d)}
    {@const ok = canGo(d)}
    <button
      type="button"
      class="arrow"
      class:off={!ok}
      aria-disabled={ok ? undefined : "true"}
      aria-label={d < 0 ? "Back" : "Forward"}
      title={arrowTitle(d)}
      onclick={() => ok && go(d)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d={d < 0 ? "M10 3 5 8l5 5" : "M6 3l5 5-5 5"} /></svg>
    </button>
  {/each}
  {#each entries as e (e.id)}
    <button
      type="button"
      class:off={!!e.disabled}
      aria-disabled={e.disabled ? "true" : undefined}
      aria-current={isCurrent(e.id) ? "page" : undefined}
      title={e.disabled ?? ""}
      onclick={() => !e.disabled && runAction(e.id)}
    >
      <svg viewBox="0 0 16 16" aria-hidden="true"><path d={navIcon(e.id)} /></svg>
      {e.label}
      {#if e.id === "tools.reminders" && scheduleState.attention > 0}
        <span class="badge" title="{scheduleState.attention} due, overdue, or awaiting review">{scheduleState.attention}</span>
      {/if}
    </button>
  {/each}
  <span class="spacer"></span>
  <form class="searchform" role="search" onsubmit={search}>
    {#if inAccount}
      <label class="scope" title="Search only {accountName}">
        <input type="checkbox" bind:checked={thisAccount} />
        This account
      </label>
    {/if}
    <SearchBox
      aria-label="Search"
      placeholder="Search payee, memo, category, amount"
      bind:value={q}
      oninput={cleared}
    />
  </form>
</div>

<style>
  .navbar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem;
    align-items: center;
    padding: 0.25rem 0.5rem;
    border-bottom: 1px solid var(--line-soft);
    background: var(--nav-bg);
    color: var(--nav-fg);
  }
  button {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
    background: var(--nav-btn-bg);
    color: var(--nav-btn-fg);
    border-color: var(--nav-btn-border);
    font-size: var(--fs-nav);
    font-weight: 700;
  }
  button:hover:not(.off) {
    background: var(--nav-btn-hover-bg);
  }
  button[aria-current="page"] {
    font-weight: 700;
    text-decoration: underline;
  }
  button.off {
    opacity: 0.55;
    cursor: default;
  }
  .arrow {
    padding-inline: 0.3rem;
  }
  svg {
    width: 1rem;
    height: 1rem;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.5;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .badge {
    min-width: 1.2em;
    padding: 0 0.3em;
    text-align: center;
    font-size: var(--fs-small);
    font-weight: 700;
    border: 1px solid var(--nav-badge);
    color: var(--nav-badge);
    border-radius: 0.7em;
  }
  .spacer {
    flex: 1;
  }
  .searchform {
    display: flex;
    gap: 0.6rem;
    align-items: center;
  }
  .scope {
    display: inline-flex;
    gap: 0.3rem;
    align-items: center;
    font-size: var(--fs-register);
    white-space: nowrap;
  }
  .searchform :global(.searchbox) {
    width: 18rem;
    max-width: 30vw;
  }
</style>
