<script lang="ts">
  import { loadTree } from "$lib/tree/load";
  import type { AssetStore } from "$lib/tree/assets";
  import { classArt, type TreeModel } from "$lib/tree/model";

  export type BackdropMode = "hero" | "class" | "ascendancy" | "montage";

  let {
    version,
    mode = "class",
    className = "",
    ascendancy = null,
    montage = null,
  }: {
    version: string;
    mode?: BackdropMode;
    className?: string;
    ascendancy?: string | null;
    montage?: string[] | null;
  } = $props();

  let wrap = $state<HTMLDivElement>();
  let canvas = $state<HTMLCanvasElement>();
  let tree = $state<{ model: TreeModel; assets: AssetStore | null } | null>(null);
  let boxW = $state(0);
  let boxH = $state(0);

  $effect(() => {
    const v = version;
    let live = true;
    loadTree(v)
      .then((t) => live && (tree = t))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  $effect(() => {
    const el = wrap;
    if (!el) return;
    const ro = new ResizeObserver((entries) => {
      const rect = entries[0]?.contentRect;
      if (!rect) return;
      boxW = Math.round(rect.width);
      boxH = Math.round(rect.height);
    });
    ro.observe(el);
    return () => ro.disconnect();
  });

  function featherCircle(ctx: CanvasRenderingContext2D, cx: number, cy: number, radius: number, innerStop: number) {
    ctx.save();
    ctx.globalCompositeOperation = "destination-in";
    const g = ctx.createRadialGradient(cx, cy, radius * innerStop, cx, cy, radius);
    g.addColorStop(0, "rgba(0,0,0,1)");
    g.addColorStop(1, "rgba(0,0,0,0)");
    ctx.fillStyle = g;
    ctx.fillRect(0, 0, ctx.canvas.width, ctx.canvas.height);
    ctx.restore();
  }

  function drawFramed(
    ctx: CanvasRenderingContext2D,
    store: AssetStore,
    poe1: boolean,
    name: string,
    x: number,
    y: number,
    w: number,
    h: number,
    view: BackdropMode,
    applyFeather: boolean,
  ) {
    const r = store.rect(name);
    if (!r) return;
    const isCenter = name.startsWith("center");
    const ar = r.w / r.h;

    let halfH: number;
    let srcY: number;
    let dstX: number;
    let dstY: number;

    if (view === "hero") {
      halfH = isCenter ? h * 1.15 : h * 1.28;
      srcY = isCenter ? 0.5 : 0.34;
      dstX = 0.67;
      dstY = isCenter ? 0.5 : 0.38;
    } else if (view === "ascendancy") {
      halfH = isCenter ? h * 1.15 : Math.max(h * 1.12, Math.min(w * 0.56, h * 1.42));
      srcY = isCenter ? 0.5 : 0.34;
      dstX = 0.5;
      dstY = isCenter ? 0.5 : 0.37;
    } else if (view === "montage") {
      halfH = isCenter ? h * 1.2 : Math.max(h * 0.92, w * 1.15);
      srcY = isCenter ? 0.5 : 0.35;
      dstX = 0.5;
      dstY = isCenter ? 0.5 : 0.38;
    } else {
      halfH = isCenter ? Math.max(h, w) * 1.18 : Math.max(h * 0.88, w * 0.82);
      srcY = isCenter ? 0.5 : 0.38;
      dstX = 0.5;
      dstY = isCenter ? 0.5 : 0.41;
    }

    const halfW = halfH * ar;
    const cx = x + w * dstX;
    const cy = y + h * dstY + (0.5 - srcY) * 2 * halfH;
    store.draw(ctx, name, cx, cy, halfW, halfH);

    if (applyFeather) {
      const outer = (isCenter ? 0.72 : poe1 ? 0.86 : 0.94) * Math.min(halfW, halfH);
      const inner = view === "hero" ? 0.54 : 0.68;
      featherCircle(ctx, cx, cy, outer, inner);
    }
  }

  function draw() {
    const store = tree?.assets;
    const model = tree?.model;
    if (!canvas || !store || !model || boxW <= 0 || boxH <= 0) return;
    const scale = Math.max(window.devicePixelRatio || 1, 2);
    const cw = Math.round(boxW * scale);
    const ch = Math.round(boxH * scale);
    if (canvas.width !== cw || canvas.height !== ch) {
      canvas.width = cw;
      canvas.height = ch;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.imageSmoothingQuality = "high";
    ctx.clearRect(0, 0, cw, ch);

    if (mode === "montage" && montage && montage.length > 0) {
      const x0 = cw * 0.14;
      const colW = (cw - x0) / montage.length;
      for (let i = 0; i < montage.length; i++) {
        const name = classArt(model, montage[i], null);
        if (!name || !store.has(name)) continue;
        const colX = x0 + i * colW;
        ctx.save();
        ctx.beginPath();
        ctx.rect(colX, 0, colW + 1, ch);
        ctx.clip();
        drawFramed(ctx, store, model.poe1, name, colX, 0, colW, ch, "montage", false);
        ctx.restore();
        if (i > 0) {
          ctx.fillStyle = "rgba(0, 0, 0, 0.45)";
          ctx.fillRect(colX, 0, Math.max(1, scale * 0.75), ch);
        }
      }
      return;
    }

    const name = classArt(model, className, ascendancy);
    if (!name || !store.has(name)) return;
    drawFramed(ctx, store, model.poe1, name, 0, 0, cw, ch, mode, mode === "hero" || mode === "ascendancy");
  }

  $effect(() => {
    tree;
    boxW;
    boxH;
    mode;
    className;
    ascendancy;
    montage;
    draw();
    return tree?.assets?.subscribe(draw);
  });
</script>

<div class="backdrop" bind:this={wrap}>
  <canvas bind:this={canvas}></canvas>
</div>

<style>
  .backdrop {
    position: absolute;
    inset: 0;
    overflow: hidden;
    pointer-events: none;
  }
  canvas {
    width: 100%;
    height: 100%;
    display: block;
  }
</style>
