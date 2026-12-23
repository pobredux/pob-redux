<script lang="ts" module>
  import type { Arc } from "$lib/tree/model";
  import type { DrawList, Slot } from "$lib/tree/gl";

  export interface TreeGraph {
    nodes: ReadonlyMap<number, { x: number; y: number; r: number }>;
    edges: readonly { a: number; b: number; arc: Arc | null }[];
    bounds: readonly [number, number, number, number];
  }

  export type TreeLayers = Partial<Record<Slot, DrawList | null>>;
</script>

<script lang="ts">
  import { onDestroy, untrack, type Snippet } from "svelte";
  import { zoomDelta } from "$lib/wheel-x";
  import { TreeGL, cssColor, type RGBA } from "$lib/tree/gl";
  import { m } from "$lib/paraglide/messages";

  let {
    graph,
    layers,
    sheet,
    background = "#000000",
    hovered = $bindable(null),
    onnode,
    tooltip,
    label,
  }: {
    graph: TreeGraph;
    layers: TreeLayers;
    /** The URL of a sheet that sprites in `layers` name as their file. */
    sheet: (file: string) => string | null;
    background?: string;
    hovered?: number | null;
    onnode?: (id: number, e: PointerEvent) => void;
    tooltip?: Snippet<[number]>;
    label: string;
  } = $props();

  const CELL = 400;
  const DRAG = 4;

  let host = $state<HTMLDivElement>();
  let canvas = $state<HTMLCanvasElement>();
  let width = $state(0);
  let height = $state(0);
  let unsupported = $state(false);
  let tip = $state<{ id: number; x: number; y: number } | null>(null);
  let tipW = $state(0);
  let tipH = $state(0);
  const tipLeft = $derived(tip ? Math.max(0, Math.min(tip.x + 16, width - tipW - 8)) : 0);
  const tipTop = $derived(tip ? (tip.y + 16 + tipH > height - 8 ? Math.max(0, tip.y - 12 - tipH) : tip.y + 16) : 0);

  let gl: TreeGL | null = null;
  let dpr = 1;
  let cx = 0;
  let cy = 0;
  let scale = 0;
  let fitted = false;
  let frame = 0;
  let glEpoch = $state(0);
  let recoverTimer: ReturnType<typeof setTimeout> | undefined;
  let disposed = false;
  const images = new Map<string, { img: ImageBitmap | HTMLImageElement | null; failed: boolean }>();
  const applied = new Map<Slot, DrawList | null>();

  onDestroy(() => {
    disposed = true;
    clearTimeout(recoverTimer);
    for (const entry of images.values()) {
      if (entry.img && typeof ImageBitmap !== "undefined" && entry.img instanceof ImageBitmap) entry.img.close();
      entry.img = null;
    }
    images.clear();
  });

  const grid = $derived.by(() => {
    const cells = new Map<string, number[]>();
    for (const [id, n] of graph.nodes) {
      if (n.r <= 0) continue;
      const key = `${Math.floor(n.x / CELL)}:${Math.floor(n.y / CELL)}`;
      let list = cells.get(key);
      if (!list) cells.set(key, (list = []));
      list.push(id);
    }
    return cells;
  });

  function nodeAt(px: number, py: number): number | null {
    const x = cx + (px - width / 2) / scale;
    const y = cy + (py - height / 2) / scale;
    const gx = Math.floor(x / CELL);
    const gy = Math.floor(y / CELL);
    let best: number | null = null;
    let bestD = Infinity;
    for (let i = -1; i <= 1; i++) {
      for (let j = -1; j <= 1; j++) {
        for (const id of grid.get(`${gx + i}:${gy + j}`) ?? []) {
          const n = graph.nodes.get(id)!;
          const d = Math.hypot(n.x - x, n.y - y);
          if (d <= Math.max(n.r, 6 / scale) && d < bestD) {
            bestD = d;
            best = id;
          }
        }
      }
    }
    return best;
  }

  function load(file: string) {
    const entry = { img: null as ImageBitmap | HTMLImageElement | null, failed: false };
    images.set(file, entry);
    const url = sheet(file);
    if (!url) {
      entry.failed = true;
      return;
    }
    const done = (img: ImageBitmap | HTMLImageElement) => {
      if (disposed) {
        if (typeof ImageBitmap !== "undefined" && img instanceof ImageBitmap) img.close();
        return;
      }
      entry.img = img;
      schedule();
    };
    const fail = () => {
      entry.failed = true;
    };
    const element = () => {
      if (disposed) return;
      const img = new Image();
      img.crossOrigin = "anonymous";
      img.onload = () => done(img);
      img.onerror = fail;
      img.src = url;
    };
    if (typeof createImageBitmap === "function") {
      fetch(url)
        .then((r) => (r.ok ? r.blob() : null))
        .then((b) => (b ? createImageBitmap(b, { premultiplyAlpha: "premultiply" }).then(done, element) : fail()), fail);
    } else {
      element();
    }
  }

  function resolve(file: string): [ImageBitmap | HTMLImageElement, number] | null {
    const entry = images.get(file);
    if (!entry) load(file);
    return entry?.img ? [entry.img, 1] : null;
  }

  function fitScale() {
    const [x0, y0, x1, y1] = graph.bounds;
    return Math.min(width / (x1 - x0), height / (y1 - y0));
  }

  export function fit() {
    const [x0, y0, x1, y1] = graph.bounds;
    cx = (x0 + x1) / 2;
    cy = (y0 + y1) / 2;
    scale = fitScale();
    tip = null;
    schedule();
  }

  export function focus(id: number, zoom = 0.35) {
    const n = graph.nodes.get(id);
    if (!n) return;
    cx = n.x;
    cy = n.y;
    scale = Math.max(scale, Math.min(zoom, 2));
    schedule();
  }

  function zoomAt(px: number, py: number, factor: number) {
    const next = Math.min(2, Math.max(fitScale() * 0.6, scale * factor));
    const wx = cx + (px - width / 2) / scale;
    const wy = cy + (py - height / 2) / scale;
    scale = next;
    cx = wx - (px - width / 2) / scale;
    cy = wy - (py - height / 2) / scale;
    tip = null;
    schedule();
  }

  function schedule() {
    if (!frame) frame = requestAnimationFrame(draw);
  }

  function draw() {
    frame = 0;
    if (!gl || !canvas || width <= 0 || height <= 0) return;
    let bg: RGBA;
    try {
      bg = cssColor(background);
    } catch {
      bg = [0, 0, 0, 1];
    }
    if (gl.draw({ cx, cy, scale, w: width, h: height, dpr }, bg)) schedule();
  }

  function applyLayers() {
    if (!gl) return;
    for (const slot of [...applied.keys()]) {
      if (!(slot in layers)) {
        gl.set(slot, null);
        applied.delete(slot);
      }
    }
    for (const [slot, list] of Object.entries(layers) as [Slot, DrawList | null][]) {
      if (applied.get(slot) === list) continue;
      gl.set(slot, list);
      applied.set(slot, list);
    }
    schedule();
  }

  function start(c: HTMLCanvasElement) {
    gl?.destroy();
    applied.clear();
    gl = TreeGL.create(
      c,
      resolve,
      () => {
        gl = null;
        clearTimeout(recoverTimer);
        recoverTimer = setTimeout(() => {
          if (!disposed) glEpoch++;
        }, 500);
      },
      true,
    );
    unsupported = !gl;
    if (!gl) return;
    modelled = graph;
    gl.setModel(graph);
    applyLayers();
  }

  $effect(() => {
    const c = canvas;
    if (!c) return;
    untrack(() => start(c));
    return () => {
      if (frame) cancelAnimationFrame(frame);
      frame = 0;
      gl?.destroy();
      gl = null;
    };
  });

  let modelled: TreeGraph | null = null;

  $effect(() => {
    const g = graph;
    void layers;
    untrack(() => {
      if (!gl) return;
      if (modelled !== g) {
        modelled = g;
        gl.setModel(g);
        applied.clear();
        if (width > 0 && height > 0) fit();
      }
      applyLayers();
    });
  });

  $effect(() => {
    if (!host || !canvas) return;
    const observer = new ResizeObserver(() => {
      const r = host!.getBoundingClientRect();
      dpr = window.devicePixelRatio || 1;
      width = r.width;
      height = r.height;
      canvas!.width = Math.max(1, Math.round(r.width * dpr));
      canvas!.height = Math.max(1, Math.round(r.height * dpr));
      if (!fitted && width > 0 && height > 0) {
        fitted = true;
        fit();
      }
      draw();
    });
    observer.observe(host);
    return () => observer.disconnect();
  });

  let press: { x: number; y: number; cx: number; cy: number; moved: boolean; id: number } | null = null;
  let dragging = $state(false);

  function local(e: PointerEvent | WheelEvent) {
    const r = host!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top] as const;
  }

  function hover(px: number, py: number) {
    const id = nodeAt(px, py);
    if (id !== hovered) hovered = id;
    tip = id !== null && tooltip ? { id, x: px, y: py } : null;
  }

  function onpointerdown(e: PointerEvent) {
    if (e.button !== 0) return;
    canvas!.setPointerCapture(e.pointerId);
    const [x, y] = local(e);
    press = { x, y, cx, cy, moved: false, id: e.pointerId };
  }

  function onpointermove(e: PointerEvent) {
    const [x, y] = local(e);
    if (press && press.id === e.pointerId) {
      if (!press.moved && Math.hypot(x - press.x, y - press.y) > DRAG) {
        press.moved = true;
        dragging = true;
        tip = null;
      }
      if (press.moved) {
        cx = press.cx - (x - press.x) / scale;
        cy = press.cy - (y - press.y) / scale;
        schedule();
        return;
      }
    }
    hover(x, y);
  }

  function onpointerup(e: PointerEvent) {
    if (!press || press.id !== e.pointerId) return;
    const wasDrag = press.moved;
    press = null;
    dragging = false;
    if (wasDrag) return;
    const [x, y] = local(e);
    const id = nodeAt(x, y);
    if (id !== null) onnode?.(id, e);
  }

  function onpointerleave() {
    if (press) return;
    hovered = null;
    tip = null;
  }

  function onwheel(e: WheelEvent) {
    e.preventDefault();
    const [x, y] = local(e);
    zoomAt(x, y, Math.exp(-zoomDelta(e) * 0.0015));
  }

  function onkeydown(e: KeyboardEvent) {
    const step = 80 / scale;
    if (e.key === "+" || e.key === "=") zoomAt(width / 2, height / 2, 1.25);
    else if (e.key === "-") zoomAt(width / 2, height / 2, 0.8);
    else if (e.key === "0" || e.key === "f") fit();
    else if (e.key === "ArrowLeft") cx -= step;
    else if (e.key === "ArrowRight") cx += step;
    else if (e.key === "ArrowUp") cy -= step;
    else if (e.key === "ArrowDown") cy += step;
    else return;
    e.preventDefault();
    schedule();
  }
