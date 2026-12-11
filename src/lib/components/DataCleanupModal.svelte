<script lang="ts">
  // Edit > Data Cleanup… (PAY-035): one checkbox per cleanup action,
  // Clean up runs the checked ones. One action so far: delete the payees
  // no transaction, schedule, or loan uses. There is no undo.
  import { call, commands } from "../api";
  import { listsState } from "../state/lists.svelte";
  import type { Payee } from "../types/bindings";
  import Modal from "./Modal.svelte";

  let { onclose }: { onclose: () => void } = $props();

  let unused = $state<Payee[] | null>(null);
  let payeesChecked = $state(false);
  let showPayees = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let done = $state<string | null>(null);

  async function load() {
    try {
      unused = await call(commands.payeeUnusedList());
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    }
  }

  $effect(() => {
    void load();
  });

  const none = $derived(unused !== null && unused.length === 0);
  const anyChecked = $derived(payeesChecked && !none);

  async function cleanUp() {
    if (!anyChecked || busy) return;
    busy = true;
    error = null;
    done = null;
    try {
      const n = await call(commands.payeesDeleteUnused());
      done = `Deleted ${n} ${n === 1 ? "payee" : "payees"}.`;
      payeesChecked = false;
      showPayees = false;
      await Promise.all([load(), listsState.loadPayees()]);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal help="categories/cleaning-up-unused-payees" title="Data Cleanup" {onclose}>
  <div class="cleanup">
    <div class="action">
      <label>
        <input type="checkbox" bind:checked={payeesChecked} disabled={unused === null || none} />
        Clean up unused payees
        {#if unused === null}(…){:else if none}(none){:else}({unused.length}){/if}
      </label>
      {#if unused !== null && !none}
        <button type="button" class="link" aria-expanded={showPayees} onclick={() => (showPayees = !showPayees)}>
          {showPayees ? "Hide" : "Show…"}
        </button>
      {/if}
    </div>
    <p class="hint">Payees no transaction, schedule, or loan uses, hidden ones too.</p>
    {#if showPayees && unused !== null && !none}
      <ul class="list" aria-label="Unused payees">
        {#each unused as p (p.id)}
          <li>{p.name}{#if p.hidden}{" "}<span class="hint">(hidden)</span>{/if}</li>
        {/each}
      </ul>
    {/if}
    {#if done}<p role="status">{done}</p>{/if}
    {#if error}<p role="alert" class="err">{error}</p>{/if}
    <div class="row">
      <span class="warn">This can't be undone.</span>
      <button type="button" disabled={!anyChecked || busy} onclick={cleanUp}>Clean up</button>
      <button type="button" onclick={onclose}>{done ? "Close" : "Cancel"}</button>
    </div>
  </div>
</Modal>

<style>
  .cleanup {
    min-width: 24rem;
  }
  .action {
    display: flex;
    gap: 0.75rem;
    align-items: center;
  }
  .hint {
    margin: 0.15rem 0 0 1.6rem;
    opacity: 0.8;
    font-size: var(--fs-register);
  }
  li .hint {
    margin: 0;
  }
  .list {
    max-height: 40vh;
    overflow: auto;
    margin: 0.5rem 0 0 1.6rem;
    padding: 0.25rem 0.5rem;
    list-style: none;
    border: 1px solid var(--line-soft);
    border-radius: 4px;
  }
  .link {
    background: none;
    border: none;
    padding: 0;
    text-decoration: underline;
    cursor: pointer;
    color: inherit;
  }
  .err {
    color: var(--bad);
  }
  .row {
    display: flex;
    justify-content: flex-end;
    align-items: center;
    gap: 0.5rem;
    margin-top: 0.75rem;
  }
  .warn {
    margin-right: auto;
    opacity: 0.8;
  }
</style>
