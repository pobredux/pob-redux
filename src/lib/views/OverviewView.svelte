<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { tick } from "svelte";
  import { flip } from "svelte/animate";
  import { overviewLayout, type Column, type PanelId } from "$lib/state/overview-layout.svelte";
  import { sortDrag } from "$lib/sortable";
  import { build } from "$lib/state/build.svelte";
  import { overlays } from "$lib/state/overlays.svelte";
  import type { OverlayKind } from "$lib/window";
  import Icon from "$lib/components/Icon.svelte";
  import CardHead from "$lib/components/CardHead.svelte";
  import { m } from "$lib/paraglide/messages";
  import { fmt, overviewData as data } from "$lib/overview/data.svelte";
  import { provideOverviewUi } from "$lib/overview/ui.svelte";
  import OverviewPopups from "$lib/overview/OverviewPopups.svelte";
  import OvHero from "$lib/overview/OvHero.svelte";
  import OvGear from "$lib/overview/OvGear.svelte";
  import OvSkills from "$lib/overview/OvSkills.svelte";
  import OvHealth from "$lib/overview/OvHealth.svelte";
  import OvDefences from "$lib/overview/OvDefences.svelte";
  import OvPassives from "$lib/overview/OvPassives.svelte";
  import OvRegex from "$lib/overview/OvRegex.svelte";
  import { regexes } from "$lib/state/regex.svelte";

  const SHOWN = 9;
  const ui = provideOverviewUi();
  data.use("stats", "gear", "summary", "sanity", "model");
  data.useArt(SHOWN);

  const info = $derived(build.info);

  const heads = $derived<Record<PanelId, { title: string; sum: string; num?: boolean }>>({
    gear: { title: m.ov_gear(), sum: m.ov_gear_sum({ count: data.slots.filter((s) => s.itemId > 0 && !s.nodeId && s.shown !== false && !s.inactive).length }) },
    skills: { title: m.ov_skills(), sum: m.ov_skills_sum({ count: data.skillRows.length }) },
    health: { title: m.ov_health(), sum: data.findings.length ? m.ov_health_sum({ count: data.findings.length }) : m.ov_health_ok() },
    defences: { title: m.ov_defences(), sum: data.weakest ? m.ov_defences_sum({ hit: fmt(data.weakest.value) }) : "" },
    passives: {
      title: m.ov_passives(),
      sum: info ? `${info.points.used}/${info.points.max}, ${info.points.ascUsed}/${info.points.ascMax} ${m.tree_points_asc()}` : "",
      num: true,
    },
    regex: { title: m.ov_regex(), sum: m.ov_regex_sum({ count: regexes.list.length }) },
  });

  const hidden = $derived<PanelId[]>(regexes.list.length ? [] : ["regex"]);

  let pageEl = $state<HTMLDivElement>();
  const colEls = $state<Partial<Record<Column, HTMLDivElement>>>({});
  let dragging = $state<PanelId | null>(null);

  const overlayKind = (id: PanelId): OverlayKind | null => (id === "gear" || id === "skills" ? id : null);

  function startDrag(e: PointerEvent, id: PanelId) {
    sortDrag<Column>(e, {
      id,
      zones: () => [
        { column: "left", el: colEls.left },
        { column: "right", el: colEls.right },
      ],
      scroller: () => pageEl,
      move: (column, index) => overviewLayout.move(id, column, index, hidden),
      onstart: () => (dragging = id),
      onend: (end) => {
        dragging = null;
        overviewLayout.save();
        const kind = overlayKind(id);
        if (end?.outside && kind) void overlays.open(kind, true);
      },
    });
  }

  async function nudge(e: KeyboardEvent, id: PanelId) {
    if (!e.altKey || !e.key.startsWith("Arrow")) return;
    e.preventDefault();
    if (!overviewLayout.nudge(id, e.key, hidden)) return;
    overviewLayout.save();
    await tick();
    pageEl?.querySelector<HTMLElement>(`[data-sort="${id}"] .cardhead`)?.focus();
  }
</script>

