<script lang="ts">
  import type { Snippet } from "svelte";

  let { label, children, title = label }: { label: string; title?: string; children: Snippet } = $props();
  let opened = $state(false);
  let root = $state<HTMLDivElement>();
  let panel = $state<HTMLDivElement>();
  let width = $state(0);
  let height = $state(0);
  let left = $state(8);
  let top = $state(8);

  $effect(() => {
    if (!opened || !root || !panel) return;
    const anchor = root.getBoundingClientRect();
    left = Math.max(8, Math.min(anchor.left, width - panel.offsetWidth - 8));
    top = Math.max(8, Math.min(anchor.bottom + 6, height - panel.offsetHeight - 8));
  });

  function outside(event: PointerEvent) {
    if (root && !root.contains(event.target as Node)) opened = false;
  }
</script>

<svelte:window
  bind:innerWidth={width}
  bind:innerHeight={height}
  onpointerdown={outside}
  onkeydown={(event) => event.key === "Escape" && (opened = false)}
/>

<div class="popover" bind:this={root}>
  <button class="btn sm ghost trigger" {title} aria-expanded={opened} onclick={() => opened = !opened}>
    {label}
  </button>
  {#if opened}
    <div class="panel" style:left={`${left}px`} style:top={`${top}px`} bind:this={panel}>
      {@render children()}
    </div>
  {/if}
</div>

<style>
  .popover {
    min-width: 0;
  }
  .trigger {
    max-width: 210px;
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .panel {
    position: fixed;
    z-index: 50;
    width: 460px;
    max-width: calc(100vw - 16px);
    max-height: calc(100vh - 16px);
    overflow: auto;
    padding: 16px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
  }
</style>
