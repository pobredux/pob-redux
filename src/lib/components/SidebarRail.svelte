<script lang="ts">
  import { onMount } from "svelte";
  import Sidebar from "./Sidebar.svelte";
  import { build } from "$lib/state/build.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { osKeys } from "$lib/keys";
  import { formatNumber } from "$lib/i18n/format";
  import { stripPobText } from "$lib/pobtext";
  import { m } from "$lib/paraglide/messages";
  import type { SidebarRow } from "$lib/engine.svelte";

  let { overlay = false }: { overlay?: boolean } = $props();

  const DPS_STATS = ["FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS"];

  interface RailStat {
    key: string;
    label: string;
    short: string;
    title: string;
    color: string | null;
  }

  const rows = $derived(build.sidebar?.rows ?? []);

  function find(stat: string) {
    const row = rows.find((r) => r.stat === stat && r.rhs);
    const value = row ? Number(stripPobText(row.rhs).replace(/,/g, "").match(/-?\d+(\.\d+)?/)?.[0]) : NaN;
    return row && Number.isFinite(value) ? { row, value } : null;
  }

  const short = (n: number) =>
    Math.abs(n) >= 10000 ? formatNumber(n, { notation: "compact", maximumSignificantDigits: 3 }) : formatNumber(n, { maximumFractionDigits: 0 });

  const fullTitle = (row: SidebarRow) => `${stripPobText(row.lhs ?? "").replace(/:\s*$/, "")}: ${stripPobText(row.rhs ?? "")}`;

  const stats = $derived.by(() => {
    const list: RailStat[] = [];
    const dps = DPS_STATS.map(find).find((s) => s && s.value > 0);
    if (dps) list.push({ key: "dps", label: m.ov_dps(), short: short(dps.value), title: fullTitle(dps.row), color: null });
    const life = find("Life");
    const es = find("EnergyShield");
    const pool = es && (!life || es.value > life.value) ? { s: es, label: m.sidebar_rail_es(), color: "var(--c-es)" } : life ? { s: life, label: m.ov_life(), color: "var(--c-life)" } : null;
    if (pool) list.push({ key: "pool", label: pool.label, short: short(pool.s.value), title: fullTitle(pool.s.row), color: pool.color });
    const ehp = find("TotalEHP");
    if (ehp) list.push({ key: "ehp", label: m.calcs_ehp(), short: short(ehp.value), title: fullTitle(ehp.row), color: null });
    return list;
  });

  let peek = $state(false);
  let wrap = $state<HTMLElement>();
  let timer: ReturnType<typeof setTimeout> | undefined;

  function enter() {
    clearTimeout(timer);
    timer = setTimeout(() => (peek = true), 250);
  }
  // Menus and selects opened inside the peek keep focus there, so it stays open until focus leaves.
  function leave() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (!wrap?.contains(document.activeElement)) peek = false;
    }, 200);
  }

  function dock() {
    clearTimeout(timer);
    peek = false;
    ui.toggleSidebar();
  }

  onMount(() => {
    const onDown = (e: PointerEvent) => {
      if (peek && !wrap?.contains(e.target as Node)) peek = false;
    };
    const onKey = (e: KeyboardEvent) => {
      if (peek && e.key === "Escape") peek = false;
    };
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey);
    return () => {
      clearTimeout(timer);
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey);
    };
  });
</script>

<div class="railwrap" class:overlay class:onright={ui.sidebarSide === "right"} bind:this={wrap} onmouseleave={leave} role="presentation">
  <button class="rail" aria-label={m.titlebar_sidebar_show()} title={osKeys(m.titlebar_sidebar_show_title())} onclick={dock} onmouseenter={enter}>
    <svg class="icon" width="14" height="12" viewBox="0 0 14 12" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
      <rect x="0.5" y="0.5" width="13" height="11" rx="1.5" />
      <path d="M5 0.5v11" />
    </svg>
    {#each stats as s (s.key)}
      <span class="stat" title={s.title}>
        <span class="v num" style:color={s.color}>{s.short}</span>
        <span class="l">{s.label}</span>
      </span>
    {/each}
  </button>
  {#if peek}
    <div class="peek" role="presentation" onmouseenter={() => clearTimeout(timer)}>
      <Sidebar peek />
    </div>
  {/if}
</div>

<style>
  .railwrap {
    position: relative;
    z-index: 30;
    display: flex;
    flex: none;
  }
  .railwrap.overlay {
    position: absolute;
    inset: var(--gap) auto var(--gap) var(--gap);
    pointer-events: none;
  }
  .railwrap.overlay.onright {
    inset: var(--gap) var(--gap) var(--gap) auto;
  }
  .railwrap.overlay > * {
    pointer-events: auto;
  }
  .rail {
    appearance: none;
    align-self: flex-start;
    width: 60px;
    padding: 10px 4px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 14px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    color: var(--fg-3);
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .rail:hover {
    border-color: var(--line-2);
  }
  .rail:hover .icon {
    color: var(--fg-0);
  }
  .stat {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 1px;
    width: 100%;
    min-width: 0;
  }
  .v {
    font-size: var(--fs-sm);
    color: var(--fg-0);
    white-space: nowrap;
  }
  .l {
    max-width: 100%;
    font-size: var(--fs-2xs);
    color: var(--fg-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .peek {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    display: flex;
    width: var(--sidebar-w);
    animation: peek-in 120ms ease-out;
  }
  .onright .peek {
    left: auto;
    right: 0;
  }
  .onright .icon {
    scale: -1 1;
  }
  /* Opacity only: a transform here would become the containing block for the breakdown popover's fixed position. */
  @keyframes peek-in {
    from {
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .peek {
      animation: none;
    }
  }
</style>
