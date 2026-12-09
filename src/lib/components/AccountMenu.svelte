<script lang="ts">
  import { onMount } from "svelte";
  import { build } from "$lib/state/build.svelte";
  import { ggg } from "$lib/state/ggg.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";

  let open = $state(false);
  let root = $state<HTMLDivElement | null>(null);

  const expiring = $derived(ggg.account !== null && ggg.daysLeft <= 1);
  const handle = $derived.by(() => {
    const name = ggg.account?.name ?? "";
    const at = name.lastIndexOf("#");
    return at > 0 ? { base: name.slice(0, at), tag: name.slice(at) } : { base: name, tag: "" };
  });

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
        <div class="who">
          <span class="mono" aria-hidden="true"><Icon name="user" size={18} /></span>
          <span class="aname">{handle.base}{#if handle.tag}<span class="tag num">{handle.tag}</span>{/if}</span>
          <span class="service">{m.ggg_account_title()}</span>
          <span class="renew" class:warn={expiring}>
            <Icon name="clock" size={12} />
            {expiring ? m.ggg_reauth_soon() : m.ggg_reauth_days({ count: ggg.daysLeft })}
          </span>
        </div>
        <div class="foot">
          <button class="item" onclick={signOut}><Icon name="sign-out" size={14} />{m.import_ggg_sign_out()}</button>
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
    width: max-content;
    min-width: 220px;
    max-width: 300px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
  }
  .who {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 2px;
    padding: 16px 16px 12px;
    text-align: center;
  }
  .mono {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    margin-bottom: 8px;
    border: 1px solid var(--line-2);
    border-radius: 50%;
    background: var(--bg-3);
    color: var(--fg-1);
  }
  .aname {
    color: var(--fg-0);
    font-size: var(--fs-md);
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .tag {
    margin-left: 1px;
    color: var(--fg-3);
    font-weight: 400;
  }
  .service {
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .renew {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 10px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .renew.warn {
    color: var(--warn);
  }
  .foot {
    padding: 4px;
    border-top: 1px solid var(--line-1);
  }
  .item {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    width: 100%;
    height: 28px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .item:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .item:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
</style>
