<script lang="ts">
  import TreeSnippet from "./TreeSnippet.svelte";

  let { nodeId, anchor }: { nodeId: number; anchor: DOMRect } = $props();

  const w = $derived(Math.round(Math.max(260, Math.min(anchor.width, 340))));
  const h = $derived(Math.round(w * 0.9));
  const x = $derived(Math.max(8, Math.min(anchor.left, window.innerWidth - w - 8)));
  // Above the anchor, as PoB's socket viewer sits, so a tooltip beside it stays clear.
  const y = $derived(anchor.top - h - 6 >= 8 ? anchor.top - h - 6 : anchor.bottom + 6);
</script>

<div class="viewer" style:left="{x}px" style:top="{y}px">
  <TreeSnippet {nodeId} width={w} height={h} />
</div>

<style>
  .viewer {
    position: fixed;
    z-index: 10;
    overflow: hidden;
    pointer-events: none;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    box-shadow: var(--shadow-pop);
  }
</style>
