<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { onMount, tick } from "svelte";
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import { flip } from "svelte/animate";
  import { overviewLayout, type Column, type PanelId } from "$lib/state/overview-layout.svelte";
  import { sortDrag } from "$lib/sortable";
  import { engine, fetchBuildCode, type BuildSummary, type ItemInfo, type SanityCheck, type SlotInfo, type Tooltip } from "$lib/engine.svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { type Jump } from "$lib/state/ui.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { game } from "$lib/state/game.svelte";
  import { loadTree } from "$lib/tree/load";
  import { ascendancyPlate, portraitPins, type TNode, type TreeModel } from "$lib/tree/model";
  import { stripPobText } from "$lib/pobtext";
  import { statLabel } from "$lib/pob-labels";
  import ClassArt from "$lib/components/ClassArt.svelte";
  import CharacterDialog from "$lib/components/CharacterDialog.svelte";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import NodeTooltip from "$lib/components/NodeTooltip.svelte";
  import CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { calcBreakdownKey, type StatBreakdownRef } from "$lib/calc-breakdown";
  import { m } from "$lib/paraglide/messages";
  import { formatNumber } from "$lib/i18n/format";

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
  let items = $state<ItemInfo[]>([]);
  let stats = $state<Record<string, number>>({});
  let model = $state<TreeModel | null>(null);
  let ascOpen = $state(false);
  let loadedKey = "";
  let importStatus = $state<{ kind: "ok" | "fail"; message: string } | null>(null);

  $effect(() => {
    if (importStatus) {
      const t = setTimeout(() => (importStatus = null), 3000);
      return () => clearTimeout(t);
    }
  });

  /** Быстрый импортビルда из буфера обмена по Ctrl+V. */
  async function handleQuickImport() {
    if (!build.loaded) {
      importStatus = { kind: "fail", message: m.ov_quick_import_not_ready() };
      return;
    }

    let text: string | null;
    try {
      text = await readText();
    } catch {
      importStatus = { kind: "fail", message: m.ov_quick_import_failed({ detail: "" }) };
      return;
    }
    if (!text || !text.trim()) {
      importStatus = { kind: "fail", message: m.ov_quick_import_empty() };
      return;
    }
    const input = text.trim();

    // Распознаём URL (pobb.in, Maxroll, poe.ninja и т.п.) — забираем код через fetch_build_code.
    // Если URL не поддерживается или сайт недоступен, сообщаем об ошибке явно.
    let code: string;
    let name: string | undefined;
    let fetchFailed = false;
    try {
      const url = new URL(input);
      if (url.protocol === "http:" || url.protocol === "https:") {
        const fetched = await fetchBuildCode(input);
        code = fetched.code;
        name = fetched.site;
      } else {
        code = input;
      }
    } catch {
      // Не URL — считаем сырым PoB-кодом
      code = input;
    }

    try {
      await engine.loadBuildCode(code, name);
      importStatus = { kind: "ok", message: m.ov_quick_imported() };
    } catch (e) {
      importStatus = {
        kind: "fail",
        message: fetchFailed
          ? m.ov_quick_import_url_failed()
          : m.ov_quick_import_failed({ detail: String((e as Error)?.message ?? "") }),
      };
    }
  }

  $effect(() => {
    const key = `${build.info?.generation}:${build.rev}`;
    if (!build.loaded || key === loadedKey) return;
    loadedKey = key;
    Promise.all([engine.buildSummary(), engine.sanityCheck(), engine.listSlots(), engine.getItems(), engine.getStats(FIELDS)])
      .then(([s, c, l, i, st]) => {
        summary = s;
        sanity = c;
        slots = l.slots;
        items = i.items;
        stats = Object.fromEntries(Object.entries(st.stats).filter(([, v]) => typeof v === "number")) as Record<string, number>;
      })
      .catch(() => {});
  });

  $effect(() => {
    const v = build.tree?.treeVersion;
    if (!v) return;
    let live = true;
    loadTree(v)
      .then((t) => live && (model = t.model))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const info = $derived(build.info);
  const n = (k: string) => stats[k] ?? 0;
  const fmt = (v: number, digits = 0) => formatNumber(v, { maximumFractionDigits: digits, minimumFractionDigits: digits });

  const headline = $derived.by(() => {
    for (const [k, label] of [["FullDPS", m.ov_dps()], ["CombinedDPS", m.ov_dps()], ["TotalDPS", m.ov_dps()], ["TotalDotDPS", m.ov_dot_dps()], ["AverageDamage", m.ov_average_damage()], ["AverageHit", m.ov_average_hit()]] as const) {
      if (n(k) > 0) return { key: k as string | null, value: n(k), label };
    }
    return { key: null, value: 0, label: m.ov_dps() };
  });

  function go(view: ViewId, jump?: Jump) {
    goTo(view, jump ?? null);
  }

  const ORDER: Record<string, number> = { active: 0, trigger: 1, meta: 2, persistent: 3, granted: 4 };
  const supportsOf = $derived(new Map((build.skills?.socketGroups ?? []).map((g) => [g.index, g.gems.filter((x) => x.support && x.enabled !== false).map((x) => x.nameSpec ?? x.name)])));
  const skillRows = $derived(
    (summary?.skills ?? [])
      .filter((r) => r.enabled)
      .slice()
      .sort((a, b) => Number(b.main) - Number(a.main) || ORDER[a.press] - ORDER[b.press] || a.group - b.group),
  );
  const SHOWN = 9;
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

  const PORTRAIT = 136;
  const allocated = $derived(new Set(build.tree?.allocatedNodes ?? []));
  const ascPins = $derived.by(() => {
    const name = info?.ascendClassName;
    if (!model || !name) return [];
    const plate = ascendancyPlate(model, info?.className ?? null, name);
    return plate ? portraitPins(model, plate, PORTRAIT) : [];
  });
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

  const hits = $derived(
    [
      { key: "PhysicalMaximumHitTaken", label: m.ov_physical(), color: "var(--c-physical)" },
      { key: "FireMaximumHitTaken", label: m.ov_fire(), color: "var(--c-fire)" },
      { key: "ColdMaximumHitTaken", label: m.ov_cold(), color: "var(--c-cold)" },
      { key: "LightningMaximumHitTaken", label: m.ov_lightning(), color: "var(--c-lightning)" },
      { key: "ChaosMaximumHitTaken", label: m.ov_chaos(), color: "var(--c-chaos)" },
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
    defences: { title: m.ov_defences(), sum: m.ov_defences_sum() },
    passives: {
      title: m.ov_passives(),
      sum: info ? `${info.points.used}/${info.points.max} · ${info.points.ascUsed}/${info.points.ascMax} ${m.tree_points_asc()}` : "",
      num: true,
    },
  });

  let pageEl = $state<HTMLDivElement>();
  const colEls: Partial<Record<Column, HTMLDivElement>> = {};
  let dragging = $state<PanelId | null>(null);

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
      onend: () => {
        dragging = null;
        overviewLayout.save();
      },
    });
  }

  async function nudge(e: KeyboardEvent, id: PanelId) {
    if (!e.key.startsWith("Arrow")) return;
    e.preventDefault();
    if (!overviewLayout.nudge(id, e.key)) return;
    overviewLayout.save();
    await tick();
    pageEl?.querySelector<HTMLElement>(`[data-grip="${id}"]`)?.focus();
  }

  // Глобальный слушатель Ctrl+V (латинская и русская раскладка) для быстрого импортаビルда из буфера обмена.
  // Срабатывает когда приложение в фокусе и пользователь на странице Обзора.
  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (!e.ctrlKey || (e.key !== "v" && e.key !== "м")) return;
      e.preventDefault();
      void handleQuickImport();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

