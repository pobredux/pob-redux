<script lang="ts">
  import { loadTree } from "$lib/tree/load";
  import type { AssetStore } from "$lib/tree/assets";
  import { classArt, type TreeModel } from "$lib/tree/model";

  let { version, className, ascendancy = null }: { version: string; className: string; ascendancy?: string | null } = $props();

  let canvas = $state<HTMLCanvasElement>();
  let tree = $state<{ model: TreeModel; assets: AssetStore | null } | null>(null);
  let width = $state(0);
  let height = $state(0);

  $effect(() => {
    let live = true;
    loadTree(version)
      .then((t) => live && (tree = t))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const art = $derived(tree ? classArt(tree.model, className, ascendancy) : null);
  const box = $derived(Math.min(width, Math.round(height * 2.4)));

  function draw() {
    const store = tree?.assets;
    const rect = art ? store?.rect(art) : undefined;
    if (!canvas || !store || !art || !rect || !box || !height) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(box * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingQuality = "high";
    const w = box * 1.25;
    const h = (w * rect.h) / rect.w;
    // The figure sits in the upper middle of the ascendancy art.
    store.draw(ctx, art, box * 0.68, (height - h) * 0.38 + h / 2, w / 2, h / 2);
    dissolve(ctx, canvas.width, canvas.height, Math.round(6 * dpr));
  }

  const clamp = (v: number) => Math.max(0, Math.min(1, v));

  function dissolve(ctx: CanvasRenderingContext2D, w: number, h: number, cell: number) {
    const mask = new OffscreenCanvas(w, h);
    const m = mask.getContext("2d");
    if (!m) return;
    for (let y = 0; y < h; y += cell) {
      for (let x = 0; x < w; x += cell) {
        const cx = x + cell / 2;
        const cy = y + cell / 2;
        const f = clamp((cx / w - 0.05) / 0.55) * clamp(1 - (cy / h - 0.25) / 0.75);
        if (f >= 0.97) {
          m.rect(x, y, cell, cell);
          continue;
        }
        const r = cell * 0.72 * Math.sqrt(f);
        if (r < 0.4) continue;
        m.moveTo(cx + r, cy);
        m.arc(cx, cy, r, 0, Math.PI * 2);
      }
    }
    m.fill();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalCompositeOperation = "destination-in";
    ctx.drawImage(mask, 0, 0);
    ctx.globalCompositeOperation = "source-over";
  }

  $effect(() => {
    art;
    box;
    height;
    draw();
    return tree?.assets?.subscribe(draw);
  });
</script>

<div class="banner" aria-hidden="true" bind:clientWidth={width} bind:clientHeight={height}>
  <canvas bind:this={canvas} style:width="{box}px"></canvas>
</div>

<style>
  .banner {
    position: absolute;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    pointer-events: none;
  }
  canvas {
    position: absolute;
    top: 0;
    right: 0;
    height: 100%;
    mask-image: linear-gradient(90deg, transparent, rgb(0 0 0 / 0.5) 55%), linear-gradient(#000 35%, transparent);
    mask-composite: intersect;
  }
</style>
