<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { tick } from "svelte";
  import { flip } from "svelte/animate";
  import { overviewLayout, type Column, type PanelId } from "$lib/state/overview-layout.svelte";
  import { sortDrag } from "$lib/sortable";
  import { engine, type BuildSummary, type ItemInfo, type SanityCheck, type SlotInfo, type Tooltip } from "$lib/engine.svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { type Jump } from "$lib/state/ui.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { overlays } from "$lib/state/overlays.svelte";
  import type { OverlayKind } from "$lib/window";
  import { game } from "$lib/state/game.svelte";
  import { loadTree, warmTreeArt } from "$lib/tree/load";
  import type { TNode, TreeModel } from "$lib/tree/model";
  import { stripPobText } from "$lib/pobtext";
  import { healthFix, healthMessage } from "$lib/engine-text";
  import { classColours } from "$lib/class-colours";
  import { gemArtNames, skillArtUrls } from "$lib/item-art";
  import { statLabel } from "$lib/pob-labels";
  import ClassBanner from "$lib/components/ClassBanner.svelte";
  import CharacterDialog from "$lib/components/CharacterDialog.svelte";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import SkillSummaryList from "$lib/components/SkillSummaryList.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import NodeTooltip from "$lib/components/NodeTooltip.svelte";
  import CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import CardHead from "$lib/components/CardHead.svelte";
  import { calcBreakdownKey, type StatBreakdownRef } from "$lib/calc-breakdown";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { formatNumber } from "$lib/i18n/format";
  import { HEADLINE_DPS } from "$lib/dps";

  const FIELDS = [
    "FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS", "AverageDamage", "AverageHit",
    "Speed", "CritChance", "CritMultiplier", "HitChance",
    "Life", "EnergyShield", "Mana", "Spirit", "TotalEHP",
    "FireResist", "ColdResist", "LightningResist", "ChaosResist",
    "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken",
    "Armour", "Evasion", "MeleeEvadeChance", "EffectiveBlockChance", "EffectiveSpellBlockChance", "EffectiveSpellSuppressionChance",
    "LifeRegenRecovery", "ManaRegenRecovery", "EffectiveMovementSpeedMod",
  ];

  let summary = $state<BuildSummary | null>(null);
  let sanity = $state<SanityCheck | null>(null);
  let slots = $state<SlotInfo[]>([]);
  let useSecondWeaponSet = $state(false);
  let items = $state<ItemInfo[]>([]);
  let stats = $state<Record<string, number>>({});
  let model = $state<TreeModel | null>(null);
  let ascOpen = $state(false);
  let loadedKey = "";
  let loadSeq = 0;

  $effect(() => {
    const key = `${build.info?.generation}:${build.rev}`;
    if (!build.loaded || key === loadedKey) return;
    loadedKey = key;
    const seq = ++loadSeq;
    engine.getStats(FIELDS).then((st) => {
      if (seq === loadSeq) stats = Object.fromEntries(Object.entries(st.stats).filter(([, v]) => typeof v === "number")) as Record<string, number>;
    }).catch(() => {});
    Promise.all([engine.listSlots(), engine.getItems()]).then(([l, i]) => {
      if (seq !== loadSeq) return;
      slots = l.slots;
      useSecondWeaponSet = l.useSecondWeaponSet;
      items = i.items;
    }).catch(() => {});
    engine.buildSummary().then((s) => {
      if (seq === loadSeq) summary = s;
    }).catch(() => {});
    engine.sanityCheck().then((c) => {
      if (seq === loadSeq) sanity = c;
    }).catch(() => {});
  });

  async function swapWeaponSet(set: 1 | 2) {
    const prevSet = useSecondWeaponSet;
    const prevSlots = slots;
    useSecondWeaponSet = set === 2;
    slots = slots.map((s) => (s.weaponSet === 1 || s.weaponSet === 2 ? { ...s, shown: s.weaponSet === set, inactive: s.weaponSet !== set } : s));
    const res = await build.run(async () => {
      const r = await engine.setWeaponSet(set);
      slots = r.slots;
      useSecondWeaponSet = r.useSecondWeaponSet;
      return r;
    });
    if (!res) {
      useSecondWeaponSet = prevSet;
      slots = prevSlots;
    }
  }

  $effect(() => {
    const v = build.tree?.treeVersion;
    if (!v) return;
    let live = true;
    let warmTimer = 0;
    loadTree(v)
      .then((t) => {
        if (!live) return;
        model = t.model;
        const store = t.assets;
        if (store) {
          warmTimer = window.setTimeout(() => {
            if (live) warmTreeArt(t.model, store, build.info?.className, build.info?.ascendClassName);
          }, 150);
        }
      })
      .catch(() => {});
    return () => {
      live = false;
      clearTimeout(warmTimer);
    };
  });

  const info = $derived(build.info);
  const nameColour = $derived(classColours(build.classes).get(info?.ascendClassName ?? info?.className ?? ""));
  const n = (k: string) => stats[k] ?? 0;
  const fmt = (v: number, digits = 0) => formatNumber(v, { maximumFractionDigits: digits, minimumFractionDigits: digits });

  const headline = $derived.by(() => {
    for (const [k, label] of [...HEADLINE_DPS.map((k) => [k, m.ov_dps()] as const), ["TotalDotDPS", m.ov_dot_dps()], ["AverageDamage", m.ov_average_damage()], ["AverageHit", m.ov_average_hit()]] as const) {
      if (n(k) > 0) return { key: k as string | null, value: n(k), label };
    }
    return { key: null, value: 0, label: m.ov_dps() };
  });

  function go(view: ViewId, jump?: Jump) {
    goTo(view, jump ?? null);
  }

  const ORDER: Record<string, number> = { active: 0, trigger: 1, meta: 2, persistent: 3, granted: 4 };
  const skillRows = $derived(
    (summary?.skills ?? [])
      .filter((r) => r.enabled)
      .slice()
      .sort((a, b) => Number(b.main) - Number(a.main) || ORDER[a.press] - ORDER[b.press] || a.group - b.group),
  );
  const SHOWN = 9;

  const artNames = (group: number, skill: string | null | undefined) =>
    [
      skill && stripPobText(skill),
      ...(build.skills?.socketGroups.find((g) => g.index === group)?.gems.filter((x) => !x.support).map((x) => x.nameSpec ?? x.name) ?? []),
    ].filter((x): x is string => !!x);
  let art = $state<Record<string, string>>({});
  const artFor = (group: number, skill: string | null | undefined) => artNames(group, skill).map((x) => art[x]).find(Boolean);
  $effect(() => {
    const current = game.current;
    const shown = skillRows.slice(0, SHOWN);
    const supportNames = shown.flatMap((r) =>
      (build.skills?.socketGroups.find((g) => g.index === r.group)?.gems ?? [])
        .filter((x) => x.support && x.enabled !== false)
        .flatMap((x) => gemArtNames(current, x)),
    );
    const names = [...artNames(build.info?.mainSocketGroup ?? 0, summary?.mainSkill), ...shown.flatMap((r) => artNames(r.group, r.skill)), ...supportNames];
    let live = true;
    skillArtUrls(current, [...new Set(names)])
      .then((urls) => live && (art = urls))
      .catch(() => {});
    return () => {
      live = false;
    };
  });
  function skillTip(e: MouseEvent | FocusEvent, group: number, skill: string) {
    const gems = build.skills?.socketGroups.find((g) => g.index === group)?.gems.filter((x) => !x.support) ?? [];
    const name = stripPobText(skill);
    const gem = gems.find((x) => (x.name ?? x.nameSpec) === name) ?? gems[0];
    if (!gem) return;
    showTip(e, () => engine.gemTooltip(group, gem.index), (e.currentTarget as HTMLElement).querySelector(".g"));
  }

  const nodesBy = $derived.by(() => {
    const out = { keystones: [] as { id: number; name: string }[], asc: [] as { id: number; name: string }[], notables: 0 };
    if (!model || !build.tree) return out;
    for (const id of build.tree.allocatedNodes) {
      const node = model.nodes.get(id);
      if (!node) continue;
      if (node.kind === "keystone") out.keystones.push({ id, name: node.name });
      else if (node.kind === "notable" && node.asc) out.asc.push({ id, name: node.name });
      else if (node.kind === "notable") out.notables++;
    }
    out.notables += build.tree.dynamicNodes.filter((d) => d.allocated && d.type === "Notable").length;
    return out;
  });
  const jewels = $derived(slots.filter((s) => s.nodeId && s.itemId > 0));

  let nodeTip = $state<{ node: TNode; x: number; y: number } | null>(null);
  let nodeTipEl = $state<HTMLDivElement | null>(null);
  let nodeTipTop = $state(0);
  function showNodeTip(e: MouseEvent | FocusEvent, node: TNode) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    nodeTip = { node, x: r.right + 10, y: r.top - 8 };
  }
  function nodeTipFor(e: MouseEvent | FocusEvent, id: number) {
    const node = model?.nodes.get(id);
    if (node) showNodeTip(e, node);
  }
  $effect(() => {
    const t = nodeTip;
    const h = nodeTipEl?.offsetHeight ?? 0;
    if (t) nodeTipTop = Math.max(8, Math.min(t.y, window.innerHeight - h - 8));
  });

  const AREA_VIEW: Record<string, ViewId> = {
    resistances: "items", "passive points": "tree", ascendancy: "tree", supports: "skills", spirit: "skills", reservation: "skills",
    buttons: "skills", charms: "items", flasks: "items", gear: "items", gems: "skills", movement: "items", pantheon: "config",
    requirements: "items", survivability: "calcs", "weapon sets": "tree",
  };
  const VIEW_LABEL = $derived<Record<string, string>>({
    items: m.view_items(), tree: m.view_tree(), skills: m.view_skills(), config: m.view_config(), calcs: m.view_calcs(),
  });
  const findings = $derived(sanity?.findings ?? []);
  const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
  const sevLabel = $derived<Record<string, string>>({ high: m.opt_sev_high(), medium: m.opt_sev_medium(), low: m.opt_sev_low() });

  const hits = $derived(
    [
      { key: "PhysicalMaximumHitTaken", resist: null, label: m.ov_physical(), color: "var(--c-physical)" },
      { key: "FireMaximumHitTaken", resist: "FireResist", label: m.ov_fire(), color: "var(--c-fire)" },
      { key: "ColdMaximumHitTaken", resist: "ColdResist", label: m.ov_cold(), color: "var(--c-cold)" },
      { key: "LightningMaximumHitTaken", resist: "LightningResist", label: m.ov_lightning(), color: "var(--c-lightning)" },
      { key: "ChaosMaximumHitTaken", resist: "ChaosResist", label: m.ov_chaos(), color: "var(--c-chaos)" },
    ].map((h) => ({ ...h, value: n(h.key) })),
  );
  const weakest = $derived(hits.reduce((lo, h) => (h.value > 0 && (lo === null || h.value < lo.value) ? h : lo), null as (typeof hits)[number] | null));

  let breakdowns = $state<ReturnType<typeof CalcBreakdownWindows>>();
  let pinnedKeys = $state(new Set<string>());
  const bdLabels = $derived.by(() => {
    const out = new Map<string, string>();
    for (const r of build.sidebar?.rows ?? []) {
      if (r.stat && r.hasBreakdown && r.actor !== "minion" && !out.has(r.stat)) out.set(r.stat, statLabel(stripPobText(r.lhs ?? "").replace(/:\s*$/, "")));
    }
    return out;
  });
  const statRef = (stat: string): StatBreakdownRef => ({ stat, actor: "player" });
  const pinnedStat = (stat: string) => pinnedKeys.has(calcBreakdownKey(statRef(stat)));
  function bd(stat: string | null, title?: string) {
    if (!stat || !bdLabels.has(stat)) return {};
    const label = title ?? (bdLabels.get(stat) || stat);
    const open = (e: Event, pin: boolean) => breakdowns?.show(e.currentTarget as HTMLElement, statRef(stat), label, pin);
    return {
      role: "button",
      tabindex: 0,
      "data-bd": "",
      "aria-pressed": pinnedStat(stat),
      onmouseenter: (e: MouseEvent) => open(e, false),
      onmouseleave: () => breakdowns?.leave(),
      onclick: (e: MouseEvent) => open(e, true),
      onkeydown: (e: KeyboardEvent) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        open(e, true);
      },
    };
  }

  let tip = $state<{ tt: Tooltip; x: number; y: number } | null>(null);
  let tipTimer = 0;
  let tipRequest = 0;
  function showTip(e: MouseEvent | FocusEvent, fetch: () => Promise<Tooltip>, anchor?: Element | null) {
    clearTimeout(tipTimer);
    const request = ++tipRequest;
    const cell = (anchor ?? (e.currentTarget as HTMLElement | null))?.getBoundingClientRect();
    const x = cell && cell.right + 8 + 540 <= window.innerWidth ? cell.right + 8 : Math.max(8, (cell?.left ?? 8) - 548);
    const y = Math.min(cell?.top ?? 40, Math.max(window.innerHeight - 520, 40));
    tipTimer = window.setTimeout(async () => {
      try {
        const tt = await fetch();
        if (request === tipRequest) tip = { tt, x, y };
      } catch {}
    }, 120);
  }
  function hideTip() {
    tipRequest++;
    clearTimeout(tipTimer);
    tip = null;
  }

  const heads = $derived<Record<PanelId, { title: string; sum: string; num?: boolean }>>({
    gear: { title: m.ov_gear(), sum: m.ov_gear_sum({ count: slots.filter((s) => s.itemId > 0 && !s.nodeId && s.shown !== false && !s.inactive).length }) },
    skills: { title: m.ov_skills(), sum: m.ov_skills_sum({ count: skillRows.length }) },
    health: { title: m.ov_health(), sum: findings.length ? m.ov_health_sum({ count: findings.length }) : m.ov_health_ok() },
    defences: { title: m.ov_defences(), sum: weakest ? m.ov_defences_sum({ hit: fmt(weakest.value) }) : "" },
    passives: {
      title: m.ov_passives(),
      sum: info ? `${info.points.used}/${info.points.max}, ${info.points.ascUsed}/${info.points.ascMax} ${m.tree_points_asc()}` : "",
      num: true,
    },
  });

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
      move: (column, index) => overviewLayout.move(id, column, index),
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
    if (!overviewLayout.nudge(id, e.key)) return;
    overviewLayout.save();
    await tick();
    pageEl?.querySelector<HTMLElement>(`[data-sort="${id}"] .cardhead`)?.focus();
  }
