<script lang="ts">
  import { onMount } from "svelte";
  import GearButton from "../lib/components/GearButton.svelte";
  import RegisterGrid from "../lib/components/RegisterGrid.svelte";
  import InvestmentAccount from "../lib/components/invest/InvestmentAccount.svelte";
  import { dialogState } from "../lib/state/dialogs.svelte";
  import { listsState } from "../lib/state/lists.svelte";
  import { registerState } from "../lib/state/register.svelte";
  import { backToReconcile, reconciling } from "../lib/reconcile/jump";

  const account = $derived(
    registerState.accountId === null
      ? undefined
      : listsState.account(registerState.accountId),
  );

  // Checks made in Reconcile while the register was hidden (RCN-080).
  onMount(() => {
    if (registerState.stale) void registerState.reload();
  });
</script>

{#if account}
  <section class="account" data-tour="register">
    <header>
      <h1>{account.name}{account.status === "closed" ? " (closed)" : ""}</h1>
      {#if account.account_type === "loan"}
        <button type="button" onclick={() => (dialogState.loan = account.id)}>Loan details…</button>
      {/if}
      {#if reconciling(account.id)}
        <button type="button" onclick={() => void backToReconcile()}>Back to Reconcile</button>
      {/if}
      <span class="gear-at"><GearButton label="Edit account details" onclick={() => dialogState.editAccount(account)} /></span>
    </header>
    {#if account.investment}
      {#key account.id}<InvestmentAccount {account} />{/key}
    {:else}
      {#if registerState.error}<p class="err">{registerState.error}</p>{/if}
      {#key account.id}
        <RegisterGrid account={account.id} />
      {/key}
    {/if}
  </section>
{:else}
  <p>Select an account.</p>
{/if}

<style>
  .account {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1.5rem;
    align-items: center;
  }
  /* The gear is at the view's right edge. */
  .gear-at {
    margin-left: auto;
  }
  h1 {
    margin: 0;
    font-size: var(--fs-title);
  }
  .err {
    color: var(--bad);
  }
</style>
