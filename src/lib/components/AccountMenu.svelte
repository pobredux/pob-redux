<script lang="ts">
  import { onMount } from "svelte";
  import { build } from "$lib/state/build.svelte";
  import { ggg } from "$lib/state/ggg.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Spinner from "$lib/components/Spinner.svelte";
  import { m } from "$lib/paraglide/messages";

  let open = $state(false);
  let root = $state<HTMLDivElement | null>(null);

  const expiring = $derived(ggg.account !== null && ggg.daysLeft <= 1);

  onMount(() => void ggg.sync());

  async function signIn() {
    open = true;
    try {
      if (await ggg.signIn()) open = false;
    } catch (e) {
      build.error = String(e);
    }
  }

  async function signOut() {
    open = false;
    await ggg.signOut().catch((e) => (build.error = String(e)));
  }

  function toggle() {
    if (!ggg.account && !ggg.signingIn) void signIn();
    else open = !open;
  }

  function outside(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }
</script>

<svelte:window onpointerdown={outside} onkeydown={(e) => open && e.key === "Escape" && (open = false)} />

<div class="account" bind:this={root}>
  <button
    class="trigger"
    class:out={!ggg.account}
    class:on={open}
    aria-haspopup="dialog"
    aria-expanded={open}
    title={ggg.account ? m.ggg_account_title() : m.import_ggg_sign_in()}
    onclick={toggle}
  >
    {#if ggg.signingIn}<Spinner size={11} />{:else}<span class="icon" class:warn={expiring}><Icon name="user" size={12} /></span>{/if}
    <span class="label">{ggg.account?.name ?? m.titlebar_sign_in()}</span>
  </button>
  {#if open}
    <div class="pop" role="dialog" aria-label={m.ggg_account_title()}>
      <span class="dim small">{m.ggg_account_title()}</span>
      {#if ggg.account}
        <span class="aname">{ggg.account.name}</span>
        {#if expiring}
          <span class="small" style:color="var(--warn)">{m.ggg_reauth_soon()}</span>
        {:else}
          <span class="dim small">{m.ggg_reauth_days({ count: ggg.daysLeft })}</span>
        {/if}
        <div class="row">
          <button class="btn sm" onclick={signOut}>{m.import_ggg_sign_out()}</button>
        </div>
      {:else if ggg.signingIn}
        <span class="small">{m.import_ggg_waiting()}</span>
        <div class="row">
          {#if ggg.link}
            <button class="btn sm ghost" title={m.ggg_copy_link_title()} onclick={() => ggg.copyLink().catch((e) => (build.error = String(e)))}>
              {ggg.linkCopied ? m.common_copied() : m.ggg_copy_link()}
            </button>
          {/if}
          <button class="btn sm" onclick={() => ggg.cancel()}>{m.common_cancel()}</button>
        </div>
      {:else}
        <div class="row">
          <button class="btn sm primary" onclick={signIn}>{m.import_ggg_sign_in()}</button>
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .account {
    position: relative;
    display: flex;
    align-items: center;
  }
  .trigger {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    max-width: 160px;
    padding: 0 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-1);
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .trigger.out {
    border-color: var(--line-2);
    color: var(--fg-0);
  }
  .trigger:hover,
  .trigger.on {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .icon {
    display: grid;
    flex: none;
  }
  .icon.warn {
    color: var(--warn);
  }
  .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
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
