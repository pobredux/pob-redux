<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { tick, untrack } from "svelte";
  import { flip } from "svelte/animate";
  import { sortDrag } from "$lib/sortable";
  import { calcsOrder } from "$lib/state/saved-order.svelte";
  import CardHead from "$lib/components/CardHead.svelte";
  import type { CalcSection } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { moduleScope } from "$lib/state/module-scope.svelte";
  import { ui as appUi } from "$lib/state/ui.svelte";
  import { modKey, osKeys, shortcutKey } from "$lib/keys";
  import SearchClear from "$lib/components/SearchClear.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
  import { calcLabel } from "$lib/pob-labels";
  import { m } from "$lib/paraglide/messages";
  import { calcsData as data, type CalcActor } from "$lib/calcs/data.svelte";
  import { provideCalcsUi } from "$lib/calcs/ui.svelte";
  import { cardHeaderExtra, matcher, sectionHasContent, sectionIsRelevant } from "$lib/calcs/format";
  import CalcsToolbar from "$lib/calcs/CalcsToolbar.svelte";
  import CalcEffects from "$lib/calcs/CalcEffects.svelte";
  import CalcCardBody from "$lib/calcs/CalcCardBody.svelte";

  const ui = provideCalcsUi();
  data.use();

  let query = $state("");
  let searchEl = $state<HTMLInputElement>();
  const needle = $derived(query.trim().toLowerCase());
  const match = $derived(matcher(needle));

  const scope = moduleScope();

  function onKey(e: KeyboardEvent) {
    if (!scope.owns()) return;
    if (modKey(e) && !e.shiftKey && !e.altKey && shortcutKey(e).toLowerCase() === "f") {
      e.preventDefault();
      searchEl?.focus();
      searchEl?.select();
    }
  }

  $effect(() => {
    const j = appUi.jump;
    if (j?.view !== "calcs") return;
    untrack(() => {
      appUi.jump = null;
      query = j.label;
    });
  });

  const SECTION_OPEN_KEY = "pob-redux:calcs-section-open";
  let sectionOpenOverrides = $state<Record<string, boolean>>({});
  try {
    const stored = JSON.parse(localStorage.getItem(SECTION_OPEN_KEY) ?? "{}");
    if (stored && typeof stored === "object" && !Array.isArray(stored)) sectionOpenOverrides = stored;
  } catch {}

  function sectionIsOpen(section: CalcSection) {
    return sectionOpenOverrides[section.id] ?? sectionIsRelevant(section);
  }

  function toggleSection(section: CalcSection) {
    sectionOpenOverrides = { ...sectionOpenOverrides, [section.id]: !sectionIsOpen(section) };
    try {
      localStorage.setItem(SECTION_OPEN_KEY, JSON.stringify(sectionOpenOverrides));
    } catch {}
  }

  const DEFENCE_RESOURCE_IDS = new Set(["Life", "EnergyShield", "Ward"]);

  function sortSectionBand(band: CalcSection[], firstId: string, priorityIds: string[] = []) {
    band.sort((a, b) => {
      if (a.id === firstId) return -1;
      if (b.id === firstId) return 1;
      const relevance = Number(sectionIsRelevant(b)) - Number(sectionIsRelevant(a));
      if (relevance !== 0) return relevance;
      const aPriority = priorityIds.indexOf(a.id);
      const bPriority = priorityIds.indexOf(b.id);
      if (aPriority >= 0 || bPriority >= 0) {
        if (aPriority < 0) return 1;
        if (bPriority < 0) return -1;
        return aPriority - bPriority;
      }
      return 0;
    });
  }

  function bandsOf(sections: CalcSection[]) {
    const visible = sections.filter((section) => sectionHasContent(section) && (!needle || section.subSections.some((sub) => match.subHit(section, sub))));
    const offence = visible.filter((section) => section.group === 1 && section.id !== "DamageTaken");
    const defence = visible.filter((section) => section.group === 3 || section.id === "DamageTaken" || DEFENCE_RESOURCE_IDS.has(section.id));
    const assigned = new Set([...offence, ...defence]);
    const other = visible.filter((section) => !assigned.has(section));

    sortSectionBand(offence, "HitDamage");
    sortSectionBand(defence, "DamageTaken", ["Resist", "Life", "EnergyShield", "Ward"]);
    sortSectionBand(other, "");

    return [
      { id: "offence", label: m.calcs_group_offence(), sections: offence },
      { id: "defence", label: m.calcs_group_defence(), sections: defence },
      { id: "other", label: m.calcs_group_other(), sections: other },
    ]
      .map((band) => ({ ...band, sections: calcsOrder[band.id].sort(band.sections, (s) => s.id) }))
      .filter((band) => band.sections.length > 0);
  }
  const sectionBands = $derived(bandsOf(data.sections));
  const minionBands = $derived(data.view === "both" ? bandsOf(data.minion.sections) : []);
  const columns = $derived([
    { actor: "player" as const, label: m.calcs_player(), effects: data.effects, bands: sectionBands },
    { actor: "minion" as const, label: m.calcs_minion(), effects: data.minion.effects, bands: minionBands },
  ]);
  type Band = (typeof sectionBands)[number];

  let cardsEl = $state<HTMLDivElement>();
  const gridEls = $state<Record<string, HTMLDivElement | undefined>>({});
  let sorting = $state<string | null>(null);
  const bandsFor = (actor: CalcActor) => (data.view === "both" && actor === "minion" ? minionBands : sectionBands);
  const shownIds = (actor: CalcActor, band: string) => bandsFor(actor).find((b) => b.id === band)?.sections.map((s) => s.id) ?? [];

  function startSort(e: PointerEvent, actor: CalcActor, band: string, id: string) {
    sortDrag(e, {
      id,
      zones: () => [{ column: band, el: gridEls[`${actor}:${band}`], grid: true }],
      scroller: () => cardsEl,
      move: (_column, index) => calcsOrder[band].move(id, shownIds(actor, band), index),
      onstart: () => {
        sorting = id;
        ui.leave();
      },
      onend: () => {
        sorting = null;
        calcsOrder[band].save();
      },
    });
  }

  async function nudgeSection(e: KeyboardEvent, actor: CalcActor, band: string, id: string) {
    if (!e.altKey || !e.key.startsWith("Arrow")) return;
    e.preventDefault();
    const shown = shownIds(actor, band);
    const step = e.key === "ArrowUp" || e.key === "ArrowLeft" ? -1 : 1;
    if (!calcsOrder[band].move(id, shown, shown.indexOf(id) + step)) return;
    calcsOrder[band].save();
    await tick();
    gridEls[`${actor}:${band}`]?.querySelector<HTMLElement>(`[data-sort="${id}"] > .cardhead`)?.focus();
  }

  const masonryHeights = new Map<HTMLElement, number>();
  let masonryFrame = 0;
  function flushMasonry() {
    masonryFrame = 0;
    const gridMetrics = new Map<HTMLElement, [number, number] | null>();
    const writes: [HTMLElement, string][] = [];
    for (const [node, height] of masonryHeights) {
      const grid = node.parentElement;
      if (!grid) continue;
      let metrics = gridMetrics.get(grid);
      if (metrics === undefined) {
        const style = getComputedStyle(grid);
        const rowHeight = Number.parseFloat(style.gridAutoRows);
        const rowGap = Number.parseFloat(style.rowGap);
        metrics = Number.isFinite(rowHeight) && Number.isFinite(rowGap) ? [rowHeight, rowGap] : null;
        gridMetrics.set(grid, metrics);
      }
      if (!metrics) continue;
      const [rowHeight, rowGap] = metrics;
      const span = Math.ceil((height + rowGap) / (rowHeight + rowGap));
      writes.push([node, `span ${Math.max(1, span)}`]);
    }
    masonryHeights.clear();
    for (const [node, value] of writes) node.style.gridRowEnd = value;
  }
  const sharedMasonryObserver =
    typeof ResizeObserver === "undefined"
      ? null
      : new ResizeObserver((entries) => {
          for (const entry of entries) {
            masonryHeights.set(entry.target as HTMLElement, entry.borderBoxSize[0].blockSize);
          }
          if (!masonryFrame) masonryFrame = requestAnimationFrame(flushMasonry);
        });

  function masonryCard(node: HTMLElement) {
    sharedMasonryObserver?.observe(node);
    return () => {
      sharedMasonryObserver?.unobserve(node);
      masonryHeights.delete(node);
    };
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="page">
  <CalcsToolbar>
    {#snippet lead()}
      <span class="hinted">
        <input
          class="input search"
          type="search"
          bind:this={searchEl}
          bind:value={query}
          placeholder={m.common_search()}
          aria-label={osKeys(m.calcs_search_title())}
          title={osKeys(m.calcs_search_title())}
          onkeydown={(e) => e.key === "Escape" && (query = "")}
        />
        <SearchClear bind:value={query} />
      </span>
    {/snippet}
  </CalcsToolbar>

  <div class="body">
    {#snippet bandList(bands: Band[], actor: CalcActor)}
      {#each bands as band (band.id)}
        <div class="sectionband">
          <div class="section-title">
            <span>{band.label}</span>
            {#if calcsOrder[band.id].changed}<button class="reset" onclick={() => calcsOrder[band.id].reset()}>{m.common_reset_order()}</button>{/if}
          </div>
          <div class="sectiongrid" bind:this={gridEls[`${actor}:${band.id}`]}>
            {#each band.sections as sec (sec.id)}
              {const table = $derived(sec.subSections.some((s) => s.rows.some((r) => r.cells.length >= 4)))}
              {const head = $derived(sec.subSections[0]!)}
              {const open = $derived(needle !== "" || sectionIsOpen(sec))}
              {const headerExtra = $derived(cardHeaderExtra(sec, head.extra ?? null))}
              <section class={["section", { table, dragging: sorting === sec.id }]} data-sort={sec.id} {@attach masonryCard} animate:flip={{ duration: sorting === sec.id ? 0 : 200 }}>
                {#snippet extraText()}<span class="num"><PobText text={headerExtra} /></span>{/snippet}
                <CardHead
                  {open}
                  sortable
                  onclick={() => toggleSection(sec)}
                  onpointerdown={(e) => startSort(e, actor, band.id, sec.id)}
                  onkeydown={(e) => nudgeSection(e, actor, band.id, sec.id)}
                  extra={headerExtra && (!open || sec.id !== "HitDamage") ? extraText : undefined}
                >
                  {#snippet name()}<PobText text={calcLabel(head.label)} />{/snippet}
                </CardHead>
                {#if open}<CalcCardBody {sec} {needle} {actor} />{/if}
              </section>
            {/each}
          </div>
        </div>
      {/each}
    {/snippet}
    <div class={["cards scroll-hint", { sorting: sorting !== null }]} {@attach scrollHint} {@attach keepScroll("calcs")} bind:this={cardsEl}>
      {#if data.view === "both"}
        <div class="pair">
          {#each columns as col (col.actor)}
            <section class="col" aria-label={col.label}>
              <h2 class="colhead">{col.label}</h2>
              <CalcEffects effects={col.effects} />
              {@render bandList(col.bands, col.actor)}
            </section>
          {/each}
        </div>
      {:else}
        <CalcEffects />
        {@render bandList(sectionBands, data.actor)}
      {/if}
      {#if needle && sectionBands.length === 0 && minionBands.length === 0}
        <p class="dim small nomatch">{m.calcs_no_match()}</p>
      {/if}
    </div>
    <CalcBreakdownWindows bind:this={ui.breakdowns} revision={build.rev} onpinnedchange={(keys) => (ui.pinnedKeys = keys)} />
  </div>
</div>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .body {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  .cards {
    flex: 1;
    min-width: 0;
    overflow: auto;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--gap);
    padding: var(--gap);
  }
  .pair {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--gap);
    align-items: start;
  }
  @container (width < 900px) {
    .pair {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .col {
    min-width: 0;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--gap);
  }
  .colhead {
    position: sticky;
    top: calc(-1 * var(--gap));
    z-index: 5;
    margin: calc(-1 * var(--gap)) 0 0;
    padding: var(--gap) 0 6px;
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-0);
    color: var(--fg-0);
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .sectiongrid {
    position: relative;
    min-width: 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    grid-auto-rows: 1px;
    grid-auto-flow: dense;
    column-gap: var(--gap);
    row-gap: 8px;
    align-items: start;
  }
  .sectionband {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .sectionband + .sectionband {
    margin-top: 8px;
  }
  .section-title {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
    font-weight: 600;
    line-height: 1;
  }
  .section-title::before,
  .section-title::after {
    content: "";
    height: 1px;
    flex: 1;
    background: var(--line-2);
  }
  .section-title::before {
    flex: 0 0 16px;
  }
  .reset {
    order: 1;
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg-3);
    font: inherit;
    font-weight: 400;
    letter-spacing: normal;
    cursor: var(--cursor-pointer, pointer);
  }
  .reset:hover {
    color: var(--fg-1);
    text-decoration: underline;
  }
  .section {
    display: block;
    min-width: 0;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: clip;
  }
  .section.table {
    grid-column: span 2;
  }
  @container (width < 720px) {
    .section.table {
      grid-column: auto;
    }
  }
  .section.dragging {
    position: relative;
    z-index: 20;
    opacity: 0.8;
    box-shadow: var(--shadow-pop);
    pointer-events: none;
    will-change: transform;
  }
  .sorting {
    cursor: grabbing;
  }
  .sorting :global(.cardbody) {
    pointer-events: none;
  }
  .hinted {
    position: relative;
    display: flex;
    flex: 0 0 180px;
  }
  .search {
    width: 100%;
    height: 26px;
  }
  .nomatch {
    padding: 16px 12px;
  }
</style>
