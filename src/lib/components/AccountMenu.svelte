<script lang="ts">
  import { onMount } from "svelte";
  import { build } from "$lib/state/build.svelte";
  import { ggg } from "$lib/state/ggg.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";

  let open = $state(false);
  let root = $state<HTMLDivElement | null>(null);

  const expiring = $derived(ggg.account !== null && ggg.daysLeft <= 1);

  onMount(() => void ggg.sync());

  async function signOut() {
    open = false;
    await ggg.signOut().catch((e) => (build.error = String(e)));
  }

  function outside(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }
</script>

<svelte:window onpointerdown={outside} onkeydown={(e) => open && e.key === "Escape" && (open = false)} />

{#if ggg.account}
  <div class="account" bind:this={root}>
    <button
      class="trigger"
      class:on={open}
      aria-haspopup="dialog"
      aria-expanded={open}
      aria-label={m.ggg_account_title()}
      title={`${m.ggg_account_title()}\n${ggg.account.name}${expiring ? `\n${m.ggg_reauth_soon()}` : ""}`}
      onclick={() => (open = !open)}
    >
      <Icon name="user" size={15} />
      {#if expiring}<span class="dot"></span>{/if}
    </button>
    {#if open}
      <div class="pop" role="dialog" aria-label={m.ggg_account_title()} data-tauri-drag-region="false">
        <span class="dim small">{m.ggg_account_title()}</span>
        <span class="aname">{ggg.account.name}</span>
        {#if expiring}
          <span class="small" style:color="var(--warn)">{m.ggg_reauth_soon()}</span>
        {:else}
          <span class="dim small">{m.ggg_reauth_days({ count: ggg.daysLeft })}</span>
        {/if}
        <div class="row">
          <button class="btn sm" onclick={signOut}>{m.import_ggg_sign_out()}</button>
        </div>
      </div>
    {/if}
  </div>
{/if}

<style>
  .account {
    position: relative;
    display: flex;
    align-items: center;
  }
  .trigger {
    position: relative;
    display: grid;
    place-items: center;
    width: 30px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
    transition: background-color 120ms ease, color 120ms ease;
  }
  .trigger:hover,
  .trigger.on {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .dot {
    position: absolute;
    top: 3px;
    right: 4px;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--warn);
  }
  .pop {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 40;
    width: 240px;
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .aname {
    color: var(--c-author);
    overflow-wrap: anywhere;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 6px;
  }
</style>
