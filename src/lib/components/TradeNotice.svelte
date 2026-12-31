<script lang="ts">
  import GggSignIn from "$lib/components/GggSignIn.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";
  import { tradeWindow } from "$lib/state/trade.svelte";

  let {
    text,
    signIn = false,
    url = "",
    onsignedin,
  }: {
    text: string;
    signIn?: boolean;
    url?: string;
    onsignedin?: () => void;
  } = $props();
</script>

<div class="notice small" role="status">
  <span class="dim text">{text}{signIn ? ` ${m.trader_sign_in_raises()}` : ""}</span>
  {#if signIn}<GggSignIn again {onsignedin} />{/if}
  {#if url}
    <button class="btn sm ghost" onclick={() => tradeWindow.open(url)} title={m.trader_open_site_title()}>
      {m.trader_open_site()}<Icon name="arrow-square-out" size={11} />
    </button>
  {/if}
</div>

<style>
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
  }
  .text {
    white-space: pre-line;
  }
</style>
