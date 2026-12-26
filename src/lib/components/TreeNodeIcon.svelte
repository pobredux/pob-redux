<script lang="ts">
  import { drawCircularAsset, SET_TINT } from "$lib/tree/art";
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

  $effect(() => {
    const el = canvas;
    if (!el) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    el.width = Math.round(size * dpr);
    el.height = Math.round(size * dpr);
    const ctx = el.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, size, size);
    const half = size / 2;
    const ring = SET_TINT[weaponSet] || "";
    if (assets && icon) {
      drawCircularAsset(ctx, assets, icon, half, half, half - 1.5, !active);
    } else {
      ctx.beginPath();
      ctx.arc(half, half, half - 2, 0, Math.PI * 2);
      ctx.fillStyle = "rgba(255, 255, 255, 0.12)";
      ctx.fill();
    }
    ctx.beginPath();
    ctx.arc(half, half, half - 1, 0, Math.PI * 2);
    ctx.lineWidth = ring ? 1.5 : 1;
    ctx.strokeStyle = ring || (active ? "rgba(217, 178, 86, 0.7)" : "rgba(255, 255, 255, 0.2)");
    ctx.stroke();
  });
</script>

<canvas bind:this={canvas} class="node-icon" style:width="{size}px" style:height="{size}px" aria-hidden="true"></canvas>

<style>
  .node-icon {
    display: block;
    flex-shrink: 0;
  }
</style>