</script>

<div class="host" bind:this={host}>
  {#if unsupported}
    <p class="none">{m.tree_canvas_no_webgl()}</p>
  {/if}
  {#key glEpoch}
    <canvas
      bind:this={canvas}
      tabindex="0"
      aria-label={label}
      class={{ grab: dragging }}
      {onpointerdown}
      {onpointermove}
      {onpointerup}
      onpointercancel={() => ((press = null), (dragging = false))}
      {onpointerleave}
      {onwheel}
      {onkeydown}
    ></canvas>
  {/key}
  {#if tip && tooltip}
    <div class="tip" style:left="{tipLeft}px" style:top="{tipTop}px" bind:clientWidth={tipW} bind:clientHeight={tipH}>
      {@render tooltip(tip.id)}
    </div>
  {/if}
</div>

<style>
  .host {
    position: relative;
    width: 100%;
    height: 100%;
    overflow: hidden;
    min-height: 0;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    display: block;
    cursor: default;
    touch-action: none;
    outline: none;
  }
  canvas:focus-visible {
    box-shadow: inset 0 0 0 1px var(--focus);
  }
  canvas.grab {
    cursor: grabbing;
  }
  .tip {
    position: absolute;
    z-index: 2;
    max-width: 320px;
    pointer-events: none;
  }
  .none {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    margin: 0;
    padding: 24px;
    color: var(--fg-2);
    text-align: center;
  }
</style>
