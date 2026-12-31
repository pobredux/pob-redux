<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import { build } from "$lib/state/build.svelte";
  import { ggg } from "$lib/state/ggg.svelte";

  let { again = false, onsignedin }: { again?: boolean; onsignedin?: () => void } = $props();

  async function signIn() {
    try {
      if (await ggg.signIn()) onsignedin?.();
    } catch (e) {
      build.error = String(e);
    }
  }
</script>

{#if ggg.signingIn}
  <span>{m.import_ggg_waiting()}</span>
  {#if ggg.link}
    <button class="btn sm ghost" title={m.ggg_copy_link_title()} onclick={() => ggg.copyLink().catch((e) => (build.error = String(e)))}>{ggg.linkCopied ? m.common_copied() : m.ggg_copy_link()}</button>
  {/if}
  <button class="btn sm ghost" onclick={() => ggg.cancel()}>{m.common_cancel()}</button>
{:else}
  <button class="btn sm" onclick={signIn}>{again ? m.trader_sign_in_again() : m.import_ggg_sign_in()}</button>
{/if}
