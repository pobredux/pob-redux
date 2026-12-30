<script lang="ts">
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { m } from "$lib/paraglide/messages";
  import { loadTree } from "$lib/tree/load";
  import { drawSocketMap, type SocketMapSpot } from "$lib/tree/socket-map";
  import type { TreeModel } from "$lib/tree/model";
  import type { TimelessSeed } from "$lib/engine.svelte";

  let { socket, radius, ring = true, seed, label }: { socket: number; radius: number; ring?: boolean; seed: TimelessSeed | null; label: string } = $props();

  const HIT = 14;
  const MIN_SPAN = 1200;
  let model = $state.raw<TreeModel | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let width = $state(0);
  let height = $state(0);
  let hovered = $state.raw<SocketMapSpot | null>(null);
  let spots: SocketMapSpot[] = [];

  $effect(() => {
    const version = build.tree?.treeVersion;
    if (!version) return;
    let live = true;
    loadTree(version)
      .then((t) => live && (model = t.model))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const allocated = $derived(new Set(build.tree?.allocatedNodes ?? []));
  const changes = $derived(new Map((seed?.nodes ?? []).map((n) => [n.id, n])));
  const labels = $derived(
    [...changes.values()].filter((n) => n.allocated && !n.small).map((n) => ({ id: n.id, text: gameLocale.passive(n.replaced ? n.becomes : n.name), strong: true })),
  );
  const tip = $derived.by(() => {
    if (!hovered) return null;
    const change = changes.get(hovered.id);
    if (change) return { name: change.replaced ? change.becomes : change.name, was: change.replaced ? change.name : "", stats: change.stats };
    const node = model?.nodes.get(hovered.id);
    return node ? { name: node.name, was: "", stats: node.stats ?? [] } : null;
  });

  const span = $derived.by(() => {
    const centre = model?.nodes.get(socket);
    if (ring || !model || !centre) return radius;
    const far = [...changes.values()]
      .filter((n) => n.allocated)
      .map((n) => model?.nodes.get(n.id))
      .map((n) => (n && !n.asc ? Math.hypot(n.x - centre.x, n.y - centre.y) : 0));
    return far.length ? Math.max(MIN_SPAN, Math.max(...far) * 1.15) : radius;
  });

  $effect(() => {
    if (!canvas || !model || !width || !height) return;
    spots = drawSocketMap(canvas, model, { socket, radius: span, ring, width, height, allocated, labels, changed: new Set(changes.keys()) });
    hovered = null;
  });

  function move(e: PointerEvent) {
    let best: SocketMapSpot | null = null;
    let near = HIT;
    for (const s of spots) {
      const d = Math.hypot(s.x - e.offsetX, s.y - e.offsetY);
      if (d < near) {
        near = d;
        best = s;
      }
    }
    if (best !== hovered) hovered = best;
  }
</script>

<div class="map" bind:clientWidth={width} bind:clientHeight={height}>
  <canvas bind:this={canvas} aria-label={m.timeless_map_label({ socket: label })} onpointermove={move} onpointerleave={() => (hovered = null)}></canvas>
  {#if tip && hovered}
    <div class={["tip", { left: hovered.x > width / 2, up: hovered.y > height / 2 }]} style:--x="{hovered.x}px" style:--y="{hovered.y}px">
      <div class="nm">{gameLocale.passive(tip.name)}</div>
      {#if tip.was}<div class="dim">{m.timeless_replaces({ name: gameLocale.passive(tip.was) })}</div>{/if}
      {#each tip.stats as line, i (i)}<div>{gameLocale.statLine(line)}</div>{/each}
    </div>
  {/if}
</div>

<style>
  .map {
    position: relative;
    min-height: 0;
    overflow: hidden;
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    --bg-1: var(--bg-0);
  }
  .tip {
    position: absolute;
    left: calc(var(--x) + 12px);
    top: calc(var(--y) + 12px);
    max-width: 240px;
    padding: 6px 9px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-3);
    box-shadow: var(--shadow-pop);
    color: var(--fg-1);
    font-size: var(--fs-xs);
    line-height: 1.45;
    pointer-events: none;
  }
  .tip.left {
    left: auto;
    right: calc(100% - var(--x) + 12px);
  }
  .tip.up {
    top: auto;
    bottom: calc(100% - var(--y) + 12px);
  }
  .nm {
    color: var(--fg-0);
    font-weight: 600;
  }
</style>
