<script lang="ts">
  import NodeTooltip from "$lib/components/NodeTooltip.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
  import { build } from "$lib/state/build.svelte";
  import type { OverviewUi } from "./ui.svelte";

  let { ui }: { ui: OverviewUi } = $props();

  let nodeTipEl = $state<HTMLDivElement | null>(null);
  let nodeTipTop = $state(0);

  $effect(() => {
    const t = ui.nodeTip;
    const h = nodeTipEl?.offsetHeight ?? 0;
    if (t) nodeTipTop = Math.max(8, Math.min(t.y, window.innerHeight - h - 8));
  });
</script>

{#if ui.nodeTip}
  {const id = $derived(ui.nodeTip.node.id)}
  <NodeTooltip
    node={ui.nodeTip.node}
    fixed
    bind:el={nodeTipEl}
    left={ui.nodeTip.x}
    top={nodeTipTop}
    override={build.tree?.overrides?.[String(id)]}
    notCalc={new Set(build.tree?.unsupported?.[String(id)] ?? [])}
  >
    {#snippet foot()}
      <span></span>
    {/snippet}
  </NodeTooltip>
{/if}
{#if ui.tip}
  <PobTooltip lines={ui.tip.tt.lines} header={ui.tip.tt.header} runic={ui.tip.tt.runic} uniqueGem={ui.tip.tt.uniqueGem} itemArt={ui.tip.tt.itemArt} x={ui.tip.x} y={ui.tip.y} />
{/if}
<CalcBreakdownWindows bind:this={ui.breakdowns} revision={build.rev} onpinnedchange={(keys) => (ui.pinnedKeys = keys)} />
