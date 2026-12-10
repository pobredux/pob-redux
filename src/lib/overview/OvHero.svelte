<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { classColours } from "$lib/class-colours";
  import ClassBanner from "$lib/components/ClassBanner.svelte";
  import CharacterDialog from "$lib/components/CharacterDialog.svelte";
  import { m } from "$lib/paraglide/messages";
  import { fmt, overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";
  import OvKv from "./OvKv.svelte";
  import OvPin from "./OvPin.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import { statLabel } from "$lib/pob-labels";
  import { sortDrag } from "$lib/sortable";
  import { tick } from "svelte";
  import { flip } from "svelte/animate";
  import type { OverviewColumnId } from "$lib/engine.svelte";
  import { MAX_OVERVIEW_STATS, MINION, OVERVIEW_COLUMNS, columnKeys, formatSpec, moveStat, type ColumnLists } from "./stats";

  const ui = overviewUi();
  let ascOpen = $state(false);

  const info = $derived(build.info);
  const nameColour = $derived(classColours(build.classes).get(info?.ascendClassName ?? info?.className ?? ""));
  const n = (k: string) => data.n(k);

  const value = (k: string): number | null => (k === "Spirit" && data.summary ? data.summary.spirit : (data.stats[k] ?? null));
  const opts = $derived({ minion: data.minion, poe2: game.isPoe2 });
  const shown = $derived(Object.fromEntries(OVERVIEW_COLUMNS.map((c) => [c, columnKeys(c, data.columns, opts, value)])) as ColumnLists);

  const pct = (digits: number) => (v: number) => `${fmt(v, digits)}%`;
  const perSec = (digits: number) => (v: number) => `${fmt(v, digits)}/s`;
  const whole = (v: number) => fmt(v);
  const KNOWN: Record<string, { label: () => string; format: (v: number, key: string) => string }> = {
    Speed: { label: m.ov_speed, format: perSec(2) },
    CritChance: { label: m.ov_crit, format: pct(2) },
    CritMultiplier: { label: m.ov_crit_multi, format: (v) => `${fmt(v * 100)}%` },
    HitChance: { label: m.ov_hit, format: pct(0) },
    Life: { label: m.ov_life, format: whole },
    EnergyShield: { label: m.ov_es, format: whole },
    Mana: { label: m.ov_mana, format: whole },
    Spirit: { label: m.ov_spirit, format: whole },
    FireResist: { label: m.ov_fire, format: pct(0) },
    ColdResist: { label: m.ov_cold, format: pct(0) },
    LightningResist: { label: m.ov_lightning, format: pct(0) },
    ChaosResist: { label: m.ov_chaos, format: pct(0) },
    Armour: { label: m.ov_armour, format: whole },
    Evasion: { label: m.ov_evasion, format: whole },
    LifeRegenRecovery: { label: m.ov_life_regen, format: perSec(1) },
    EnergyShieldRegenRecovery: { label: m.ov_es_regen, format: perSec(1) },
    ManaRegenRecovery: { label: m.ov_mana_regen, format: perSec(1) },
    Rage: {
      label: () => statLabel("Rage"),
      format: (v, key) => {
        const max = key === "Rage" ? (value("MaximumRage") ?? 0) : 0;
        return max > 0 ? `${fmt(v)} / ${fmt(max)}` : fmt(v);
      },
    },
  };

  function labelFor(key: string) {
    const base = key.startsWith(MINION) ? key.slice(MINION.length) : key;
    const entry = data.catalog.get(key);
    return KNOWN[base]?.label() ?? (entry ? statLabel(entry.label) : base);
  }

  function textFor(key: string, v: number | null) {
    if (v === null) return "–";
    const known = KNOWN[key.startsWith(MINION) ? key.slice(MINION.length) : key];
    const entry = data.catalog.get(key);
    return known ? known.format(v, key) : entry ? formatSpec(v, entry, fmt) : fmt(v, 2);
  }

  function row(key: string) {
    const label = labelFor(key);
    const title = key.startsWith(MINION) ? `${m.sidebar_minion()}: ${label}` : key.endsWith("Resist") ? (ui.labels.get(key) ?? label) : label;
    return { label, text: textFor(key, value(key)), title };
  }

  let draft = $state<ColumnLists | null>(null);
  let dragging = $state<string | null>(null);
  let pickValues = $state<Record<string, number>>({});
  const zones = $state<Partial<Record<OverviewColumnId, HTMLDivElement>>>({});

  const options = $derived.by(() => {
    const used = new Set(draft ? OVERVIEW_COLUMNS.flatMap((c) => draft![c]) : []);
    return [...data.catalog.values()]
      .filter((e) => !used.has(e.key) && (pickValues[e.key] ?? 0) !== 0)
      .map((e) => ({ value: e.key, label: labelFor(e.key), detail: `${e.minion ? `${m.sidebar_minion()} · ` : ""}${textFor(e.key, pickValues[e.key])}`, search: e.label }));
  });

  function startEdit() {
    draft = { ...shown };
    engine
      .getStats([...data.catalog.keys()])
      .then((r) => (pickValues = Object.fromEntries(Object.entries(r.stats).filter(([, v]) => typeof v === "number")) as Record<string, number>))
      .catch(() => {});
  }

  function finishEdit() {
    draft = null;
  }

  const generation = $derived(build.info?.generation);
  $effect(() => {
    void generation;
    draft = null;
  });

  function commit(columns: OverviewColumnId[]) {
    const lists = draft;
    if (!lists || !columns.length) return;
    void data.setColumns(Object.fromEntries(columns.map((c) => [c, lists[c]])));
  }

  function remove(c: OverviewColumnId, key: string) {
    if (!draft) return;
    draft = { ...draft, [c]: draft[c].filter((k) => k !== key) };
    commit([c]);
  }

  function add(c: OverviewColumnId, key: string) {
    if (!draft || draft[c].length >= MAX_OVERVIEW_STATS) return;
    draft = { ...draft, [c]: [...draft[c], key] };
    commit([c]);
  }

  async function reset(c: OverviewColumnId) {
    await data.setColumns({ [c]: "default" });
    if (draft) draft = { ...draft, [c]: columnKeys(c, data.columns, opts, value) };
  }

  function changed(before: ColumnLists, after: ColumnLists) {
    return OVERVIEW_COLUMNS.filter((c) => before[c].join() !== after[c].join());
  }

  function startDrag(e: PointerEvent, key: string) {
    if (!draft) return;
    const before = draft;
    sortDrag<OverviewColumnId>(e, {
      id: key,
      zones: () => OVERVIEW_COLUMNS.map((column) => ({ column, el: zones[column] })),
      scroller: () => undefined,
      move: (column, index) => {
        const next = draft && moveStat(draft, key, column, index);
        if (next && changed(draft!, next).length) draft = next;
      },
      onstart: () => (dragging = key),
      onend: () => {
        dragging = null;
        if (draft) commit(changed(before, draft));
      },
    });
  }

  async function nudge(e: KeyboardEvent, c: OverviewColumnId, key: string) {
    if (!draft || !e.altKey || !e.key.startsWith("Arrow")) return;
    e.preventDefault();
    const i = draft[c].indexOf(key);
    const ci = OVERVIEW_COLUMNS.indexOf(c);
    const target =
      e.key === "ArrowUp" ? { column: c, index: i - 1 } :
      e.key === "ArrowDown" ? { column: c, index: i + 1 } :
      e.key === "ArrowLeft" ? { column: OVERVIEW_COLUMNS[ci - 1], index: i } :
      { column: OVERVIEW_COLUMNS[ci + 1], index: i };
    if (!target.column || target.index < 0) return;
    const next = moveStat(draft, key, target.column, target.index);
    if (!next) return;
    const cols = changed(draft, next);
    if (!cols.length) return;
    draft = next;
    commit(cols);
    await tick();
    zones[target.column]?.querySelector<HTMLElement>(`[data-sort="${CSS.escape(key)}"] .grip`)?.focus();
  }

  function skillTip(e: MouseEvent | FocusEvent, group: number, skill: string) {
    const gems = build.skills?.socketGroups.find((g) => g.index === group)?.gems.filter((x) => !x.support) ?? [];
    const name = stripPobText(skill);
    const gem = gems.find((x) => (x.name ?? x.nameSpec) === name) ?? gems[0];
    if (!gem) return;
    ui.showTip(e, () => engine.gemTooltip(group, gem.index), (e.currentTarget as HTMLElement).querySelector(".g"));
  }
</script>

{#snippet noLead(_: string)}{/snippet}

{#if info}
  <div class="hero">
    {#if build.tree}<ClassBanner version={build.tree.treeVersion} className={info.className} ascendancy={info.ascendClassName} />{/if}
    <div class="who">
      <span class="nm">{info.name}</span>
      <button class="cl" title={m.ov_asc_title()} onclick={() => (ascOpen = true)}>
        {m.ov_level()} <span class="num">{info.level}</span>
        <b style:color={nameColour}>{gameLocale.className(info.ascendClassName ?? info.className)}</b>{#if info.ascendClassName}<span class="dim">{gameLocale.className(info.className)}</span>{/if}
      </button>
      {#if data.summary?.mainSkill}
        {@const main = data.summary.mainSkill}
        {@const icon = data.artFor(info.mainSocketGroup, main)}
        <button
          class="skilllink"
          onclick={() => {
            ui.hideTip();
            goTo("skills", { view: "skills", group: info.mainSocketGroup });
          }}
          onmouseenter={(e) => skillTip(e, info.mainSocketGroup, main)}
          onmouseleave={() => ui.hideTip()}
          onfocus={(e) => skillTip(e, info.mainSocketGroup, main)}
          onblur={() => ui.hideTip()}
        >{#if icon}<img src={icon} alt="" />{/if}{gameLocale.gem(stripPobText(main))}</button>
      {/if}
      <div class="heads">
        <div class="dps">
          <span class="big num" {...ui.bd(data.headline.key, data.headline.label)}>{fmt(data.headline.value)}<OvPin stat={data.headline.key} /></span>
          <span class="dim">{data.headline.label}</span>
        </div>
        <div class="dps def">
          <span class="big num" {...ui.bd("TotalEHP", m.ov_ehp())}>{fmt(n("TotalEHP"))}<OvPin stat="TotalEHP" /></span>
          <span class="dim">{m.ov_ehp()}</span>
        </div>
        {#each OVERVIEW_COLUMNS as c (c)}
          <div class="kv ledger" class:editing={!!draft} bind:this={zones[c]}>
            {#if draft}
              {#each draft[c] as key (key)}
                {@const r = row(key)}
                <div class="erow" class:dragging={dragging === key} data-sort={key} animate:flip={{ duration: dragging === key ? 0 : 160 }}>
                  <button class="grip" title={r.title} aria-label={m.ov_stats_move({ stat: r.label })} onpointerdown={(e) => startDrag(e, key)} onkeydown={(e) => nudge(e, c, key)}>
                    <Icon name="dots-six-vertical" size={12} />{r.label}
                  </button>
                  <span class="v num">{r.text}</span>
                  <button class="rm" title={m.common_remove()} aria-label={`${m.common_remove()} ${r.label}`} onclick={() => remove(c, key)}><Icon name="x" size={11} /></button>
                </div>
              {/each}
              <div class="add">
                <SearchSelect value="" placeholder={m.ov_stats_add()} label={m.ov_stats_add()} {options} lead={noLead} disabled={draft[c].length >= MAX_OVERVIEW_STATS} onchange={(k) => add(c, k)} />
                {#if data.columns?.[c]}<button class="reset" onclick={() => reset(c)}>{m.ov_stats_reset()}</button>{/if}
              </div>
            {:else}
              {#each shown[c] as key (key)}
                {@const r = row(key)}
                <OvKv stat={key} label={r.label} value={r.text} title={r.title} />
              {/each}
            {/if}
          </div>
        {/each}
      </div>
    </div>
    {#if draft}
      <button class="btn sm done" onclick={finishEdit}><Icon name="check" size={12} />{m.ov_stats_done()}</button>
    {:else}
      <button class="edit" title={m.ov_stats_edit()} aria-label={m.ov_stats_edit()} onclick={startEdit}><Icon name="sliders-horizontal" size={14} /></button>
    {/if}
  </div>
  {#if ascOpen}<CharacterDialog mode="ascendancy" onclose={() => (ascOpen = false)} />{/if}
{/if}

<style>
  .hero {
    position: relative;
    z-index: 1;
    isolation: isolate;
    padding: 18px 20px 16px;
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    max-width: 860px;
  }
  .nm {
    font-size: 20px;
    font-weight: 600;
    color: var(--fg-0);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dim {
    color: var(--fg-2);
  }
  .cl {
    appearance: none;
    align-self: start;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-size: var(--fs-sm);
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .cl:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .cl b {
    margin-left: 4px;
    font-weight: 500;
    color: var(--c-class);
  }
  .cl .dim {
    margin-left: 6px;
  }
  .heads {
    display: grid;
    grid-template-columns: minmax(0, max-content) 56px minmax(0, max-content) 32px minmax(0, max-content) 32px minmax(0, max-content);
    row-gap: 3px;
    margin-top: 18px;
  }
  .dps.def {
    grid-column: 3 / -1;
  }
  .kv {
    display: grid;
    gap: 4px 12px;
    font-size: var(--fs-sm);
  }
  .kv.ledger {
    grid-row: 2;
    grid-template-columns: minmax(0, max-content) auto;
    column-gap: 24px;
    align-content: start;
    margin-top: 10px;
  }
  .ledger + .ledger {
    grid-column: 3;
  }
  .ledger + .ledger + .ledger {
    grid-column: 5;
  }
  .ledger + .ledger + .ledger + .ledger {
    grid-column: 7;
  }
  .dps {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 10px;
  }
  .big {
    font-size: 30px;
    color: var(--fg-0);
    letter-spacing: -0.02em;
  }
  [data-bd] {
    position: relative;
    border-radius: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  [data-bd]:hover {
    background: var(--bg-hover);
  }
  .skilllink {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    align-self: start;
    margin-top: 8px;
    padding: 3px 10px 3px 4px;
    border: 1px solid color-mix(in oklab, var(--c-gem) 35%, transparent);
    border-radius: 4px;
    background: color-mix(in oklab, var(--bg-0) 70%, transparent);
    color: var(--c-gem);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .skilllink:not(:has(img)) {
    padding-left: 10px;
  }
  .skilllink img {
    width: 18px;
    height: 18px;
    border-radius: 3px;
  }
  .skilllink:hover {
    border-color: color-mix(in oklab, var(--c-gem) 60%, transparent);
  }
  .edit,
  .done {
    position: absolute;
    top: 12px;
    right: 14px;
  }
  .edit {
    appearance: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--r-2);
    background: none;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .edit:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .done {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .kv.ledger.editing {
    position: relative;
    grid-template-columns: minmax(0, max-content) auto auto;
    column-gap: 10px;
    min-width: 170px;
  }
  .erow {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
    align-items: center;
    border-radius: 3px;
  }
  .erow.dragging {
    z-index: 2;
    background: var(--bg-2);
    box-shadow: 0 6px 18px rgb(0 0 0 / 0.35);
  }
  .erow .v {
    color: var(--fg-0);
    text-align: right;
  }
  .grip,
  .rm,
  .reset {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--fg-2);
  }
  .grip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    text-align: left;
    cursor: grab;
    touch-action: none;
  }
  .grip:hover,
  .rm:hover,
  .reset:hover {
    color: var(--fg-0);
  }
  .rm {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 3px;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .add {
    display: flex;
    grid-column: 1 / -1;
    align-items: center;
    gap: 10px;
    margin-top: 4px;
  }
  .add > :global(.trigger) {
    flex: 1;
    min-width: 0;
  }
  .reset {
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
</style>