{#snippet pin(stat: string | null)}
  {#if stat && pinnedStat(stat)}<span class="pinmark" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={10} /></span>{/if}
{/snippet}

{#snippet kv(stat: string, label: string, value: string)}
  <div class="kr" {...bd(stat, label)}><span>{label}</span><span class="v num">{value}{@render pin(stat)}</span></div>
{/snippet}

{#if importStatus}
  <div class="import-toast" class:ok={importStatus.kind === "ok"}>
    {importStatus.message}
  </div>
{/if}
{#if info}
  <div class="page scroll-hint" {@attach scrollHint} {@attach keepScroll("overview")} class:sorting={dragging !== null} bind:this={pageEl}>
    <div class="col" bind:this={colEls.left}>
      <section class="panel">
        <div class="hero">
          <div class="portrait-wrap">
            <button class="portrait" title={m.ov_asc_title()} onclick={() => (ascOpen = true)}>
              {#if build.tree}<ClassArt version={build.tree.treeVersion} className={info.className} ascendancy={info.ascendClassName} size={PORTRAIT} {allocated} />{/if}
            </button>
            {#each ascPins as p (p.node.id)}
              <button
                class="pin"
                style:left="{p.left}px"
                style:top="{p.top}px"
                style:width="{p.size}px"
                style:height="{p.size}px"
                tabindex={p.notable ? 0 : -1}
                aria-label={p.node.name}
                onmouseenter={(e) => showNodeTip(e, p.node)}
                onmouseleave={() => (nodeTip = null)}
                onfocus={(e) => showNodeTip(e, p.node)}
                onblur={() => (nodeTip = null)}
                onclick={() => go("tree", { view: "tree", node: p.node.id, name: p.node.name })}
              ></button>
            {/each}
          </div>
          <div class="who">
            <span class="nm">{info.name}</span>
            <span class="cl">
              {m.ov_level()} <span class="num">{info.level}</span>
              <b>{info.ascendClassName ?? info.className}</b>{#if info.ascendClassName}<span class="dim">{` · ${info.className}`}</span>{/if}
            </span>
            <div class="dps">
              <span class="big num" {...bd(headline.key, headline.label)}>{fmt(headline.value)}{@render pin(headline.key)}</span>
              <span class="dim">{headline.label}</span>
              {#if summary?.mainSkill}
                <button class="skillchip" onclick={() => go("skills", { view: "skills", group: info.mainSocketGroup })}>{stripPobText(summary.mainSkill)}</button>
              {/if}
            </div>
            <span class="sub">
              {#if n("Speed") > 0}<span {...bd("Speed")}><span class="num">{fmt(n("Speed"), 2)}</span>{m.ov_per_second()}{@render pin("Speed")}</span>{/if}
              {#if n("CritChance") > 0}<span class="sep">·</span><span {...bd("CritChance")}><span class="num">{fmt(n("CritChance"), 1)}%</span> {m.ov_crit()}{@render pin("CritChance")}</span>{/if}
              {#if n("CritMultiplier") > 0}<span class="sep">·</span><span {...bd("CritMultiplier")}><span class="num">{fmt(n("CritMultiplier") * 100)}%</span> {m.ov_crit_multi()}{@render pin("CritMultiplier")}</span>{/if}
              {#if n("HitChance") > 0}<span class="sep">·</span><span {...bd("HitChance")}><span class="num">{fmt(n("HitChance"))}%</span> {m.ov_hit()}{@render pin("HitChance")}</span>{/if}
            </span>
          </div>
        </div>
        <div class="tiles">
          <div class="tile" style:--accent="var(--fg-2)" {...bd("TotalEHP", m.ov_ehp())}><span class="k">{m.ov_ehp()}</span><span class="v num">{fmt(n("TotalEHP"))}</span>{@render pin("TotalEHP")}</div>
          <div class="tile" style:--accent="var(--c-life)" {...bd("Life", m.ov_life())}><span class="k">{m.ov_life()}</span><span class="v num">{fmt(n("Life"))}</span>{@render pin("Life")}</div>
          {#if n("EnergyShield") > 0}<div class="tile" style:--accent="var(--c-es)" {...bd("EnergyShield", m.ov_es())}><span class="k">{m.ov_es()}</span><span class="v num">{fmt(n("EnergyShield"))}</span>{@render pin("EnergyShield")}</div>{/if}
          <div class="tile" style:--accent="var(--c-mana)" {...bd("Mana", m.ov_mana())}><span class="k">{m.ov_mana()}</span><span class="v num">{fmt(n("Mana"))}</span>{@render pin("Mana")}</div>
          {#if game.isPoe2 && summary}
            <div class="tile" style:--accent="var(--c-spirit)" {...bd("Spirit", m.ov_spirit())}>
              <span class="k">{m.ov_spirit()}</span>
              <span class="v num">{fmt(summary.spirit)}{#if summary.spiritUnreserved < 0}<span class="neg">{` ${fmt(summary.spiritUnreserved)}`}</span>{/if}</span>
              {@render pin("Spirit")}
            </div>
          {/if}
        </div>
        <div class="tiles res">
          {#each [["FireResist", m.ov_fire(), "var(--c-fire)"], ["ColdResist", m.ov_cold(), "var(--c-cold)"], ["LightningResist", m.ov_lightning(), "var(--c-lightning)"], ["ChaosResist", m.ov_chaos(), "var(--c-chaos)"]] as [k, label, color] (k)}
            <div class="tile" style:--accent={color} {...bd(k)}><span class="k">{label}</span><span class="v num" class:low={n(k) < 75}>{fmt(n(k))}%</span>{@render pin(k)}</div>
          {/each}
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
      <section class="panel" class:dragging={dragging === id} data-sort={id} animate:flip={{ duration: dragging === id ? 0 : 200 }}>
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="ph" onpointerdown={(e) => startDrag(e, id)}>
          <button class="grip" data-grip={id} aria-label={m.ov_move({ section: heads[id].title })} title={m.ov_move({ section: heads[id].title })} onkeydown={(e) => nudge(e, id)}>
            <Icon name="dots-six-vertical" size={12} />
          </button>
          <span class="t">{heads[id].title}</span>
          <span class="s" class:num={heads[id].num}>{heads[id].sum}</span>
        </div>
        {#if id === "gear"}{@render gearBody()}{:else if id === "skills"}{@render skillsBody()}{:else if id === "health"}{@render healthBody()}{:else if id === "defences"}{@render defencesBody()}{:else}{@render passivesBody()}{/if}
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
          onselect={(id) => go("items", { view: "items", item: id })}
          onitemhover={(e, id) => showTip(e, () => engine.itemTooltip({ itemId: id }))}
          ongemhover={(e, g, i) => showTip(e, () => engine.gemTooltip(g, i))}
          onleave={hideTip}
        />
  {/snippet}

  {#snippet skillsBody()}
        <div class="skills">
          {#each skillRows.slice(0, SHOWN) as r, i}
            {#if r.press === "persistent" && (i === 0 || skillRows[i - 1].press !== "persistent")}
              <div class="grp">
                {m.ov_persistent()}{#if game.isPoe2 && summary}<span class:neg={summary.spiritUnreserved < 0}>{` · ${m.ov_spirit_used({ used: fmt(summary.spirit - summary.spiritUnreserved), total: fmt(summary.spirit) })}`}</span>{/if}
              </div>
            {/if}
            <button
              class="sk"
              class:main={r.main}
              onclick={() => {
                hideTip();
                go("skills", { view: "skills", group: r.group });
              }}
              onmouseenter={(e) => skillTip(e, r.group, r.skill)}
              onmouseleave={hideTip}
              onfocus={(e) => skillTip(e, r.group, r.skill)}
              onblur={hideTip}
            >
              <span class="g">{stripPobText(r.skill)}{#if r.main}<span class="tag">{m.sidebar_main_skill()}</span>{/if}</span>
              <span class="sup">{(supportsOf.get(r.group) ?? []).join(" · ")}</span>
            </button>
          {/each}
          {#if skillRows.length > SHOWN}
            <button class="sk more" onclick={() => go("skills")}>{m.ov_more_skills({ count: skillRows.length - SHOWN })}</button>
          {/if}
        </div>
  {/snippet}

  {#snippet healthBody()}
        {#each findings as f, i (i)}
          {@const view = AREA_VIEW[f.area]}
          <div class="finding">
            <span class="dot" class:warn={f.severity === "medium"} class:bad={f.severity === "high"}></span>
            <div class="ft"><div class="msg">{sentence(stripPobText(f.message))}</div>{#if f.fix}<div class="fix">{f.fix}</div>{/if}</div>
            {#if view}<button class="golink" onclick={() => go(view)}>{VIEW_LABEL[view]} →</button>{/if}
          </div>
        {/each}
  {/snippet}

  {#snippet defencesBody()}
        <div class="hits">
          {#each hits as h (h.key)}
            <div class="hit" class:weak={weakest?.key === h.key} style:color={h.color} title={weakest?.key === h.key ? m.ov_lowest_hit() : undefined} {...bd(h.key)}>
              <span class="k">{h.label}</span>
              <span class="v num">{fmt(h.value)}</span>
              {@render pin(h.key)}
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
            <span class="links">{#each nodesBy.keystones as k, i (k.id)}{#if i}<span class="sep">·</span>{/if}<button class="key" onmouseenter={(e) => nodeTipFor(e, k.id)} onfocus={(e) => nodeTipFor(e, k.id)} onmouseleave={() => (nodeTip = null)} onblur={() => (nodeTip = null)} onclick={() => ((nodeTip = null), go("tree", { view: "tree", node: k.id, name: k.name }))}>{k.name}</button>{/each}</span>
          {/if}
          {#if nodesBy.asc.length}
            <span class="k">{m.ov_ascendancy()}</span>
            <span class="links">{#each nodesBy.asc as k, i (k.id)}{#if i}<span class="sep">·</span>{/if}<button class="asc" onmouseenter={(e) => nodeTipFor(e, k.id)} onfocus={(e) => nodeTipFor(e, k.id)} onmouseleave={() => (nodeTip = null)} onblur={() => (nodeTip = null)} onclick={() => ((nodeTip = null), go("tree", { view: "tree", node: k.id, name: k.name }))}>{k.name}</button>{/each}</span>
          {/if}
          <span class="k">{m.ov_notables()}</span><span>{m.ov_notables_count({ count: nodesBy.notables })}</span>
          {#if game.isPoe2 && (info.points.weaponSet1Used || info.points.weaponSet2Used)}
            <span class="k">{m.ov_weapon_sets()}</span>
            <span class="num"><span class="s1">I</span> {info.points.weaponSet1Used}/{info.points.weaponSetMax}<span class="sep">·</span><span class="s2">II</span> {info.points.weaponSet2Used}/{info.points.weaponSetMax}</span>
          {/if}
          {#if jewels.length}
            <span class="k">{m.ov_jewels()}</span>
            <span>{m.ov_jewels_sum({ count: jewels.length })}{#if jewels.some((j) => j.itemRarity === "UNIQUE")}{` · ${m.ov_jewels_unique({ count: jewels.filter((j) => j.itemRarity === "UNIQUE").length })}`}{/if}</span>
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
        {#if allocated.has(id)}<span style:color="var(--ok)">{m.tree_allocated()}</span>{:else}<span></span>{/if}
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
    scrollbar-width: none;
  }
  .page::-webkit-scrollbar {
    display: none;
  }
  .sorting {
    cursor: grabbing;
    user-select: none;
  }
  .sorting .panel > :not(.ph) {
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
  .ph {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 7px 12px;
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-3);
  }
  [data-sort] > .ph {
    padding-left: 6px;
    cursor: grab;
    user-select: none;
  }
  .sorting .ph {
    cursor: grabbing;
  }
  .grip {
    appearance: none;
    align-self: center;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--fg-4);
    cursor: inherit;
  }
  .ph:hover .grip,
  .dragging .grip {
    color: var(--fg-2);
  }
  .grip:focus-visible {
    outline: 1px solid var(--focus);
    color: var(--fg-1);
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
  .ph .t {
    font-size: var(--fs-xs);
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-0);
  }
  .ph .s {
    margin-left: auto;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .neg {
    color: var(--bad);
  }
  .sep {
    margin: 0 5px;
    color: var(--fg-4);
  }
  .dim {
    color: var(--fg-2);
  }

  .hero {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 18px;
    padding: 16px;
  }
  .portrait {
    appearance: none;
    position: relative;
    display: inline-flex;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: none;
    box-shadow: 0 0 0 1px var(--line-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .portrait:hover {
    box-shadow: 0 0 0 1px var(--fg-2);
  }
  .portrait-wrap {
    position: relative;
    display: inline-flex;
    align-self: start;
  }
  .pin {
    appearance: none;
    position: absolute;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: none;
    transform: translate(-50%, -50%);
    cursor: var(--cursor-pointer, pointer);
  }
  .pin:hover,
  .pin:focus-visible {
    outline: none;
    box-shadow: 0 0 0 1.5px var(--fg-0);
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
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
    color: var(--fg-1);
    font-size: var(--fs-sm);
  }
  .cl b {
    margin-left: 4px;
    font-weight: 500;
    color: var(--c-class);
  }
  .dps {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 10px;
    margin-top: 10px;
  }
  .big {
    font-size: 30px;
    color: var(--fg-0);
    letter-spacing: -0.02em;
  }
  .skillchip {
    appearance: none;
    padding: 1px 9px;
    border: 1px solid var(--line-2);
    border-radius: 12px;
    background: transparent;
    color: var(--c-gem);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .skillchip:hover {
    background: var(--bg-hover);
  }
  .sub {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .sub .num {
    color: var(--fg-1);
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(110px, 1fr));
    border-top: 1px solid var(--line-0);
  }
  .tile {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 9px 12px 10px;
    border-right: 1px solid var(--line-0);
    box-shadow: inset 0 -2px 0 color-mix(in oklab, var(--accent) 70%, transparent);
    transition: box-shadow 160ms ease;
  }
  .tile[data-bd]:hover {
    box-shadow: inset 0 -4px 0 var(--accent);
  }
  .tile:last-child {
    border-right: 0;
  }
  .tile .k {
    font-size: var(--fs-xs);
    color: var(--accent);
  }
  .tile .v {
    font-size: 17px;
    color: var(--fg-0);
  }
  .tile .neg {
    font-size: var(--fs-sm);
  }
  .res {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
  .res .tile {
    padding: 6px 12px 7px;
  }
  .res .tile .v {
    font-size: var(--fs-md, 14px);
  }
  .res .tile .v.low {
    color: var(--warn);
  }

  .skills {
    display: flex;
    flex-direction: column;
  }
  .sk {
    appearance: none;
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: baseline;
    gap: 12px;
    padding: 6px 12px;
    border: 0;
    border-top: 1px solid var(--line-0);
    background: transparent;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .sk:first-child {
    border-top: 0;
  }
  .sk:hover {
    background: var(--bg-hover);
  }
  .sk.main {
    background: color-mix(in oklab, var(--focus) 10%, transparent);
  }
  .sk .g {
    color: var(--c-gem);
    white-space: nowrap;
  }
  .sk .tag {
    display: inline-flex;
    align-items: center;
    margin-left: 8px;
    padding: 1px 7px;
    border: 1px solid color-mix(in oklab, var(--focus) 45%, transparent);
    border-radius: 999px;
    background: color-mix(in oklab, var(--focus) 12%, transparent);
    font-size: var(--fs-2xs);
    font-weight: 600;
    line-height: 1.4;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    vertical-align: 1px;
    color: var(--focus);
  }
  .sk .sup {
    color: var(--fg-3);
    font-size: var(--fs-xs);
    text-align: right;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sk.more {
    display: block;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .grp {
    padding: 7px 12px 3px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-2xs);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--fg-3);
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
  .ph + .finding {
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
    background: var(--bad);
  }
  .msg {
    color: var(--fg-0);
  }
  .fix {
    margin-top: 2px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    line-height: 1.4;
  }
  .golink {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--focus);
    font: inherit;
    font-size: var(--fs-xs);
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
  }
  .golink:hover {
    text-decoration: underline;
  }

  .hits {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
  }
  .hit {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 8px 10px;
    border-right: 1px solid var(--line-0);
  }
  .hit:last-child {
    border-right: 0;
  }
  .hit .k {
    font-size: var(--fs-xs);
  }
  .hit .v {
    color: var(--fg-0);
    font-size: var(--fs-md, 14px);
  }
  .hit.weak .v {
    color: var(--warn);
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
  .tile[data-bd],
  .hit[data-bd] {
    border-radius: 0;
  }
  .pinmark {
    position: absolute;
    top: -6px;
    right: -9px;
    display: grid;
    place-items: center;
    color: var(--focus);
  }
  .tile .pinmark,
  .hit .pinmark {
    top: 5px;
    right: 5px;
  }
  .kv .pinmark {
    top: 50%;
    right: -11px;
    transform: translateY(-50%);
  }

  .pass {
    display: grid;
    grid-template-columns: 96px minmax(0, 1fr);
    gap: 7px 10px;
    padding: 10px 12px 12px;
    font-size: var(--fs-sm);
    align-items: baseline;
  }
  .pass .k {
    font-size: var(--fs-xs);
    color: var(--fg-3);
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
  .import-toast {
    grid-column: 1 / -1;
    padding: 8px 12px;
    border-radius: var(--r-2);
    font-size: var(--fs-sm);
    margin-bottom: 8px;
    animation: toast-in 180ms ease-out;
  }
  .import-toast.ok {
    background: color-mix(in srgb, var(--ok) 15%, transparent);
    color: var(--fg-0);
    border: 1px solid var(--ok);
  }
  .import-toast:not(.ok) {
    background: color-mix(in srgb, var(--bad) 15%, transparent);
    color: var(--fg-0);
    border: 1px solid var(--bad);
  }

  @keyframes toast-in {
    from { opacity: 0; transform: translateY(-6px); }
    to { opacity: 1; transform: translateY(0); }
  }
</style>
