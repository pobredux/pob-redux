<script lang="ts">
  import type { Tooltip, TooltipHeader, TooltipLine } from "$lib/engine.svelte";
  import ItemFrame from "./ItemFrame.svelte";
  import PobText from "./PobText.svelte";
  import { keycaps } from "$lib/keys";
  import { wheelScroll } from "$lib/tooltip-scroll";
  import { m } from "$lib/paraglide/messages";
  import { tooltipLine } from "$lib/pob-labels";

  type TooltipAnchor = { left: number; right: number; top: number; bottom: number };

  let {
    lines,
    header = null,
    runic = false,
    uniqueGem = false,
    itemArt,
    x,
    y,
    width = 540,
    compact = false,
    topMargin = 8,
    anchor = null,
  }: {
    lines: TooltipLine[];
    header?: TooltipHeader;
    runic?: boolean;
    uniqueGem?: boolean;
    itemArt?: Tooltip["itemArt"];
    x: number;
    y: number;
    width?: number;
    compact?: boolean;
    topMargin?: number;
    anchor?: TooltipAnchor | null;
  } = $props();

  // Placed at the pointer, then slid up and left as far as needed to stay on
  // screen once its size is known.
  let el = $state<HTMLDivElement | null>(null);
  let left = $state(0);
  let top = $state(0);
  $effect(() => {
    lines;
    const anchorX = x;
    const anchorY = y;
    const rect = anchor;
    const minY = topMargin;
    const node = el;
    if (!node) return;
    const place = () => {
      const pad = 8;
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const w = node.offsetWidth;
      const h = node.offsetHeight;
      const clampX = (v: number) => Math.max(pad, Math.min(v, vw - w - pad));
      const clampY = (v: number) => Math.max(minY, Math.min(v, vh - h - pad));
      if (rect) {
        const gap = 6;
        if (rect.right + gap + w <= vw - pad) {
          left = rect.right + gap;
          top = clampY(rect.top);
        } else if (rect.left - gap - w >= pad) {
          left = rect.left - gap - w;
          top = clampY(rect.top);
        } else if (rect.bottom + gap + h <= vh - pad) {
          left = clampX(rect.left);
          top = rect.bottom + gap;
        } else if (rect.top - gap - h >= minY) {
          left = clampX(rect.left);
          top = rect.top - gap - h;
        } else {
          const cx = (rect.left + rect.right) / 2;
          const cy = (rect.top + rect.bottom) / 2;
          left = clampX(cx < vw / 2 ? vw - w - pad : pad);
          top = clampY(cy < vh / 2 ? vh - h - pad : minY);
        }
      } else {
        top = clampY(anchorY);
        left = clampX(anchorX);
      }
    };
    place();
    const observer = new ResizeObserver(place);
    observer.observe(node);
    window.addEventListener("resize", place);
    return () => { observer.disconnect(); window.removeEventListener("resize", place); };
  });

  function style(l: TooltipLine): string {
    if (compact) {
      if (l.size >= 20) return "font-size:12px;font-weight:600";
      if (l.size >= 16) return "font-size:11px";
      return "font-size:10px";
    }
    if (l.size >= 20) return "font-size:13px;font-weight:600";
    if (l.size >= 16) return "font-size:12px";
    return "font-size:11px";
  }
</script>

{#if header}
  <div
    class={["game", { compact }]}
    bind:this={el}
    {@attach wheelScroll(lines)}
    data-scroll-hint={m.tooltip_scroll_hint({ key: keycaps("Mod")[0] })}
    style:left={`${left}px`}
    style:top={`${top}px`}
    style:max-width={`min(${width}px, calc(100vw - 16px))`}
    style:max-height={`calc(100vh - ${topMargin + 8}px)`}
  >
    <ItemFrame {lines} {header} {runic} {uniqueGem} {itemArt} {compact} />
  </div>
{:else}
  <div
    class={["ptt", { compact }]}
    bind:this={el}
    {@attach wheelScroll(lines)}
    data-scroll-hint={m.tooltip_scroll_hint({ key: keycaps("Mod")[0] })}
    style:left={`${left}px`}
    style:top={`${top}px`}
    style:width={`min(${width}px, calc(100vw - 16px))`}
    style:max-height={`calc(100vh - ${topMargin + 8}px)`}
  >
    {#each lines as l}
      {#if l.sep}
        <div class="sep"></div>
      {:else}
        <div class={["line", { center: l.center }]} style={style(l)}><PobText text={tooltipLine(l.text)} /></div>
      {/if}
    {/each}
  </div>
{/if}

<style>
  .ptt,
  .game {
    position: fixed;
    max-height: calc(100vh - 16px);
    overflow: hidden;
    pointer-events: none;
    box-shadow: var(--shadow-pop);
    contain: layout style;
    will-change: transform;
    z-index: 10;
  }
  .game {
    width: max-content;
  }
  .ptt:global([data-overflowing])::after,
  .game:global([data-overflowing])::after {
    content: attr(data-scroll-hint);
    position: sticky;
    bottom: 0;
    display: block;
    padding: 5px 10px;
    background: var(--bg-2);
    border-top: 1px solid var(--line-1);
    color: var(--fg-1);
    font-size: 11px;
    text-align: center;
  }
  .ptt.compact:global([data-overflowing])::after,
  .game.compact:global([data-overflowing])::after {
    padding: 3px 8px;
    font-size: 10px;
  }
  .ptt:global([data-overflowing])::after {
    bottom: -10px;
    margin: 6px -14px -10px;
  }
  .ptt.compact:global([data-overflowing])::after {
    bottom: -7px;
    margin: 4px -10px -7px;
  }
  .ptt {
    padding: 10px 14px;
    background: color-mix(in srgb, var(--bg-1) 96%, transparent);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    line-height: 1.45;
  }
  .ptt.compact {
    padding: 7px 10px;
    line-height: 1.35;
  }
  .line {
    color: var(--fg-1);
    white-space: pre-wrap;
    overflow-wrap: break-word;
  }
  .center {
    text-align: center;
  }
  .sep {
    height: 1px;
    background: var(--line-1);
    margin: 6px 0;
  }
</style>
