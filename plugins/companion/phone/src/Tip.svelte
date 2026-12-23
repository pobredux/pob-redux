<script lang="ts">
  import type { Tooltip } from "$lib/engine.svelte";
  import { itemArt } from "./art";
  import Img from "./Img.svelte";
  import Pob from "./Pob.svelte";
  import { stripPobText } from "$lib/pobtext";

  let { tip }: { tip: Tooltip | null | "error" } = $props();

  const KEY_TIP = /^Tip: Press Ctrl\+D/;
  const lines = $derived.by(() => {
    if (!tip || tip === "error") return [];
    const out = tip.lines.filter((l) => !(l.text && KEY_TIP.test(stripPobText(l.text))));
    while (out.length && !out[out.length - 1].text) out.pop();
    return out;
  });
  const size = (s: number) => (s >= 20 ? "big" : s >= 16 ? "mid" : "small");
</script>

{#if tip === "error"}
  <p class="note">Redux could not show this tooltip.</p>
{:else if !tip}
  <p class="note">Loading…</p>
{:else}
  {#if tip.itemArt}<Img class="art" src={itemArt(tip.itemArt)} />{/if}
  <div class="tt">
    {#each lines as l, i (i)}
      {#if l.sep}
        <hr />
      {:else if l.text}
        <p class={[size(l.size), { center: l.center }]}><Pob text={l.text} /></p>
      {:else}
        <div class="gap"></div>
      {/if}
    {/each}
  </div>
{/if}

<style>
  :global(.art) {
    display: block;
    max-width: 50%;
    max-height: 140px;
    margin: 0 auto 10px;
  }
  .tt p {
    margin: 0;
    padding: 1px 0;
    line-height: 1.35;
    color: var(--fg-1);
    overflow-wrap: anywhere;
  }
  .big {
    font-size: 16px;
    font-weight: 600;
  }
  .mid {
    font-size: 14px;
  }
  .small {
    font-size: 13px;
  }
  .center {
    text-align: center;
  }
  hr {
    border: 0;
    border-top: 1px solid var(--line-1);
    margin: 8px 0;
  }
  .gap {
    height: 6px;
  }
  .note {
    color: var(--fg-3);
    margin: 0;
  }
</style>
