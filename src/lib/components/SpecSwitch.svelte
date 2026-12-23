<script lang="ts" module>
  import { engine, type SpecCompare, type SpecInfo } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { formatNumber } from "$lib/i18n/format";
  import { m } from "$lib/paraglide/messages";
  import { tooltipLine } from "$lib/pob-labels";
  import { scrollHint } from "$lib/scroll-hint";
  import PobText from "./PobText.svelte";

  const cache = new Map<string, SpecCompare>();
  let cacheRev = -1;
</script>

<script lang="ts">
  let { spec, base }: { spec: SpecInfo | undefined; base?: number } = $props();

  let shown = $state<SpecCompare | null>(null);
  const pinnedHere = $derived(base != null && base === spec?.index);
  const lines = $derived(shown ? (base == null ? shown.lines : shown.lines.filter((l) => !l.head)) : []);

  $effect(() => {
    const index = spec?.index;
    const from = base;
    const rev = build.rev;
    shown = null;
    if (index == null || from === index) return;
    if (cacheRev !== rev) {
      cache.clear();
      cacheRev = rev;
    }
    const key = `${index}:${from ?? ""}`;
    const hit = cache.get(key);
    if (hit) {
      shown = hit;
      return;
    }
    let live = true;
    // Arrowing through the list should not queue a full calculation per tree it passes.
    const timer = setTimeout(() => {
      engine
        .specCompare(index, from)
        .then((r) => {
          if (cacheRev === rev) cache.set(key, r);
          if (live) shown = r;
        })
        .catch(() => {});
    }, 120);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });
</script>

<div class="gives scroll-hint" {@attach scrollHint}>
  {#if spec}
    <div class="who">{spec.ascendClassName ?? spec.className}</div>
    {#if shown}
      <div class="dim num">{m.tree_switch_points({ count: shown.points })}</div>
      {#if shown.sockets > 0}<div class="dim num">{m.tree_switch_sockets({ count: shown.sockets })}</div>{/if}
      {#if base == null && !spec.active && shown.gold != null}
        <div class="cost">
          <div class="num">{m.tree_switch_gold({ gold: formatNumber(shown.gold) })}</div>
          {#if shown.refund > 0}<div class="dim num">{m.tree_switch_refund({ count: shown.refund })}</div>{/if}
          {#if shown.refundAscendancy > 0}<div class="dim num">{m.tree_switch_refund_asc({ count: shown.refundAscendancy })}</div>{/if}
        </div>
      {/if}
    {/if}
    <div class="stats">
      {#if pinnedHere}
        <div class="dim">{m.tree_switch_pinned_here()}</div>
      {:else if base == null && spec.active}
        <div class="dim">{m.tree_switch_current()}</div>
      {:else if shown}
        {#if lines.length === 0}
          <div class="dim">{base == null ? m.tree_switch_same() : m.tree_switch_same_pinned()}</div>
        {:else}
          {#each lines as l}
            <div class={{ head: l.head }}><PobText text={tooltipLine(l.text)} /></div>
          {/each}
        {/if}
      {/if}
    </div>
  {/if}
</div>

<style>
  .gives {
    max-height: min(480px, 60vh);
    overflow-y: auto;
    padding: 4px 6px;
    font-family: var(--font-num);
    font-size: var(--fs-xs);
    line-height: 1.45;
  }
  .who {
    color: var(--fg-0);
    font-family: var(--font-ui);
  }
  .head {
    color: var(--fg-1);
    font-family: var(--font-ui);
  }
  .dim {
    color: var(--fg-2);
    font-family: var(--font-ui);
  }
  .cost {
    margin-top: 6px;
    font-family: var(--font-ui);
  }
  .stats {
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--line-0);
  }
</style>