</script>

{#snippet pin(stat: string | null)}
  {#if stat && pinnedStat(stat)}<span class="pinmark" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={10} /></span>{/if}
{/snippet}

{#snippet kv(stat: string, label: string, value: string, title = label)}
  <div class="kr" {...bd(stat, title)}><span class="k">{label}</span><span class="v num">{value}{@render pin(stat)}</span></div>
{/snippet}

{#if info}
  <div class="page scroll-hint" {@attach scrollHint} {@attach keepScroll("overview")} class:sorting={dragging !== null} bind:this={pageEl}>
    <div class="col" bind:this={colEls.left}>
      <section class="panel">
        <div class="hero">
          {#if build.tree}<ClassBanner version={build.tree.treeVersion} className={info.className} ascendancy={info.ascendClassName} />{/if}
          <div class="who">
            <span class="nm">{info.name}</span>
            <button class="cl" title={m.ov_asc_title()} onclick={() => (ascOpen = true)}>
              {m.ov_level()} <span class="num">{info.level}</span>
              <b style:color={nameColour}>{gameLocale.className(info.ascendClassName ?? info.className)}</b>{#if info.ascendClassName}<span class="dim">{gameLocale.className(info.className)}</span>{/if}
            </button>
            {#if summary?.mainSkill}
              {@const main = summary.mainSkill}
              {@const icon = artFor(info.mainSocketGroup, main)}
              <button
                class="skilllink"
                onclick={() => {
                  hideTip();
                  go("skills", { view: "skills", group: info.mainSocketGroup });
                }}
                onmouseenter={(e) => skillTip(e, info.mainSocketGroup, main)}
                onmouseleave={hideTip}
                onfocus={(e) => skillTip(e, info.mainSocketGroup, main)}
                onblur={hideTip}
              >{#if icon}<img src={icon} alt="" />{/if}{gameLocale.gem(stripPobText(main))}</button>
            {/if}
            <div class="heads">
              <div class="dps">
                <span class="big num" {...bd(headline.key, headline.label)}>{fmt(headline.value)}{@render pin(headline.key)}</span>
                <span class="dim">{headline.label}</span>
              </div>
              <div class="dps def">
                <span class="big num" {...bd("TotalEHP", m.ov_ehp())}>{fmt(n("TotalEHP"))}{@render pin("TotalEHP")}</span>
                <span class="dim">{m.ov_ehp()}</span>
              </div>
              <div class="kv ledger">
                {#if n("Speed") > 0}{@render kv("Speed", m.ov_speed(), `${fmt(n("Speed"), 2)}/s`)}{/if}
                {#if n("CritChance") > 0}{@render kv("CritChance", m.ov_crit(), `${fmt(n("CritChance"), 2)}%`)}{/if}
                {#if n("CritMultiplier") > 0}{@render kv("CritMultiplier", m.ov_crit_multi(), `${fmt(n("CritMultiplier") * 100)}%`)}{/if}
                {#if n("HitChance") > 0}{@render kv("HitChance", m.ov_hit(), `${fmt(n("HitChance"))}%`)}{/if}
              </div>
              <div class="kv ledger">
                {@render kv("Life", m.ov_life(), fmt(n("Life")))}
                {#if n("EnergyShield") > 0}{@render kv("EnergyShield", m.ov_es(), fmt(n("EnergyShield")))}{/if}
                {@render kv("Mana", m.ov_mana(), fmt(n("Mana")))}
                {#if game.isPoe2 && summary}{@render kv("Spirit", m.ov_spirit(), fmt(summary.spirit))}{/if}
              </div>
              <div class="kv ledger">
                {#each hits.filter((h) => h.resist) as h (h.key)}
                  {@const k = h.resist as string}
                  {@render kv(k, h.label, `${fmt(n(k))}%`, bdLabels.get(k))}
                {/each}
              </div>
            </div>
          </div>
        </div>
      </section>

      {@render panels("left")}
    </div>
    <div class="col" bind:this={colEls.right}>
      {@render panels("right")}
    </div>
    {#if overviewLayout.changed}<button class="reset" onclick={() => overviewLayout.reset()}>{m.ov_reset_layout()}</button>{/if}
  </div>

  {#snippet panels(column: Column)}
    {#each overviewLayout.columns[column] as id (id)}
      {@const open = overviewLayout.isOpen(id)}
      {@const kind = overlayKind(id)}
      <section class="panel" class:dragging={dragging === id} data-sort={id} animate:flip={{ duration: dragging === id ? 0 : 200 }}>
        {#snippet overlayActions()}
          {#if kind}
            {@const ov = overlays.configs[kind]}
            {@const hk = overlays.hotkey}
            {#if ov.open}
              <button
                type="button"
                class="ovact"
                class:locked={ov.clickThrough}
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
          {#snippet extra()}<span class="sum" class:num={heads[id].num}>{heads[id].sum}</span>{/snippet}
        </CardHead>
        {#if open}
          <div class="pb">
            {#if id === "gear"}{@render gearBody()}{:else if id === "skills"}{@render skillsBody()}{:else if id === "health"}{@render healthBody()}{:else if id === "defences"}{@render defencesBody()}{:else}{@render passivesBody()}{/if}
          </div>
        {/if}
      </section>
    {/each}
    {#if !overviewLayout.columns[column].length}<div class="slot-empty">{m.ov_drop_here()}</div>{/if}
  {/snippet}

  {#snippet gearBody()}
        <EquipmentGrid
          {slots}
          {items}
          game={game.current}
          groups={build.skills?.socketGroups ?? []}
          selectedItem={null}
          legend={false}
          framed
          weaponSet={useSecondWeaponSet ? 2 : 1}
          weaponSetDisabled={build.busy > 0}
          onweaponset={swapWeaponSet}
          onselect={(id) => go("items", { view: "items", item: id })}
          onitemhover={(e, id) => showTip(e, () => engine.itemTooltip({ itemId: id }))}
          ongemhover={(e, g, i) => showTip(e, () => engine.gemTooltip(g, i))}
          onleave={hideTip}
        />
  {/snippet}

  {#snippet skillsBody()}
        <SkillSummaryList
          rows={skillRows}
          groups={build.skills?.socketGroups ?? []}
          {art}
          game={game.current}
          spirit={summary ? { used: summary.spirit - summary.spiritUnreserved, total: summary.spirit, unreserved: summary.spiritUnreserved } : null}
          limit={SHOWN}
          onselect={(group) => {
            hideTip();
            go("skills", { view: "skills", group });
          }}
          onmore={() => go("skills")}
          ongemhover={(e, g, i, anchor) => showTip(e, () => engine.gemTooltip(g, i), anchor)}
          onleave={hideTip}
        />
  {/snippet}

  {#snippet healthBody()}
        {#each findings as f, i (i)}
          {@const view = AREA_VIEW[f.area]}
          <div class="finding">
            <span class="dot" class:warn={f.severity === "medium"} class:bad={f.severity === "high"} class:low={f.severity === "low"} role="img" aria-label={sevLabel[f.severity]} title={sevLabel[f.severity]}></span>
            <div class="ft"><div class="msg">{sentence(healthMessage(stripPobText(f.message)))}</div>{#if f.fix}<div class="fix">{healthFix(f.fix)}</div>{/if}</div>
            {#if view}<button class="golink" onclick={() => go(view)}>{m.ov_open_view({ view: VIEW_LABEL[view] })}</button>{/if}
          </div>
        {/each}
  {/snippet}

  {#snippet defencesBody()}
        <div class="dtab">
          <span class="cap">{m.ov_largest_hit()}</span>
          {#each hits as h (h.key)}
            <div class="drow">
              <span style:color={h.color}>{h.label}</span>
              <span class="v num" class:low={weakest?.key === h.key} title={weakest?.key === h.key ? m.ov_lowest_hit() : undefined} {...bd(h.key)}>{fmt(h.value)}{@render pin(h.key)}</span>
            </div>
          {/each}
        </div>
        <div class="kv">
          {#if n("Evasion") > 0}{@render kv("Evasion", m.ov_evasion(), fmt(n("Evasion")))}{/if}
          {#if n("Armour") > 0}{@render kv("Armour", m.ov_armour(), fmt(n("Armour")))}{/if}
          {@render kv("EffectiveBlockChance", m.ov_block(), `${fmt(n("EffectiveBlockChance"))}%`)}
          {@render kv("EffectiveSpellBlockChance", m.ov_spell_block(), `${fmt(n("EffectiveSpellBlockChance"))}%`)}
          {#if n("EffectiveSpellSuppressionChance") > 0}{@render kv("EffectiveSpellSuppressionChance", m.ov_suppression(), `${fmt(n("EffectiveSpellSuppressionChance"))}%`)}{/if}
          {@render kv("LifeRegenRecovery", m.ov_life_regen(), `${fmt(n("LifeRegenRecovery"), 1)}/s`)}
          {@render kv("ManaRegenRecovery", m.ov_mana_regen(), `${fmt(n("ManaRegenRecovery"), 1)}/s`)}
          {@render kv("EffectiveMovementSpeedMod", m.ov_movement(), `${n("EffectiveMovementSpeedMod") >= 1 ? "+" : ""}${fmt((n("EffectiveMovementSpeedMod") - 1) * 100, 1)}%`)}
        </div>
  {/snippet}

  {#snippet passivesBody()}
        <div class="pass">
          {#if nodesBy.keystones.length}
            <span class="k">{m.ov_keystones()}</span>
            <span class="links">{#each nodesBy.keystones as k, i (k.id)}{#if i}{", "}{/if}<button class="key" onmouseenter={(e) => nodeTipFor(e, k.id)} onfocus={(e) => nodeTipFor(e, k.id)} onmouseleave={() => (nodeTip = null)} onblur={() => (nodeTip = null)} onclick={() => ((nodeTip = null), go("tree", { view: "tree", node: k.id, name: k.name }))}>{gameLocale.passive(k.name)}</button>{/each}</span>
          {/if}
          {#if nodesBy.asc.length}
            <span class="k">{m.ov_ascendancy()}</span>
            <span class="links">{#each nodesBy.asc as k, i (k.id)}{#if i}{", "}{/if}<button class="asc" onmouseenter={(e) => nodeTipFor(e, k.id)} onfocus={(e) => nodeTipFor(e, k.id)} onmouseleave={() => (nodeTip = null)} onblur={() => (nodeTip = null)} onclick={() => ((nodeTip = null), go("tree", { view: "tree", node: k.id, name: k.name }))}>{gameLocale.passive(k.name)}</button>{/each}</span>
          {/if}
          <span class="k">{m.ov_notables()}</span><span>{m.ov_notables_count({ count: nodesBy.notables })}</span>
          {#if game.isPoe2 && (info.points.weaponSet1Used || info.points.weaponSet2Used)}
            <span class="k">{m.ov_weapon_sets()}</span>
            <span class="num sets"><span><span class="s1">I</span> {info.points.weaponSet1Used}/{info.points.weaponSetMax}</span><span><span class="s2">II</span> {info.points.weaponSet2Used}/{info.points.weaponSetMax}</span></span>
          {/if}
          {#if jewels.length}
            <span class="k">{m.ov_jewels()}</span>
            <span>{m.ov_jewels_sum({ count: jewels.length })}{#if jewels.some((j) => j.itemRarity === "UNIQUE")}{`, ${m.ov_jewels_unique({ count: jewels.filter((j) => j.itemRarity === "UNIQUE").length })}`}{/if}</span>
          {/if}
        </div>
  {/snippet}

  {#if ascOpen}<CharacterDialog mode="ascendancy" onclose={() => (ascOpen = false)} />{/if}
  {#if nodeTip}
    {@const id = nodeTip.node.id}
    <NodeTooltip
      node={nodeTip.node}
      fixed
      bind:el={nodeTipEl}
      left={nodeTip.x}
      top={nodeTipTop}
      override={build.tree?.overrides?.[String(id)]}
      notCalc={new Set(build.tree?.unsupported?.[String(id)] ?? [])}
    >
      {#snippet foot()}
        <span></span>
      {/snippet}
    </NodeTooltip>
  {/if}
  {#if tip}
    <PobTooltip lines={tip.tt.lines} header={tip.tt.header} runic={tip.tt.runic} uniqueGem={tip.tt.uniqueGem} itemArt={tip.tt.itemArt} x={tip.x} y={tip.y} />
  {/if}
  <CalcBreakdownWindows bind:this={breakdowns} revision={build.rev} onpinnedchange={(keys) => (pinnedKeys = keys)} />
{/if}

<style>
  .page {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 14px;
    display: grid;
    grid-template-columns: minmax(0, 1.5fr) minmax(320px, 1fr);
    gap: 14px;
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
  @media (max-width: 1100px) {
    .page {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .col {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 14px;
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
  .neg {
    color: var(--bad);
  }
  .dim {
    color: var(--fg-2);
  }

  .hero {
    position: relative;
    isolation: isolate;
    padding: 18px 20px 16px;
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    max-width: 680px;
  }
  .nm {
    font-size: 20px;
    font-weight: 600;
    color: var(--fg-0);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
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
    grid-template-columns: minmax(0, max-content) 56px minmax(0, max-content) 32px minmax(0, max-content);
    row-gap: 3px;
    margin-top: 18px;
  }
  .dps.def {
    grid-column: 3 / -1;
  }
  .kv.ledger {
    grid-row: 2;
    grid-template-columns: minmax(0, max-content) auto;
    column-gap: 24px;
    align-content: start;
    margin-top: 10px;
    padding: 0;
    border-top: 0;
  }
  .ledger + .ledger {
    grid-column: 3;
  }
  .ledger + .ledger + .ledger {
    grid-column: 5;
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

  .finding {
    display: grid;
    grid-template-columns: 8px minmax(0, 1fr) auto;
    align-items: baseline;
    gap: 10px;
    padding: 8px 12px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .finding:first-child {
    border-top: 0;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--fg-3);
  }
  .dot.warn {
    background: var(--warn);
  }
  .dot.bad {
    border-radius: 1px;
    rotate: 45deg;
    background: var(--bad);
  }
  .dot.low {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--fg-3);
  }
  .msg {
    color: var(--fg-0);
  }
  .fix {
    max-width: 80ch;
    margin-top: 2px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    line-height: 1.4;
  }
  .golink {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    white-space: nowrap;
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  .golink:hover {
    color: var(--fg-0);
    text-decoration-color: currentColor;
  }

  .dtab {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 28px;
    padding: 10px 12px;
    font-size: var(--fs-sm);
  }
  .cap {
    grid-column: 1 / -1;
    font-weight: 600;
    color: var(--fg-2);
  }
  .drow {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }
  .drow .v {
    color: var(--fg-0);
    text-align: right;
  }
  .drow .v.low {
    color: var(--warn);
  }
  .sets {
    display: inline-flex;
    gap: 16px;
  }
  .kv {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 4px 12px;
    padding: 10px 12px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .kr {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }
  .kv .k {
    color: var(--fg-2);
  }
  .kv .v {
    position: relative;
    color: var(--fg-0);
    text-align: right;
  }
  [data-bd] {
    position: relative;
    border-radius: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  [data-bd]:hover {
    background: var(--bg-hover);
  }
  .pinmark {
    position: absolute;
    top: -6px;
    right: -9px;
    display: grid;
    place-items: center;
    color: var(--focus);
  }
  .kv .pinmark,
  .dtab .pinmark {
    top: 50%;
    right: -11px;
    transform: translateY(-50%);
  }

  .pass {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 5px 24px;
    padding: 10px 12px 12px;
    font-size: var(--fs-sm);
    align-items: baseline;
  }
  .pass .k {
    color: var(--fg-2);
  }
  .links button {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .links button:hover {
    text-decoration: underline;
  }
  .key {
    color: var(--c-unique);
  }
  .asc {
    color: var(--fg-0);
  }
  .s1 {
    color: var(--bad);
    font-weight: 600;
  }
  .s2 {
    color: var(--ok);
    font-weight: 600;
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
