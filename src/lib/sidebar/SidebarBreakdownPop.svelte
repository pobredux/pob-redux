<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import BreakdownPanel from "$lib/components/BreakdownPanel.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import { m } from "$lib/paraglide/messages";
  import type { SidebarBreakdown } from "./breakdown.svelte";

  let { bd }: { bd: SidebarBreakdown } = $props();
</script>

{#if bd.shown}
  {@const shown = bd.shown}
  <div bind:this={bd.pop} class="bdpop" class:ready={shown.ready} class:pinned={bd.isPinned} style:top={`${shown.y}px`} style:left={`${shown.left}px`} style:width={`${shown.width}px`}>
    <div class="bdhead">
      <span class="bdtitle">
        {#if bd.isPinned}<span class="bdpin" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={12} /></span>{/if}
        <span class="label"><PobText text={shown.title} /></span>
      </span>
      {#if bd.isPinned}<button class="btn sm ghost" onclick={() => bd.unpin()}>{m.common_close()}</button>{/if}
    </div>
    <div class="bdscroll scroll-hint" {@attach scrollHint}>
      <BreakdownPanel sections={shown.sections} />
    </div>
  </div>
{/if}

<style>
  .bdpop {
    position: fixed;
    max-height: 60vh;
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, var(--bg-1) 96%, transparent);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-tooltip);
    backdrop-filter: blur(8px);
    z-index: 20;
    pointer-events: none;
    visibility: hidden;
  }
  .bdpop.ready {
    visibility: visible;
  }
  .bdpop.pinned {
    pointer-events: auto;
  }
  .bdtitle {
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .bdpin {
    display: grid;
    place-items: center;
    color: var(--focus);
  }
  .bdhead {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    border-radius: var(--r-2) var(--r-2) 0 0;
    background: var(--bg-3);
    color: var(--fg-0);
    font-weight: 700;
  }
  .bdscroll {
    padding: 10px 12px;
    overflow-y: auto;
  }
</style>
