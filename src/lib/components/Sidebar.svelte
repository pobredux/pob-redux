<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { tick } from "svelte";
  import { flip } from "svelte/animate";
  import { sortDrag } from "$lib/sortable";
  import { statsOrder } from "$lib/state/saved-order.svelte";
  import CardHead from "./CardHead.svelte";
  import PobText from "./PobText.svelte";
  import Icon from "./Icon.svelte";
  import MoreMenu, { type MenuItem } from "./MoreMenu.svelte";
  import SkillSwitcher from "./SkillSwitcher.svelte";
  import EnemyPicker from "./EnemyPicker.svelte";
  import { engine, type LoadoutState } from "$lib/engine.svelte";
  import { loadouts as manager } from "$lib/state/loadouts.svelte";
  import { setNames } from "$lib/set-names";
  import { build } from "$lib/state/build.svelte";
  import { app } from "$lib/state/app.svelte";
  import { characterSync } from "$lib/state/character-sync.svelte";
  import { ggg } from "$lib/state/ggg.svelte";
  import { groupSidebar, type SidebarSection } from "$lib/sidebar-groups";
  import { parsePobText, stripPobText } from "$lib/pobtext";
  import { osKeys } from "$lib/keys";
  import { m } from "$lib/paraglide/messages";
  import { SidebarBreakdown } from "$lib/sidebar/breakdown.svelte";
  import SidebarCardBody from "$lib/sidebar/SidebarCardBody.svelte";
  import SidebarBreakdownPop from "$lib/sidebar/SidebarBreakdownPop.svelte";
  import { sidebarWindow } from "$lib/state/tabs.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { IS_MAIN_WINDOW } from "$lib/window";
  import { dockDrag } from "$lib/dock-drag";
  import { wheelStep } from "$lib/wheel-x";

  let { pane = false, peek = false }: { pane?: boolean; peek?: boolean } = $props();

  const COLLAPSED_KEY = "pob-redux:stats-collapsed";
  let collapsed = $state<Set<string>>(new Set());
  try {
    collapsed = new Set(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]"));
  } catch {}
  function toggleGroup(key: string) {
    const next = new Set(collapsed);
    next.has(key) ? next.delete(key) : next.add(key);
    collapsed = next;
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next]));
    } catch {}
  }

  // What a collapsed group still shows in its header: the first of these stats PoB lists, or all of them when `all`.
  const HEADLINE: Record<string, { stats: string[]; all?: boolean }> = {
    offence: { stats: ["FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS", "AverageDamage", "AverageHit"] },
    attributes: { stats: ["Str", "Dex", "Int"], all: true },
    resources: { stats: ["Life", "EnergyShield", "Mana"] },
    mitigation: { stats: ["TotalEHP"] },
    resistances: { stats: ["FireResist", "ColdResist", "LightningResist", "ChaosResist"], all: true },
    fulldps: { stats: ["FullDPS"] },
  };
  function headline(sec: SidebarSection): { text: string; color: string | null }[] {
    const h = HEADLINE[sec.key];
    if (!h) return [];
    const byStat = new Map(sec.items.filter((i) => i.row.stat && i.row.rhs).map((i) => [i.row.stat!, i.row]));
    const found = h.stats.flatMap((k) => (byStat.has(k) ? [byStat.get(k)!] : []));
    if (!h.all) return found.slice(0, 1).map((r) => ({ text: r.rhs!, color: null }));
    // Several values share one line: drop PoB's "(+40%)" overcap and take each label's colour.
    return found.map((r) => ({
      text: stripPobText(r.rhs).replace(/\s*\(.*\)\s*$/, ""),
      color: parsePobText(r.lhs).find((sp) => sp.text.trim())?.color ?? null,
    }));
  }

  let asideEl = $state<HTMLElement>();
  const bd = new SidebarBreakdown(() => asideEl);

  const info = $derived(build.info);
  const side = $derived(build.sidebar);
  const sections = $derived(side ? groupSidebar(side.rows) : []);
  // loadouts: PoB's named tree+items+skills+config combos
  let loadouts = $state<LoadoutState>({ loadouts: [], active: null, tree: "" });
  const loadoutNames = $derived(setNames(loadouts.loadouts));
  const openTree = $derived(build.specs.find((s) => s.active)?.index);
  let loEdit = $state<{ mode: "new" | "copy" | "rename"; draft: string } | null>(null);
  $effect(() => {
    build.rev;
    if (build.loaded) engine.getLoadouts().then((r) => (loadouts = r)).catch(() => {});
  });
  function stepLoadout(dir: 1 | -1) {
    if (build.busy > 0) return;
    const next = loadouts.loadouts[loadouts.loadouts.indexOf(loadouts.active ?? "") + dir];
    if (next !== undefined) build.run(() => engine.selectLoadout(next));
  }
  function loCommit() {
    const e = loEdit;
    loEdit = null;
    if (!e) return;
    const name = e.draft.trim();
    if (!name) return;
    if (e.mode === "new") build.run(() => engine.newLoadout(name));
    else if (openTree === undefined || (e.mode === "rename" && name === loadouts.tree)) return;
    else if (e.mode === "copy") build.run(() => engine.manageLoadouts([{ op: "copy", tree: openTree, name, sets: "own", open: true }]));
    else build.run(() => engine.manageLoadouts([{ op: "rename", tree: openTree, name }]));
  }

  const buildMenu = $derived<MenuItem[]>([
    { label: m.sidebar_loadout_new(), onclick: () => (loEdit = { mode: "new", draft: "" }) },
    { label: m.sidebar_loadout_copy(), onclick: () => (loEdit = { mode: "copy", draft: m.sidebar_loadout_copy_suffix({ name: loadouts.tree }) }) },
    { label: m.sidebar_loadout_rename(), onclick: () => (loEdit = { mode: "rename", draft: loadouts.tree }) },
    {
      label: m.sidebar_loadout_delete(),
      danger: true,
      disabled: build.specs.length <= 1,
      onclick: () => openTree !== undefined && build.run(() => engine.manageLoadouts([{ op: "delete", tree: openTree }])),
    },
    { label: m.sidebar_loadout_manage(), disabled: !build.loaded || build.busy > 0, onclick: () => (manager.dialog = "trees") },
    ...(IS_MAIN_WINDOW && characterSync.done ? [{ label: m.import_sync_undo_title(), separator: true, disabled: build.busy > 0, onclick: () => void characterSync.undo() }] : []),
    { label: m.sidebar_rename_build(), separator: true, onclick: () => (nameEdit = info?.name ?? "") },
    { label: m.sidebar_close_build(), disabled: build.blank || build.busy > 0, onclick: () => void app.closeBuild() },
    ...(IS_MAIN_WINDOW && !pane
      ? [
          ui.sidebarSide === "left"
            ? { label: m.sidebar_move_right(), separator: true, onclick: () => ui.setSidebarSide("right") }
            : { label: m.sidebar_move_left(), separator: true, onclick: () => ui.setSidebarSide("left") },
          { label: m.sidebar_window_open(), onclick: () => void sidebarWindow.detach() },
        ]
      : []),
  ]);

  function syncCharacter() {
    if (ggg.account) void characterSync.update();
    else build.view = "import";
  }

  // Click the build name to rename it; Enter or blur commits, Escape cancels.
  let nameEdit = $state<string | null>(null);
  function commitName() {
    const name = nameEdit?.trim() ?? "";
    nameEdit = null;
    if (name && name !== info?.name) build.rename(name);
  }

  interface Card {
    key: string;
    label: string;
    kind: "stats" | "warnings" | "notcounted";
    open: boolean;
    toggle: string;
    sec?: SidebarSection;
    title?: string;
  }
  interface CardSum {
    parts: { text: string; color?: string | null }[];
    sep: string;
    num?: boolean;
  }

  const infoSections = $derived(sections.filter((s) => !s.label));
  const cards = $derived.by(() => {
    const list: Card[] = sections
      .filter((s) => s.label)
      .map((s) => ({ key: s.key, label: s.label!, kind: "stats", sec: s, open: !collapsed.has(s.key), toggle: s.key }));
    if (side?.warnings.length) list.push({ key: "warnings", label: m.sidebar_warnings(), kind: "warnings", open: !collapsed.has("warnings"), toggle: "warnings" });
    // Starts collapsed: the stored key marks it opened rather than closed.
    if (side?.notCounted?.count) {
      list.push({ key: "notcounted", label: m.sidebar_not_counted(), kind: "notcounted", open: collapsed.has("notcounted-open"), toggle: "notcounted-open", title: m.sidebar_not_counted_title() });
    }
    return statsOrder.sort(list, (c) => c.key);
  });

  function cardSum(card: Card): CardSum | null {
    if (card.kind === "warnings") return { parts: [{ text: String(side?.warnings.length ?? 0) }], sep: "", num: true };
    if (card.sec && !card.open) return { parts: headline(card.sec), sep: "/", num: true };
    return null;
  }

  let statsEl = $state<HTMLDivElement>();
  let sorting = $state<string | null>(null);

  function startSort(e: PointerEvent, key: string) {
    sortDrag(e, {
      id: key,
      zones: () => [{ column: "stats", el: statsEl }],
      scroller: () => statsEl,
      move: (_column, index) => statsOrder.move(key, cards.map((c) => c.key), index),
      onstart: () => {
        sorting = key;
        bd.leave();
      },
      onend: () => {
        sorting = null;
        statsOrder.save();
      },
    });
  }

  async function nudgeCard(e: KeyboardEvent, key: string) {
    if (!e.altKey || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    const shown = cards.map((c) => c.key);
    if (!statsOrder.move(key, shown, shown.indexOf(key) + (e.key === "ArrowUp" ? -1 : 1))) return;
    statsOrder.save();
    await tick();
    statsEl?.querySelector<HTMLElement>(`[data-sort="${key}"] > .cardhead`)?.focus();
  }
</script>

<aside class={["sidebar", { pane, card: !pane, peek, onright: ui.sidebarSide === "right" }]} bind:this={asideEl}>
  {#if info}
    <section
      class={["head", { movable: !pane && !peek }]}
      {@attach !pane && !peek && dockDrag({ panel: () => asideEl, side: () => ui.sidebarSide, drop: (s) => ui.setSidebarSide(s) })}
    >
      <div class="namerow">
        {#if nameEdit !== null}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input"
            bind:value={nameEdit}
            autofocus
            onblur={commitName}
            onkeydown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
              if (e.key === "Escape") (nameEdit = null);
            }}
          />
        {:else}
          <button
            class="bname"
            onclick={() => (nameEdit = info?.name ?? "")}
            title={(info.file ? `${info.file}\n` : m.sidebar_not_saved()) + m.sidebar_rename_title()}
          >
            <span class="bn">{info.name}</span>
            {#if info.unsaved}<span class="unsaved" title={osKeys(m.sidebar_unsaved())}>●</span>{/if}
          </button>
        {/if}
        {#if IS_MAIN_WINDOW && info.characterLinked}
          <button
            class="sidetoggle"
            onclick={syncCharacter}
            disabled={characterSync.busy || ggg.signingIn || build.busy > 0}
            title={ggg.account ? m.sidebar_sync() : m.sidebar_sync_sign_in()}
            aria-label={ggg.account ? m.sidebar_sync() : m.sidebar_sync_sign_in()}
          ><span class={["syncicon", { on: characterSync.busy }]}><Icon name="arrows-clockwise" size={13} /></span></button>
        {/if}
        <MoreMenu label={m.sidebar_build_menu()} align="end" items={buildMenu} />
        {#if !pane}
          <button
            class="sidetoggle"
            aria-label={peek ? m.titlebar_sidebar_show() : m.titlebar_sidebar_hide()}
            title={osKeys(peek ? m.titlebar_sidebar_show_title() : m.titlebar_sidebar_hide_title())}
            onclick={() => ui.toggleSidebar()}
          >
            <svg width="14" height="12" viewBox="0 0 14 12" fill="none" stroke="currentColor" stroke-width="1" aria-hidden="true">
              <rect x="0.5" y="0.5" width="13" height="11" rx="1.5" />
              <path d="M5 0.5v11" />
              {#if !peek}<rect x="1" y="1" width="4" height="10" rx="1" fill="currentColor" stroke="none" opacity="0.45" />{/if}
            </svg>
          </button>
        {/if}
      </div>
      {#if loadouts.loadouts.length || loEdit}
        {#if loEdit}
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input"
            placeholder={loEdit.mode === "new" ? m.sidebar_loadout_new_placeholder() : loEdit.mode === "copy" ? m.sidebar_loadout_copy_placeholder() : m.sidebar_loadout_rename_placeholder()}
            bind:value={loEdit.draft}
            autofocus
            onblur={loCommit}
            onkeydown={(e) => {
              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
              if (e.key === "Escape") (loEdit = null);
            }}
          />
        {:else}
          <select
            class="select loadsel"
            value={loadouts.active ?? ""}
            onchange={(e) => build.run(() => engine.selectLoadout((e.target as HTMLSelectElement).value))}
            disabled={build.busy > 0}
            aria-label={m.sidebar_loadout()}
            title={m.sidebar_loadout_title()}
            {@attach wheelStep(stepLoadout)}
          >
            {#if !loadouts.active}<option value="" disabled>{m.sidebar_loadout_other({ name: loadouts.tree })}</option>{/if}
            {#each loadouts.loadouts as l, i}
              <option value={l}>{loadoutNames[i]}</option>
            {/each}
          </select>
        {/if}
      {/if}
    </section>
    <div class="charwrap">
      <SkillSwitcher />
      <EnemyPicker />
    </div>

    <div class={["stats scroll-hint", { busy: build.busy > 0, sorting: sorting !== null }]} {@attach scrollHint} bind:this={statsEl}>
      {#if side}
        {#each infoSections as sec (sec.key)}
          <section class="scard"><SidebarCardBody kind="stats" {sec} {bd} /></section>
        {/each}
        {#each cards as card (card.key)}
          <section class={["scard", { warncard: card.kind === "warnings", dragging: sorting === card.key }]} data-sort={card.key} animate:flip={{ duration: sorting === card.key ? 0 : 200 }}>
            {@render cardHead(card.label, card.open, card.toggle, cardSum(card), card.key, card.title)}
            {#if card.open}<SidebarCardBody kind={card.kind} sec={card.sec} {bd} />{/if}
          </section>
        {/each}
        {#if statsOrder.changed}<button class="reset" onclick={() => statsOrder.reset()}>{m.common_reset_order()}</button>{/if}
      {/if}
    </div>
  {:else}
    <div class="empty">
      <span class="label">{m.sidebar_no_build()}</span>
    </div>
  {/if}

  {#snippet cardHead(label: string, open: boolean, toggle: string, sum: CardSum | null, sortKey: string | null, title: string | undefined)}
    {#snippet summary()}
      {#if sum}<span class={{ num: sum.num }}>{#each sum.parts as p, i}{#if i}<span class="sep">{sum.sep}</span>{/if}<PobText text={p.text} defaultColor={p.color ?? null} />{/each}</span>{/if}
    {/snippet}
    <CardHead
      {open}
      {title}
      sortable={sortKey !== null}
      onclick={() => toggleGroup(toggle)}
      onpointerdown={sortKey ? (e) => startSort(e, sortKey) : undefined}
      onkeydown={sortKey ? (e) => nudgeCard(e, sortKey) : undefined}
      extra={sum ? summary : undefined}
    >
      {#snippet name()}{label}{/snippet}
    </CardHead>
  {/snippet}

  <SidebarBreakdownPop {bd} />
</aside>

<style>
  .sidebar {
    width: var(--sidebar-w);
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border-right: 1px solid var(--line-0);
    min-height: 0;
  }
  .sidebar.pane {
    flex: 1;
    width: auto;
    min-width: 0;
    border-right: 0;
  }
  .sidebar.card {
    flex: none;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .sidebar.card.peek {
    height: 100%;
    box-shadow: var(--shadow-pop);
  }
  .sidebar.card .stats {
    border-radius: 0 0 calc(var(--r-2) - 1px) calc(var(--r-2) - 1px);
  }
  .sidetoggle {
    appearance: none;
    flex: none;
    display: grid;
    place-items: center;
    padding: 4px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .sidetoggle:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .syncicon {
    display: grid;
  }
  .syncicon.on {
    animation: sync-turn 1s linear infinite;
  }
  @keyframes sync-turn {
    to {
      rotate: 360deg;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .syncicon.on {
      animation: none;
      opacity: 0.5;
    }
  }
  .head {
    padding: 10px 12px 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .head.movable {
    cursor: grab;
  }
  .sidebar.onright .sidetoggle svg {
    scale: -1 1;
  }
  .namerow {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .namerow .bname,
  .namerow .input {
    flex: 1;
  }
  .loadsel {
    align-self: flex-start;
    max-width: 100%;
    height: 22px;
    padding-left: 0;
    border-color: transparent;
    background-color: transparent;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .loadsel:hover {
    color: var(--fg-0);
  }
  .charwrap {
    padding: 0 6px 8px;
    border-bottom: 1px solid var(--line-0);
  }
  .bname {
    appearance: none;
    border: 0;
    background: none;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    cursor: text;
    text-align: left;
  }
  .bname:hover .bn {
    color: var(--focus);
  }
  .bn {
    font-size: var(--fs-md, 14px);
    font-weight: 600;
    color: var(--fg-0);
    letter-spacing: 0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .unsaved {
    color: var(--warn);
    font-size: 10px;
    flex: 0 0 auto;
  }
  .stats {
    position: relative;
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 8px;
    /* The scroll fade is the last flex item, so the gap before it is the bottom inset. */
    padding: 8px 8px 0;
    background-color: var(--bg-0);
    transition: opacity 120ms;
  }
  .scard {
    flex: none;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: clip;
  }
  .scard.dragging {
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
  .reset {
    align-self: flex-end;
    appearance: none;
    margin-top: auto;
    padding: 0 4px;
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
  .sep {
    margin: 0 4px;
    color: var(--fg-3);
  }
  .warncard :global(.cardname) {
    color: var(--warn);
  }
  .stats.busy {
    opacity: 0.6;
    transition-delay: 500ms;
  }
  .empty {
    flex: 1;
    display: grid;
    place-items: center;
  }
</style>
