<script lang="ts">
  import { drawCircularAsset } from "$lib/tree/art";
  import type { AssetStore } from "$lib/tree/assets";

  interface Props {
    assets: AssetStore | null;
    icon: string | null | undefined;
    size?: number;
    active?: boolean;
    weaponSet?: number;
  }

  let { assets, icon, size = 18, active = true, weaponSet = 0 }: Props = $props();
  let canvas = $state<HTMLCanvasElement | null>(null);
  const wsClass = $derived(weaponSet >= 1 && weaponSet <= 3 ? `ws-${weaponSet}` : "");
  const hasAsset = $derived(Boolean(assets && icon));

  $effect(() => {
    const el = canvas;
    if (!el || !assets || !icon) return;
    const borderPx = wsClass ? 1.5 : 1;
    const inner = Math.max(8, size - borderPx * 2);
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    el.width = Math.round(inner * dpr);
    el.height = Math.round(inner * dpr);
    const ctx = el.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, inner, inner);
    const half = inner / 2;
    drawCircularAsset(ctx, assets, icon, half, half, half, !active);
  });
</script>

<span
  class={["node-icon", wsClass, { inactive: !active && !wsClass, placeholder: !hasAsset }]}
  style:width="{size}px"
  style:height="{size}px"
  aria-hidden="true"
>
  {#if hasAsset}
    <canvas bind:this={canvas}></canvas>
  {/if}
</span>

<style>
  .node-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    box-sizing: border-box;
    overflow: hidden;
    border-radius: 50%;
    border: 1px solid color-mix(in oklch, var(--warn) 75%, transparent);
  }

  .node-icon canvas {
    display: block;
    width: 100%;
    height: 100%;
  }

  .node-icon.placeholder {
    background: color-mix(in oklch, var(--fg-3) 22%, transparent);
  }

  .node-icon.inactive {
    border-color: var(--line-2);
  }

  .node-icon.ws-1 {
    border-width: 1.5px;
    border-color: var(--bad);
  }

  .node-icon.ws-2 {
    border-width: 1.5px;
    border-color: var(--ok);
  }

  .node-icon.ws-3 {
    border-width: 1.5px;
    border-color: var(--ws3);
  }
</style>