{#if info}
  <div class={["page scroll-hint", { sorting: dragging !== null, resettable: overviewLayout.changed }]} {@attach scrollHint} {@attach keepScroll("overview")} bind:this={pageEl}>
    <div class="col" bind:this={colEls.left}>
      <section class="panel"><OvHero /></section>

      {@render panels("left")}
    </div>
    <div class="col" bind:this={colEls.right}>
      {@render panels("right")}
    </div>
    {#if overviewLayout.changed}<button class="reset" onclick={() => overviewLayout.reset()}>{m.ov_reset_layout()}</button>{/if}
  </div>

  {#snippet panels(column: Column)}
    {#each overviewLayout.columns[column].filter((p) => !hidden.includes(p)) as id (id)}
      {const open = $derived(overviewLayout.isOpen(id))}
      {const kind = $derived(overlayKind(id))}
      <section class={["panel", { dragging: dragging === id }]} data-sort={id} animate:flip={{ duration: dragging === id ? 0 : 200 }}>
        {#snippet overlayActions()}
          {#if kind}
            {const ov = $derived(overlays.configs[kind])}
            {const hk = $derived(overlays.hotkey)}
            {#if ov.open}
              <button
                type="button"
                class={["ovact", { locked: ov.clickThrough }]}
                title={ov.clickThrough
                  ? hk
                    ? m.ov_overlay_unlock_key({ hotkey: hk })
                    : m.ov_overlay_unlock()
                  : hk
                    ? m.ov_overlay_lock_key({ hotkey: hk })
                    : m.ov_overlay_lock()}
                onclick={() => overlays.setClickThrough(kind, !ov.clickThrough)}
              >
                <Icon name="lock-simple" size={11} />
              </button>
              <button
                type="button"
                class="ovact on"
                title={m.ov_overlay_focus()}
                onclick={() => overlays.open(kind)}
              >
                <Icon name="push-pin" size={11} />
              </button>
              <button
                type="button"
                class="ovact close"
                title={m.ov_overlay_close()}
                onclick={() => overlays.close(kind)}
              >
                <Icon name="x" size={11} />
              </button>
            {:else}
              <button
                type="button"
                class="ovact"
                title={m.ov_overlay_open()}
                onclick={() => overlays.open(kind)}
              >
                <Icon name="arrow-square-out" size={11} />
              </button>
            {/if}
          {/if}
        {/snippet}
        <CardHead {open} sortable onclick={() => overviewLayout.toggle(id)} onpointerdown={(e) => startDrag(e, id)} onkeydown={(e) => nudge(e, id)} actions={kind ? overlayActions : undefined}>
          {#snippet name()}{heads[id].title}{/snippet}
          {#snippet extra()}<span class={["sum", { num: heads[id].num }]}>{heads[id].sum}</span>{/snippet}
        </CardHead>
        {#if open}
          <div class="pb">
            {#if id === "gear"}<OvGear />{:else if id === "skills"}<OvSkills limit={SHOWN} />{:else if id === "health"}<OvHealth />{:else if id === "defences"}<OvDefences />{:else if id === "regex"}<OvRegex />{:else}<OvPassives />{/if}
          </div>
        {/if}
      </section>
    {/each}
    {#if !overviewLayout.columns[column].some((p) => !hidden.includes(p))}<div class="slot-empty">{m.ov_drop_here()}</div>{/if}
  {/snippet}

  <OverviewPopups {ui} />
{/if}

<style>
  .page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(320px, 1fr);
    gap: var(--gap);
    align-content: start;
    background-color: var(--bg-0);
  }
  .sorting {
    cursor: grabbing;
    user-select: none;
  }
  .sorting .pb {
    pointer-events: none;
  }
  .page.resettable {
    grid-template-rows: auto minmax(min-content, 1fr);
  }
  @container (max-width: 820px) {
    .page {
      grid-template-columns: minmax(0, 1fr);
    }
    .page.resettable {
      grid-template-rows: auto auto minmax(min-content, 1fr);
    }
  }
  .col {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: var(--gap);
    min-width: 0;
  }
  .panel {
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    overflow: hidden;
  }
  .panel.dragging {
    position: relative;
    z-index: 20;
    opacity: 0.8;
    box-shadow: var(--shadow-pop);
    pointer-events: none;
    will-change: transform;
  }
  .slot-empty {
    display: grid;
    place-items: center;
    min-height: 96px;
    border: 1px dashed var(--line-2);
    border-radius: var(--r-2);
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .reset {
    grid-column: 1 / -1;
    justify-self: end;
    align-self: end;
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg-3);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .reset:hover {
    color: var(--fg-1);
    text-decoration: underline;
  }
  .sum {
    color: var(--fg-2);
  }
  .ovact {
    width: 22px;
    height: 22px;
    padding: 0;
    display: grid;
    place-items: center;
    border: 1px solid transparent;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .ovact:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .ovact.on {
    color: var(--fg-0);
    background: var(--bg-3);
    border-color: var(--line-1);
  }
  .ovact.locked {
    color: var(--focus);
    background: color-mix(in srgb, var(--focus) 14%, var(--bg-2));
    border-color: color-mix(in srgb, var(--focus) 50%, transparent);
  }
  .ovact.close:hover {
    color: var(--bad);
  }
</style>
