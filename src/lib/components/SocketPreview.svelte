<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { build } from "$lib/state/build.svelte";
  import { loadTree } from "$lib/tree/load";
  import { drawSocketMap } from "$lib/tree/socket-map";
  import type { TreeModel } from "$lib/tree/model";

  let { socket, radius, ring = true, label }: { socket: number; radius: number; ring?: boolean; label: string } = $props();

  const SIZE = 240;
  let model = $state<TreeModel | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);

  $effect(() => {
    const v = build.tree?.treeVersion;
    if (!v) return;
    let live = true;
    loadTree(v)
      .then((t) => live && (model = t.model))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const allocated = $derived(new Set(build.tree?.allocatedNodes ?? []));

  const takenInRange = $derived.by(() => {
    const centre = model?.nodes.get(socket);
    if (!model || !centre) return 0;
    let count = 0;
    for (const id of allocated) {
      const n = model.nodes.get(id);
      if (n && n.id !== socket && !n.asc && (n.x - centre.x) ** 2 + (n.y - centre.y) ** 2 <= radius * radius) count++;
    }
    return count;
  });

  $effect(() => {
    if (!canvas || !model) return;
    const centre = model.nodes.get(socket);
    const labels = [...model.nodes.values()]
      .filter((n) => centre && n.kind === "keystone" && !n.asc && !n.hidden && Math.hypot(n.x - centre.x, n.y - centre.y) <= radius)
      .map((n) => ({ id: n.id, text: gameLocale.passive(n.name), strong: false }));
    drawSocketMap(canvas, model, { socket, radius, ring, width: SIZE, height: SIZE, allocated, labels });
  });
</script>

<div class="preview">
  <canvas bind:this={canvas} style:width={`${SIZE}px`} style:height={`${SIZE}px`}></canvas>
  <div class="cap">
    <span class="name">{label}</span>
    {#if ring}<span class="dim">{m.timeless_preview_taken()} <span class="num">{takenInRange}</span></span>{/if}
  </div>
</div>

<style>
  .preview {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  canvas {
    display: block;
    background: var(--bg-1);
    border-radius: var(--r-1);
  }
  .cap {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--fs-xs);
  }
  .name {
    color: var(--fg-0);
  }
  .dim {
    color: var(--fg-3);
  }
  .num {
    color: var(--fg-1);
    font-family: var(--font-num);
  }
</style>
