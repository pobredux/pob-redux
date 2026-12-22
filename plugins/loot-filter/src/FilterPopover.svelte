<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    label, title = label, align = "start", width = 380, trigger, children,
  }: {
    label: string;
    title?: string;
    align?: "start" | "end";
    width?: number;
    trigger?: Snippet;
    children: Snippet;
  } = $props();
  let opened = $state(false);
  let root = $state<HTMLDivElement>();
  let panel = $state<HTMLDivElement>();
  let innerWidth = $state(0);
  let innerHeight = $state(0);
  let left = $state(8);
  let top = $state(8);

  $effect(() => {
    if (!opened || !root || !panel) return;
    const anchor = root.getBoundingClientRect();
    const start = align === "end" ? anchor.right - panel.offsetWidth : anchor.left;
    left = Math.max(8, Math.min(start, innerWidth - panel.offsetWidth - 8));
    top = Math.max(8, Math.min(anchor.bottom + 6, innerHeight - panel.offsetHeight - 8));
  });

  function outside(event: PointerEvent) {
    if (root && !root.contains(event.target as Node)) opened = false;
  }
</script>

<svelte:window
  bind:innerWidth
  bind:innerHeight
  onpointerdown={outside}
  onkeydown={(event) => event.key === "Escape" && (opened = false)}
/>

<div class="popover" bind:this={root}>
  <button class={["btn trigger", { open: opened }]} type="button" {title} aria-label={label} aria-expanded={opened} onclick={() => opened = !opened}>
    {#if trigger}{@render trigger()}{:else}{label}{/if}
  </button>
  {#if opened}
    <div class="panel" role="dialog" aria-label={label} style:left={`${left}px`} style:top={`${top}px`} style:width={`${width}px`} bind:this={panel}>
      {@render children()}
    </div>
  {/if}
</div>

<style>
  .popover {
    min-width: 0;
    display: flex;
  }
  .trigger {
    min-width: 0;
    max-width: 240px;
  }
  .trigger.open {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .panel {
    position: fixed;
    z-index: 50;
    max-width: calc(100vw - 16px);
    max-height: calc(100vh - 16px);
    overflow: auto;
    padding: 14px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
  }
</style>
