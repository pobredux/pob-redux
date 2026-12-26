<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import {
    engine,
    type GearDefenceProfile,
    type GearDpsStat,
    type GearProposal,
    type SkillOptLevelMode,
    type SkillOptMetric,
    type SkillOptSupportTypes,
  } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { decider } from "$lib/state/decide.svelte";
  import { game } from "$lib/state/game.svelte";
  import { optimise as opt, type OptimiseTab } from "$lib/state/optimise.svelte";
  import { stripPobText } from "$lib/pobtext";
  import BuySimilarDialog from "$lib/components/BuySimilarDialog.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { gemErrorText, groupLabel, optimiserNote, optimiserReason, unsupportedText, utilitySupportText } from "$lib/engine-text";
  import { slotLabel } from "$lib/pob-labels";
  import { formatNumber } from "$lib/i18n/format";
  import { overviewData as data } from "$lib/overview/data.svelte";
  import OvHealth from "$lib/overview/OvHealth.svelte";

  let { part = null }: { part?: "review" | OptimiseTab | null } = $props();

  data.use("summary", "sanity", "gear");
  const summary = $derived(data.summary);
  const sanity = $derived(data.sanity);
  const slots = $derived(data.slots.filter((x) => x.shown !== false && !x.inactive));
  const tab = $derived(part && part !== "review" ? part : opt.activeTab);
  const scrollKey = (key: string) => (part ? `${key}:module` : key);

  $effect(() => opt.syncBuild());

  const OPT_SLOTS = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Belt", "Amulet", "Ring 1", "Ring 2", "Ring 3"];

  $effect(() => {
    const lvl = summary?.characterLevel;
    const cap = game.isPoe2 ? 82 : 86;
    if (lvl && !opt.itemLevelTouched) opt.itemLevel = Math.min(cap, lvl);
  });

  const gearSlots = $derived(
    OPT_SLOTS.map((slotName) => {
      const s = slots.find((x) => x.slot === slotName);
      if (!s) return null;
      return {
        slot: slotName,
        name: s.itemName,
        empty: s.itemId <= 0,
        unique: s.itemRarity === "UNIQUE" || s.itemRarity === "RELIC",
      };
    }).filter((x): x is NonNullable<typeof x> => x !== null),
  );

  $effect(() => {
    const rares = gearSlots.filter((e) => !e.empty && !e.unique).map((e) => e.slot);
    if (!opt.slotsSeeded && rares.length) {
      opt.slotsSeeded = true;
      if (opt.chosen.size === 0) opt.chosen = new Set(rares);
    }
  });

  const optimisableGroups = $derived(
    (build.skills?.socketGroups ?? []).filter(
      (g) => g.enabled && g.slotEnabled && g.skills.length > 0 && g.gems.some((gem) => gem.support && gem.enabled && !gem.granted),
    ),
  );

  $effect(() => {
    const list = optimisableGroups;
    if (!opt.skillGroupsSeeded && list.length) {
      opt.skillGroupsSeeded = true;
      const main = list.find((g) => g.isMainSkill) ?? list[0];
      if (main && opt.skillGroups.size === 0) opt.skillGroups = new Set([main.index]);
    }
  });

  $effect(() => {
    if (game.isPoe2 && opt.skillSupportTypes === "EXCEPTIONAL") opt.skillSupportTypes = "ALL";
    if (game.isPoe1 && opt.skillSupportTypes === "LINEAGE") opt.skillSupportTypes = "ALL";
  });

  let buyFor = $state<GearProposal | null>(null);

  const activeDpsKey = $derived(opt.result?.dpsStat ?? opt.dpsStat);

  const HEADLINE = $derived<{ key: string; label: string; pct?: boolean }[]>([
    { key: "Life", label: m.opt_stat_life() },
    { key: "EnergyShield", label: m.opt_stat_es() },
    { key: "TotalEHP", label: m.opt_stat_ehp() },
    { key: "Armour", label: m.opt_stat_armour() },
    { key: "Evasion", label: m.opt_stat_evasion() },
    {
      key: activeDpsKey,
      label:
        activeDpsKey === "FullDPS"
          ? m.opt_dps_full()
          : activeDpsKey === "AverageDamage"
            ? m.opt_dps_avg_hit()
            : activeDpsKey === "TotalDot"
              ? m.opt_dps_dot()
              : m.opt_stat_dps(),
    },
    ...(game.isPoe2 ? [{ key: "Spirit", label: m.opt_spirit() }] : [{ key: "SpellSuppressionChance", label: m.opt_stat_suppression(), pct: true }]),
    { key: "FireResist", label: m.opt_stat_fire_res(), pct: true },
    { key: "ColdResist", label: m.opt_stat_cold_res(), pct: true },
    { key: "LightningResist", label: m.opt_stat_lightning_res(), pct: true },
    { key: "ChaosResist", label: m.opt_stat_chaos_res(), pct: true },
    { key: "Str", label: m.opt_stat_str() },
    { key: "Dex", label: m.opt_stat_dex() },
    { key: "Int", label: m.opt_stat_int() },
  ]);

  const fmt = (v: number | undefined, pct = false) =>
    v == null ? "" : pct ? `${Math.round(v)}%` : formatNumber(Math.round(v));
  const fmtDelta = (v: number | undefined, pct = false) => {
    if (v == null || Math.abs(v) < 0.5) return "";
    const n = Math.round(v);
    return (n > 0 ? "+" : "") + (pct ? `${n}%` : formatNumber(n));
  };
  const fmtPct = (v: number) => `${v >= 0 ? "+" : ""}${Math.abs(v) >= 10 ? Math.round(v) : (Math.round(v * 10) / 10).toFixed(1)}%`;
  const deltaClass = (v: number | undefined) => (v == null || Math.abs(v) < 0.5 ? "" : v > 0 ? "up" : "down");
  const PCT_STATS = new Set(["Life", "EnergyShield", "TotalEHP", "Armour", "Evasion", "CombinedDPS", "FullDPS", "AverageDamage", "TotalDot", "MinionDPS"]);
  const relPct = (key: string, delta: number | undefined, base: number | null | undefined) => {
    if (!PCT_STATS.has(key) || delta == null || Math.abs(delta) < 0.5 || base == null || !(base > 0)) return "";
    const pct = (100 * delta) / base;
    return Math.abs(pct) < 0.05 || Math.abs(pct) >= 1000 ? "" : fmtPct(pct);
  };
  const proposalBase = (p: GearProposal, key: string) => (p.output?.[key] == null ? null : p.output[key] - (p.delta[key] ?? 0));

  const DELTA_KEYS = $derived<{ key: string; label: string; pct?: boolean }[]>([
    { key: "Life", label: m.opt_delta_life() },
    { key: "EnergyShield", label: m.opt_delta_es() },
    { key: "TotalEHP", label: m.opt_delta_ehp() },
    { key: activeDpsKey, label: m.opt_delta_dps() },
    { key: "Armour", label: m.opt_delta_armour() },
    { key: "Evasion", label: m.opt_delta_evasion() },
    ...(game.isPoe2 ? [{ key: "Spirit", label: m.opt_delta_spirit() }] : [{ key: "SpellSuppressionChance", label: m.opt_delta_suppression(), pct: true }]),
    { key: "FireResist", label: m.opt_delta_fire(), pct: true },
    { key: "ColdResist", label: m.opt_delta_cold(), pct: true },
    { key: "LightningResist", label: m.opt_delta_lightning(), pct: true },
    { key: "ChaosResist", label: m.opt_delta_chaos(), pct: true },
    { key: "Str", label: m.opt_delta_str() },
    { key: "Dex", label: m.opt_delta_dex() },
    { key: "Int", label: m.opt_delta_int() },
  ]);

  const DEFENCE_OPTIONS = $derived<[GearDefenceProfile, string][]>([
    ["auto", m.opt_defence_auto()],
    ["any", m.opt_defence_any()],
    ["Armour", m.opt_stat_armour()],
    ["Evasion", m.opt_stat_evasion()],
    ["Energy Shield", m.opt_stat_es()],
    ["Armour/Evasion", m.opt_defence_armour_evasion()],
    ["Armour/Energy Shield", m.opt_defence_armour_es()],
    ["Evasion/Energy Shield", m.opt_defence_evasion_es()],
  ]);

  const SKILL_TARGETS = $derived<[SkillOptMetric, string][]>([
    ["CombinedDPS", m.opt_dps_combined()],
    ["FullDPS", m.opt_dps_full()],
    ["AverageDamage", m.opt_dps_avg_hit()],
    ["TotalDot", m.opt_dps_dot()],
    ["TotalEHP", m.opt_tree_ehp()],
  ]);

  const SKILL_POOLS = $derived<[SkillOptSupportTypes, string][]>(
    game.isPoe2
      ? [
          ["ALL", m.opt_skill_pool_all()],
          ["NORMAL", m.opt_skill_pool_normal()],
          ["LINEAGE", m.opt_skill_pool_lineage()],
        ]
      : [
          ["ALL", m.opt_skill_pool_all()],
          ["NORMAL", m.opt_skill_pool_normal()],
          ["EXCEPTIONAL", m.opt_skill_pool_exceptional()],
        ],
  );

  const sevClass: Record<string, string> = { high: "bad", medium: "warn", low: "low" };
  const sevLabel = $derived<Record<string, string>>({ high: m.opt_sev_high(), medium: m.opt_sev_medium(), low: m.opt_sev_low() });

  const plainImplicit = (s: string) =>
    s
      .split("\n")[0]
      .replace(/\{[^}]*\}/g, "")
      .replace(/\(?[\d.]+-[\d.]+\)?%?/g, "")
      .replace(/\s+/g, " ")
      .trim();

  const TREE_STATS = $derived<[string, string][]>([
    ["Life", m.opt_stat_life()],
    ["EnergyShield", m.opt_tree_es()],
    ["TotalEHP", m.opt_tree_ehp()],
    ["CombinedDPS", m.opt_stat_dps()],
    ["Armour", m.opt_stat_armour()],
    ["EffectiveMovementSpeedMod", m.opt_tree_speed()],
  ]);
  $effect(() => {
    if (!opt.treeStatChosen && summary) opt.treeStat = summary.energyShield > summary.life ? "EnergyShield" : "Life";
  });

  const unspent = $derived(summary ? Math.max(0, summary.pointsAvailableMax - summary.passivePointsSpent) : 0);
  const fmtGain = (v: number) => (Math.abs(v) >= 100 ? formatNumber(Math.round(v)) : (Math.round(v * 10) / 10).toString());
  const planPct = $derived.by(() => {
    const plan = opt.plan;
    if (!plan) return null;
    let base = plan.base;
    const picks = plan.picks.map((p) => {
      const rel = relPct(plan.stat, p.gain, base);
      if (base != null) base += p.gain;
      return rel;
    });
    return { total: relPct(plan.stat, plan.total, plan.base), picks };
  });

  const TABS = $derived<{ id: OptimiseTab; label: string; count: number | null }[]>([
    { id: "gear", label: m.opt_gear(), count: opt.result ? opt.result.proposals.length : null },
    { id: "skills", label: m.opt_skills(), count: opt.skillResult ? opt.skillResult.swaps.length : null },
    { id: "tree", label: m.opt_tree(), count: opt.plan ? opt.plan.picks.length : null },
  ]);

  const gearVerdictLabel = (v: string) =>
    v === "strong_upgrade"
      ? m.opt_decider_verdict_strong()
      : v === "sidegrade_tradeoff"
        ? m.opt_decider_verdict_tradeoff()
        : m.opt_decider_verdict_utility();

  const gearConcernLabel = (c: string) =>
    c === "lost_utility"
      ? m.opt_decider_concern_utility()
      : c === "lost_defences"
        ? m.opt_decider_concern_defences()
        : c === "attribute_or_cost"
          ? m.opt_decider_concern_cost()
          : "";

  const skillCaveatLabel = (c: string) =>
    c === "conditional"
      ? m.opt_decider_caveat_conditional()
      : c === "clunky"
        ? m.opt_decider_caveat_clunky()
        : c === "cost_or_downside"
          ? m.opt_decider_caveat_cost()
          : c === "loses_utility"
            ? m.opt_decider_caveat_utility()
            : "";

  function selectRareSlots() {
    opt.chosen = new Set(gearSlots.filter((e) => !e.empty && !e.unique).map((e) => e.slot));
  }

  function selectAllSlots() {
    opt.chosen = new Set(gearSlots.filter((e) => opt.replaceUniques || !e.unique).map((e) => e.slot));
  }

  function selectMainGroup() {
    const main = optimisableGroups.find((g) => g.isMainSkill) ?? optimisableGroups[0];
    opt.skillGroups = main ? new Set([main.index]) : new Set();
  }

  function selectAllGroups() {
    opt.skillGroups = new Set(optimisableGroups.map((g) => g.index));
  }
</script>

<div class={["page", { part: part !== null }]}>
  {#if !part}<p class="disclaimer"><strong>{m.opt_disclaimer_title()}</strong> {m.opt_disclaimer()}</p>{/if}
  {#if !part || part === "review"}
  <section class="col review scroll-hint" {@attach scrollHint} {@attach keepScroll(scrollKey("optimise:review"))}>
    <div class="head">
      <span class="title">{m.opt_review()}</span>
      {#if sanity}
        <span class="counts dim small">
          {#each [["high", sanity.high], ["medium", sanity.medium], ["low", sanity.low]] as const as [sev, count] (sev)}
            <span class="count"><span class="sev {sevClass[sev]}" aria-hidden="true"></span><span class="num">{count}</span> {sevLabel[sev]}</span>
          {/each}
        </span>
      {/if}
    </div>
    {#if !build.loaded}
      <div class="dim small pad">{m.opt_open_build()}</div>
    {:else if summary}
      <div class="facts">
        <div class="fact" title={m.opt_active_title()}><span class="k">{m.opt_active()}</span><span class="v num">{summary.activeSkills}</span></div>
        <div class="fact" title={m.opt_automatic_title()}><span class="k">{m.opt_automatic()}</span><span class="v num">{summary.persistentSkills + summary.triggerSkills + summary.metaSkills}</span></div>
        <div class="fact" title={m.opt_points_title({ level: summary.characterLevel })}><span class="k">{m.opt_points()}</span><span class="v num">{summary.passivePointsSpent}<span class="dim">{` / ${summary.pointsAvailableMin === summary.pointsAvailableMax ? summary.pointsAvailableMax : `${summary.pointsAvailableMin}–${summary.pointsAvailableMax}`}`}</span></span></div>
        {#if game.isPoe2}
          <div class="fact" title={m.opt_spirit_title()}><span class="k">{m.opt_spirit()}</span><span class="v num">{summary.spiritReserved}<span class="dim">{` / ${summary.spirit}`}</span></span></div>
          <div class="fact" title={m.opt_charms_title()}><span class="k">{m.opt_charms()}</span><span class="v num">{summary.charmsEquipped}<span class="dim">{` / ${summary.charmLimit}`}</span></span></div>
        {/if}
        <div class="fact" title={m.opt_resists_title()}><span class="k">{m.opt_resists()}</span><span class="v num"><span class={["fire", { bad: summary.fireResist < 75 }]}>{Math.round(summary.fireResist)}</span> / <span class={["cold", { bad: summary.coldResist < 75 }]}>{Math.round(summary.coldResist)}</span> / <span class={["lightning", { bad: summary.lightningResist < 75 }]}>{Math.round(summary.lightningResist)}</span> / <span class="chaos">{Math.round(summary.chaosResist)}</span></span></div>
      </div>
      <div class="findings">
        {#if sanity && data.findings.length === 0}
          <div class="dim small pad">{m.opt_no_findings()}</div>
        {/if}
        <OvHealth links={false} />
      </div>
    {/if}
  </section>
  {/if}

  {#if part !== "review"}
  <section class="col main">
    {#if !part}
    <div class="tabbar" role="tablist">
      {#each TABS as t (t.id)}
        <button class={["tab", { on: opt.activeTab === t.id }]} role="tab" aria-selected={opt.activeTab === t.id} onclick={() => (opt.activeTab = t.id)}>
          <span>{t.label}</span>
          {#if t.count !== null}<span class="tcount num">{t.count}</span>{/if}
        </button>
      {/each}
    </div>
    {/if}

    {#if tab === "gear"}
      <div class="pane scroll-hint" {@attach scrollHint} {@attach keepScroll(scrollKey("optimise:gear"))}>
        <div class="controls">
          <div class="ctl wrap">
            <span class="label">{m.opt_aim()}</span>
            <div class="seg" role="radiogroup">
              {#each [["balanced", m.opt_aim_balanced()], ["defence", m.opt_aim_defence()], ["damage", m.opt_aim_damage()]] as [id, label]}
                <button class={{ on: opt.preset === id }} onclick={() => opt.setPreset(id as "balanced" | "defence" | "damage")} disabled={opt.running}>{label}</button>
              {/each}
              {#if opt.preset === "custom"}
                <button class="on" disabled>{m.opt_aim_custom()}</button>
              {/if}
            </div>
            <div class="weights">
              <label class="wfield" title={m.opt_weight_dps_title()}><span class="dim hint">{m.opt_weight_dps()}</span><input class="input num wnum" type="number" min="0" max="5" step="0.1" value={opt.weightDps} oninput={(e) => opt.setWeight("dps", Number(e.currentTarget.value))} disabled={opt.running} /></label>
              <label class="wfield" title={m.opt_weight_pool_title()}><span class="dim hint">{m.opt_weight_pool()}</span><input class="input num wnum" type="number" min="0" max="5" step="0.1" value={opt.weightLife} oninput={(e) => opt.setWeight("life", Number(e.currentTarget.value))} disabled={opt.running} /></label>
              <label class="wfield" title={m.opt_weight_ehp_title()}><span class="dim hint">{m.opt_weight_ehp()}</span><input class="input num wnum" type="number" min="0" max="5" step="0.1" value={opt.weightEhp} oninput={(e) => opt.setWeight("ehp", Number(e.currentTarget.value))} disabled={opt.running} /></label>
            </div>
          </div>

          <div class="ctl wrap">
            <span class="label">{m.opt_dps_stat()}</span>
            <div class="seg" role="radiogroup">
              {#each [["CombinedDPS", m.opt_dps_combined()], ["FullDPS", m.opt_dps_full()], ["AverageDamage", m.opt_dps_avg_hit()], ["TotalDot", m.opt_dps_dot()]] as [id, label]}
                <button class={{ on: opt.dpsStat === id }} onclick={() => (opt.dpsStat = id as GearDpsStat)} disabled={opt.running}>{label}</button>
              {/each}
            </div>
          </div>

          <div class="ctl wrap">
            <span class="label">{m.opt_item_level()}</span>
            <input class="input num ilvl" type="number" min="1" max="100" bind:value={opt.itemLevel} oninput={() => (opt.itemLevelTouched = true)} disabled={opt.running} />
            <span class="sublabel dim">{m.opt_rolls()}</span>
            <div class="seg" role="radiogroup">
              {#each [[1, m.opt_roll_perfect()], [0.8, m.opt_roll_good()], [0.5, m.opt_roll_average()]] as [v, label]}
                <button class={{ on: opt.range === v }} onclick={() => (opt.range = v as number)} disabled={opt.running}>{label}</button>
              {/each}
            </div>
          </div>

          <div class="ctl wrap">
            <span class="label">{m.opt_targets()}</span>
            <label class="wfield"><span class="dim">{m.opt_ele_res()}</span><input class="input num wnum" type="number" min="0" max="90" bind:value={opt.resistTarget} disabled={opt.running} /><span class="dim">%</span></label>
            <label class="wfield"><span class="dim">{m.opt_chaos_res()}</span><input class="input num wnum" type="number" min="-60" max="90" bind:value={opt.chaosTarget} disabled={opt.running} /><span class="dim">%</span></label>
            <div class="seg" role="radiogroup">
              {#each [0, 35, 75] as c}
                <button class={{ on: opt.chaosTarget === c }} onclick={() => (opt.chaosTarget = c)} disabled={opt.running}>{c}%</button>
              {/each}
            </div>
            <label class="wfield">
              <span class="dim">{m.opt_defence_bias()}</span>
              <select class="input defsel" bind:value={opt.defenceProfile} disabled={opt.running}>
                {#each DEFENCE_OPTIONS as [id, label]}
                  <option value={id}>{label}</option>
                {/each}
              </select>
            </label>
          </div>

          <div class="ctl wrap checks">
            <span class="label">{m.opt_constraints()}</span>
            <label class="chk small"><input type="checkbox" bind:checked={opt.keepMoveSpeed} disabled={opt.running} /> {m.opt_keep_move_speed()}</label>
            <label class="chk small"><input type="checkbox" bind:checked={opt.protectEhp} disabled={opt.running} /> {m.opt_protect_ehp()}</label>
            {#if opt.protectEhp}
              <label class="wfield small"><input class="input num wnum" type="number" min="0" max="50" bind:value={opt.maxEhpDrop} disabled={opt.running} /><span class="dim">{m.opt_max_ehp_drop()}</span></label>
            {/if}
            <label class="chk small"><input type="checkbox" bind:checked={opt.keepAttributes} disabled={opt.running} /> {m.opt_keep_attributes()}</label>
            {#if game.isPoe2}
              <label class="chk small"><input type="checkbox" bind:checked={opt.keepSpirit} disabled={opt.running} /> {m.opt_keep_spirit()}</label>
            {:else}
              <label class="chk small"><input type="checkbox" bind:checked={opt.capSuppression} disabled={opt.running} /> {m.opt_cap_suppression()}</label>
            {/if}
            <label class="chk small"><input type="checkbox" bind:checked={opt.replaceUniques} disabled={opt.running} /> {m.opt_replace_uniques()}</label>
            <button class="linkbtn small" type="button" onclick={() => (opt.gearShowAdvanced = !opt.gearShowAdvanced)}>
              {opt.gearShowAdvanced ? "−" : "+"} {m.opt_more_filters()}
            </button>
          </div>

          {#if opt.gearShowAdvanced}
            <div class="ctl wrap">
              <span class="label">{m.opt_require_mods()}</span>
              <input class="input kw" type="text" placeholder={m.opt_require_mods_placeholder()} bind:value={opt.requireModsText} disabled={opt.running} />
              <span class="sublabel dim">{m.opt_block_mods()}</span>
              <input class="input kw" type="text" placeholder={m.opt_block_mods_placeholder()} bind:value={opt.blockModsText} disabled={opt.running} />
            </div>
          {/if}

          <div class="ctl slots">
            <div class="labelcol">
              <span class="label">{m.opt_slots()}</span>
              <div class="slotacts">
                <button class="linkbtn xs" type="button" onclick={selectRareSlots} disabled={opt.running}>{m.opt_slots_rares()}</button>
                <button class="linkbtn xs" type="button" onclick={selectAllSlots} disabled={opt.running}>{m.opt_slots_all()}</button>
                <button class="linkbtn xs" type="button" onclick={() => (opt.chosen = new Set())} disabled={opt.running}>{m.opt_slots_clear()}</button>
              </div>
            </div>
            <div class="chips">
              {#each gearSlots as e (e.slot)}
                <button
                  class={["chip", { on: opt.chosen.has(e.slot), muted: e.unique && !opt.replaceUniques }]}
                  disabled={opt.running}
                  title={e.name ?? m.opt_empty()}
                  onclick={() => opt.toggleSlot(e.slot)}
                >
                  {e.slot}{#if e.unique}<span class="dim">{` ${m.opt_unique()}`}</span>{:else if e.empty}<span class="dim">{` ${m.opt_empty()}`}</span>{/if}
                </button>
              {/each}
              {#if gearSlots.length === 0}<span class="dim small">{m.opt_no_gear()}</span>{/if}
            </div>
          </div>

          {#if opt.canUseDecider}
            <div class="ctl">
              <span class="label"></span>
              <label class="chk small">
                <input type="checkbox" bind:checked={opt.gearUseDecider} disabled={opt.running} />
                {m.opt_decider_opt_in()}
                {#if decider.current?.model}<span class="dim">({decider.current.model})</span>{/if}
              </label>
            </div>
          {/if}

          <div class="ctl run">
            {#if opt.running}
              <button class="btn sm" onclick={() => (opt.cancel = true)}>{m.common_stop()}</button>
              <span class="prog">
                <span class="bar"><span class="fill" style:width={opt.progress && opt.progress.total ? `${(100 * opt.progress.done) / opt.progress.total}%` : "0%"}></span></span>
                <span class="dim small">{opt.progress?.note ? optimiserNote(opt.progress.note) : m.opt_starting()}</span>
              </span>
            {:else}
              <button class="btn sm primary" onclick={() => opt.run(summary)} disabled={!build.loaded || opt.chosen.size === 0} title={m.opt_run_title()}>{m.opt_run({ count: opt.chosen.size })}</button>
            {/if}
          </div>
          {#if opt.gearStopped}<div class="dim small" role="status">{m.opt_run_stopped()}</div>{/if}
          {#if opt.error}<div class="err small">{opt.error}</div>{/if}
          {#if opt.gearReviewError}<div class="err small">{opt.gearReviewError}</div>{/if}
        </div>

        {#if opt.result}
          <div class="results">
            <div class="ghead">
              <span>{m.opt_result()}</span>
              <span class="dim">{m.opt_result_summary({ count: opt.result.proposals.length, seconds: Math.round(opt.result.ms / 100) / 10 })}</span>
              <span class="ghead-acts">
                {#if opt.canUseDecider && opt.result.proposals.length > 0}
                  <button class="btn sm ghost" onclick={() => opt.reviewGear(summary)} disabled={opt.gearReviewing}>
                    {opt.gearReviewing ? m.opt_decider_reviewing() : m.opt_decider_review_btn()}
                  </button>
                {/if}
                <button class="btn sm primary" onclick={opt.applyAll} disabled={build.busy > 0 || opt.result.proposals.every((p) => opt.applied.has(p.slot))}>{m.opt_apply_all()}</button>
              </span>
            </div>
            <table class="before">
              <thead><tr><th></th><th class="num">{m.opt_col_now()}</th><th class="num">{m.opt_col_proposed()}</th><th class="num">{m.opt_col_change()}</th><th class="num">%</th></tr></thead>
              <tbody>
                {#each HEADLINE as h}
                  {#if (opt.result.before[h.key] ?? 0) !== 0 || (opt.result.after[h.key] ?? 0) !== 0}
                    <tr>
                      <td>{h.label}</td>
                      <td class="num">{fmt(opt.result.before[h.key], h.pct)}</td>
                      <td class="num">{fmt(opt.result.after[h.key], h.pct)}</td>
                      <td class="num {deltaClass(opt.result.delta[h.key])}">{fmtDelta(opt.result.delta[h.key], h.pct)}</td>
                      <td class="num {deltaClass(opt.result.delta[h.key])}">{relPct(h.key, opt.result.delta[h.key], opt.result.before[h.key])}</td>
                    </tr>
                  {/if}
                {/each}
              </tbody>
            </table>
            {#each opt.result.proposals as p (p.slot)}
              {const rev = $derived(opt.gearReviews.get(p.slot))}
              <div class={["prop", { done: opt.applied.has(p.slot) }]}>
                <div class="phead">
                  <span class="pslot">{p.slot}</span>
                  <span class="pbase">{p.base}</span>
                  {#if p.replaces}<span class="dim small">{m.opt_replaces({ item: stripPobText(p.replaces) })}</span>{/if}
                  <span class="pacts">
                    <button class="btn sm ghost" onclick={() => (buyFor = p)} title={m.opt_trade_title()}>{m.opt_trade()}</button>
                    <button class="btn sm" onclick={() => opt.apply(p)} disabled={build.busy > 0 || opt.applied.has(p.slot)}>{opt.applied.has(p.slot) ? m.opt_applied() : m.opt_apply()}</button>
                  </span>
                </div>
                {#if rev}
                  <div class="mrev">
                    <span class={["mbadge", { ok: rev.verdict === "strong_upgrade", warn: rev.verdict !== "strong_upgrade" }]}>
                      {gearVerdictLabel(rev.verdict)}
                      {#if rev.confidence > 0}<span class="num">({Math.round(rev.confidence * 100)}%)</span>{/if}
                    </span>
                    {#if rev.concern !== "none"}
                      <span class="dim small">{gearConcernLabel(rev.concern)}</span>
                    {/if}
                  </div>
                {/if}
                <div class="mods">
                  {#each p.mods as mod}<div>{mod}</div>{/each}
                </div>
                <div class="lookfor"><span class="dim">{m.opt_look_for()}</span> {p.lookFor.join(", ")}{#if p.implicit}<span class="dim">{`, ${m.opt_implicit()}`}</span> {plainImplicit(p.implicit)}{/if}</div>
                {#if p.carried.length}<div class="lookfor"><span class="dim">{m.opt_carried()}</span> {p.carried.join(", ")}</div>{/if}
                <div class="deltas">
                  {#each DELTA_KEYS as d}
                    {#if p.delta[d.key] !== undefined && Math.abs(p.delta[d.key]) >= 0.5}
                      {const rel = $derived(relPct(d.key, p.delta[d.key], proposalBase(p, d.key)))}
                      <span class="dchip {deltaClass(p.delta[d.key])}"><span class="num">{fmtDelta(p.delta[d.key], d.pct)}</span> {d.label}{#if rel}<span class="num rel">({rel})</span>{/if}</span>
                    {/if}
                  {/each}
                  {#if p.requirements.str || p.requirements.dex || p.requirements.int}
                    <span class="dim small">{m.opt_needs()} <span class="num">{[p.requirements.str && m.opt_req_str({ value: p.requirements.str }), p.requirements.dex && m.opt_req_dex({ value: p.requirements.dex }), p.requirements.int && m.opt_req_int({ value: p.requirements.int })].filter(Boolean).join(", ")}</span></span>
                  {/if}
                </div>
              </div>
            {/each}
            {#if opt.result.unmatchedMods.length}
              <div class="warn small pad">{m.opt_unmatched_mods({ mods: opt.result.unmatchedMods.join(", ") })}</div>
            {/if}
            {#each opt.result.skipped as s}
              <div class="dim small pad">{slotLabel(s.slot)}: {optimiserReason(s.reason)}</div>
            {/each}
          </div>
        {/if}
      </div>
    {:else if tab === "skills"}
      <div class="pane scroll-hint" {@attach scrollHint} {@attach keepScroll(scrollKey("optimise:skills"))}>
        <div class="controls">
          <div class="ctl slots">
            <div class="labelcol">
              <span class="label">{m.opt_skill_groups()}</span>
              <div class="slotacts">
                <button class="linkbtn xs" type="button" onclick={selectMainGroup} disabled={opt.skillRunning}>{m.opt_skill_main()}</button>
                <button class="linkbtn xs" type="button" onclick={selectAllGroups} disabled={opt.skillRunning}>{m.opt_skill_all()}</button>
              </div>
            </div>
            <div class="chips">
              {#each optimisableGroups as g (g.index)}
                <button class={["chip", { on: opt.skillGroups.has(g.index) }]} disabled={opt.skillRunning} onclick={() => opt.toggleSkillGroup(g.index)}>
                  {stripPobText(g.displayLabel || g.label || g.skills[0]?.name || `#${g.index}`)}{#if g.isMainSkill}<span class="dim">{` ${m.opt_skill_main().toLowerCase()}`}</span>{/if}
                </button>
              {/each}
              {#if optimisableGroups.length === 0}<span class="dim small">{m.opt_skill_no_groups()}</span>{/if}
            </div>
          </div>

          {#if optimisableGroups.some((g) => opt.skillGroups.has(g.index))}
            <div class="ctl slots">
              <span class="label">{m.opt_skill_locks()}</span>
              <div class="lockrows">
                {#each optimisableGroups.filter((g) => opt.skillGroups.has(g.index)) as g (g.index)}
                  <div class="lockrow">
                    {#if opt.skillGroups.size > 1}
                      <span class="dim xs lockgroup">{gameLocale.gem(stripPobText(g.displayLabel || g.skills[0]?.name || `#${g.index}`))}</span>
                    {/if}
                    <div class="chips">
                      {#each g.gems.filter((gem) => gem.support && gem.enabled && !gem.granted) as gem (gem.index)}
                        {const locked = $derived(opt.skillLocked.has(`${g.index}:${gem.index}`))}
                        <button
                          class={["chip", { locked }]}
                          disabled={opt.skillRunning}
                          title={gem.errMsg ? gemErrorText(gem.errMsg) : m.opt_skill_locks_hint()}
                          onclick={() => opt.toggleSkillLock(g.index, gem.index)}
                        >
                          {#if gem.errMsg}<span class="sev warn inline-sev" aria-hidden="true"></span>{/if}
                          {gameLocale.gem(stripPobText(gem.name || gem.nameSpec || "?"))}
                          {#if locked}<span class="dim">{` ${m.opt_skill_locked()}`}</span>{/if}
                        </button>
                      {/each}
                    </div>
                  </div>
                {/each}
                <span class="dim xs">{m.opt_skill_locks_hint()}</span>
              </div>
            </div>
          {/if}

          <div class="ctl wrap">
            <span class="label">{m.opt_skill_target()}</span>
            <div class="seg" role="radiogroup">
              {#each SKILL_TARGETS as [id, label]}
                <button class={{ on: opt.skillMetric === id }} onclick={() => (opt.skillMetric = id)} disabled={opt.skillRunning}>{label}</button>
              {/each}
            </div>
          </div>

          <div class="ctl wrap">
            <span class="label">{m.opt_skill_pool()}</span>
            <div class="seg" role="radiogroup">
              {#each SKILL_POOLS as [id, label]}
                <button class={{ on: opt.skillSupportTypes === id }} onclick={() => (opt.skillSupportTypes = id)} disabled={opt.skillRunning}>{label}</button>
              {/each}
            </div>
            {#if game.isPoe1}
              <label class="chk small"><input type="checkbox" bind:checked={opt.skillIncludeLegacy} disabled={opt.skillRunning} /> {m.opt_skill_legacy()}</label>
            {/if}
            <span class="sublabel dim">{m.opt_skill_levels()}</span>
            <div class="seg" role="radiogroup">
              {#each [["match", m.opt_skill_level_match()], ["default", m.opt_skill_level_default()], ["max", m.opt_skill_level_max()]] as [id, label]}
                <button class={{ on: opt.skillLevelMode === id }} onclick={() => (opt.skillLevelMode = id as SkillOptLevelMode)} disabled={opt.skillRunning}>{label}</button>
              {/each}
            </div>
          </div>

          <div class="ctl wrap">
            <span class="label">{m.opt_skill_limits()}</span>
            <label class="wfield"><span class="dim">{m.opt_skill_min_gain()}</span><input class="input num wnum" type="number" min="0" max="50" step="0.5" bind:value={opt.skillMinGainPct} disabled={opt.skillRunning} /><span class="dim">%</span></label>
            <span class="sublabel dim">{m.opt_skill_max_cost()}</span>
            <div class="seg" role="radiogroup">
              {#each [[null, m.opt_skill_cost_any()], [0, "0%"], [25, "+25%"], [50, "+50%"]] as [val, label]}
                <button class={{ on: opt.skillMaxCostPct === val }} onclick={() => (opt.skillMaxCostPct = val as number | null)} disabled={opt.skillRunning}>{label}</button>
              {/each}
            </div>
          </div>

          <div class="ctl wrap checks">
            <span class="label">{m.opt_constraints()}</span>
            <label class="chk small"><input type="checkbox" bind:checked={opt.skillKeepSustainable} disabled={opt.skillRunning} /> {m.opt_skill_sustainable()}</label>
            <label class="chk small"><input type="checkbox" bind:checked={opt.skillRespectAttributes} disabled={opt.skillRunning} /> {m.opt_keep_attributes()}</label>
            <label class="chk small"><input type="checkbox" bind:checked={opt.skillTwoPass} disabled={opt.skillRunning} /> {m.opt_skill_two_pass()}</label>
          </div>

          {#if opt.canUseDecider}
            <div class="ctl">
              <span class="label"></span>
              <label class="chk small">
                <input type="checkbox" bind:checked={opt.skillUseDecider} disabled={opt.skillRunning} />
                {m.opt_decider_opt_in()}
                {#if decider.current?.model}<span class="dim">({decider.current.model})</span>{/if}
              </label>
            </div>
          {/if}

          <div class="ctl run">
            {#if opt.skillRunning}
              <button class="btn sm" onclick={() => (opt.skillCancel = true)}>{m.common_stop()}</button>
              <span class="prog">
                <span class="bar"><span class="fill" style:width={opt.skillProgress && opt.skillProgress.total ? `${(100 * opt.skillProgress.done) / opt.skillProgress.total}%` : "0%"}></span></span>
                <span class="dim small">{opt.skillProgress?.note ? optimiserNote(opt.skillProgress.note) : m.opt_starting()}</span>
              </span>
            {:else}
              <button class="btn sm primary" onclick={() => opt.runSkills(summary)} disabled={!build.loaded || opt.skillGroups.size === 0}>
                {m.opt_skill_run({ count: opt.skillGroups.size })}
              </button>
            {/if}
          </div>
          {#if opt.skillStopped}<div class="dim small" role="status">{m.opt_run_stopped()}</div>{/if}
          {#if opt.skillError}<div class="err small">{opt.skillError}</div>{/if}
          {#if opt.skillReviewError}<div class="err small">{opt.skillReviewError}</div>{/if}
        </div>

        {#if opt.skillResult}
          <div class="results">
            <div class="ghead">
              <span>{m.opt_result()}</span>
              <span class="dim">{m.opt_skill_result_summary({ count: opt.skillResult.swaps.length, seconds: Math.round(opt.skillResult.ms / 100) / 10 })}</span>
              <span class="ghead-acts">
                {#if opt.canUseDecider && opt.skillResult.swaps.length > 0}
                  <button class="btn sm ghost" onclick={() => opt.reviewSkills(summary)} disabled={opt.skillReviewing}>
                    {opt.skillReviewing ? m.opt_decider_reviewing() : m.opt_decider_review_btn()}
                  </button>
                {/if}
                {#if opt.skillResult.swaps.length > 0}
                  <button
                    class="btn sm primary"
                    onclick={opt.applyAllSkillSwaps}
                    disabled={build.busy > 0 || opt.skillResult.swaps.every((s) => opt.skillApplied.has(s.id))}
                  >
                    {m.opt_apply_all()}
                  </button>
                {/if}
              </span>
            </div>

            {#each opt.skillResult.groups as grp (grp.groupIndex)}
              <div class="sgroup">
                <div class="shead">
                  <span class="pslot">{gameLocale.gem(stripPobText(grp.label))}</span>
                  <span class="dim small num">
                    {formatNumber(Math.round(grp.before.metric))} -> {formatNumber(Math.round(grp.after.metric))}
                  </span>
                  {#if Math.abs(grp.metricPct) >= 0.05}
                    <span class={["small num", { up: grp.metricPct > 0, down: grp.metricPct < 0 }]}>{fmtPct(grp.metricPct)}</span>
                  {/if}
                </div>
                {#if grp.swaps.length === 0}
                  <div class="dim small pad">{m.opt_skill_optimal()}</div>
                {/if}
                {#each grp.swaps as swap (swap.id)}
                  {const picked = $derived(opt.selectedCandidate(swap))}
                  {const rev = $derived(opt.skillReviews.get(swap.id))}
                  <div class={["prop", { done: opt.skillApplied.has(swap.id) }]}>
                    <div class="phead">
                      <span class="sfrom">{gameLocale.gem(stripPobText(swap.fromName))}</span>
                      <span class="dim">-></span>
                      <span class="pslot">{gameLocale.gem(stripPobText(picked.name))}</span>
                      <span class="dim small num">{picked.level}/{picked.quality}</span>
                      {#if picked.special}
                        <span class="tag">{game.isPoe2 ? m.opt_skill_pool_lineage() : m.opt_skill_pool_exceptional()}</span>
                      {/if}
                      {#if swap.fromUnsupported}
                        <span class="tag warn" title={unsupportedText(swap.fromUnsupported)}>{m.opt_skill_unsupported()}</span>
                      {/if}
                      {#if swap.fromRole}
                        <span class="tag warn" title={utilitySupportText(swap.utilityWarning ?? swap.fromRole)}>{utilitySupportText(swap.fromRole)}</span>
                      {/if}
                      <span class="pacts">
                        <button class="btn sm" onclick={() => opt.applySkillSwap(swap)} disabled={build.busy > 0 || opt.skillApplied.has(swap.id)}>
                          {opt.skillApplied.has(swap.id) ? m.opt_applied() : m.opt_apply()}
                        </button>
                      </span>
                    </div>

                    {#if picked.description}
                      <div class="dim xs sdesc">{picked.description}</div>
                    {/if}

                    <div class="deltas">
                      <span class="dchip {deltaClass(picked.metricDelta)}"><span class="num">{fmtPct(picked.metricPct)}</span> ({fmtDelta(picked.metricDelta)})</span>
                      {#if Math.abs(picked.ehpDelta) >= 1}
                        <span class="dchip {deltaClass(picked.ehpDelta)}"><span class="num">{fmtDelta(picked.ehpDelta)}</span> {m.opt_delta_ehp()}</span>
                      {/if}
                      {#if Math.abs(picked.manaCostDelta) >= 0.5}
                        <span class="dchip {picked.manaCostDelta > 0 ? 'down' : 'up'}"><span class="num">{fmtDelta(picked.manaCostDelta)}</span> {m.opt_skill_mana()}</span>
                      {/if}
                      {#if Math.abs(picked.lifeCostDelta) >= 0.5}
                        <span class="dchip {picked.lifeCostDelta > 0 ? 'down' : 'up'}"><span class="num">{fmtDelta(picked.lifeCostDelta)}</span> {m.opt_skill_life_cost()}</span>
                      {/if}
                      {#if Math.abs(picked.spiritReservedDelta) >= 0.5}
                        <span class="dchip {picked.spiritReservedDelta > 0 ? 'down' : 'up'}"><span class="num">{fmtDelta(picked.spiritReservedDelta)}</span> {m.opt_skill_spirit_res()}</span>
                      {/if}
                    </div>

                    {#if swap.alternatives.length > 1}
                      <div class="alts">
                        {#each swap.alternatives as alt (alt.gemId)}
                          <button
                            class={["chip", { on: picked.gemId === alt.gemId }]}
                            disabled={opt.skillApplied.has(swap.id)}
                            title={alt.description || gameLocale.gem(alt.name)}
                            onclick={() => opt.selectSkillCandidate(swap.id, alt.gemId)}
                          >
                            {gameLocale.gem(stripPobText(alt.name))} <span class="num up">{fmtPct(alt.metricPct)}</span>
                          </button>
                        {/each}
                      </div>
                    {/if}

                    {#if rev}
                      <div class="mrev">
                        {#if rev.recommendedGemId === picked.gemId}
                          <span class="mbadge ok">
                            {m.opt_decider_agrees()}
                            {#if rev.confidence > 0}<span class="num">({Math.round(rev.confidence * 100)}%)</span>{/if}
                          </span>
                        {:else if rev.recommendedGemId === "keep_current"}
                          <span class="mbadge warn">
                            {m.opt_decider_keep({ name: gameLocale.gem(rev.recommendedName) })}
                            {#if rev.confidence > 0}<span class="num">({Math.round(rev.confidence * 100)}%)</span>{/if}
                          </span>
                        {:else}
                          <span class="mbadge warn">
                            {m.opt_decider_prefers({ name: gameLocale.gem(rev.recommendedName) })}
                            {#if rev.confidence > 0}<span class="num">({Math.round(rev.confidence * 100)}%)</span>{/if}
                          </span>
                          {#if !opt.skillApplied.has(swap.id)}
                            <button class="linkbtn xs" type="button" onclick={() => opt.selectSkillCandidate(swap.id, rev.recommendedGemId)}>
                              {m.opt_decider_use_pick()}
                            </button>
                          {/if}
                        {/if}
                        {#if rev.caveat !== "none"}
                          <span class="dim small">{skillCaveatLabel(rev.caveat)}</span>
                        {/if}
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/each}

            {#each opt.skillResult.skipped as s}
              <div class="dim small pad">{groupLabel(stripPobText(s.label))}: {optimiserReason(s.reason)}</div>
            {/each}
          </div>
        {/if}
      </div>
    {:else}
      <div class="pane scroll-hint" {@attach scrollHint} {@attach keepScroll(scrollKey("optimise:tree"))}>
        <div class="controls">
          <div class="ctl wrap">
            <span class="label">{m.opt_tree_stat()}</span>
            <div class="seg" role="radiogroup">
              {#each TREE_STATS as [id, label]}
                <button
                  class={{ on: opt.treeStat === id }}
                  onclick={() => {
                    opt.treeStatChosen = true;
                    opt.treeStat = id;
                  }}
                  disabled={opt.treeRunning || opt.planRunning}>{label}</button
                >
              {/each}
            </div>
          </div>
          <div class="ctl run">
            <button class="btn sm primary" onclick={opt.scanTree} disabled={opt.treeRunning || opt.planRunning || !build.loaded}>{opt.treeRunning ? m.opt_scanning() : m.opt_scan()}</button>
            <label class="chk small"><input type="checkbox" bind:checked={opt.notablesOnly} disabled={opt.treeRunning} /> {m.opt_notables_only()}</label>
            {#if summary}
              <span class="dim small">{m.opt_points_unspent({ count: Math.max(0, summary.pointsAvailableMax - summary.passivePointsSpent) })}</span>
            {/if}
          </div>
          <div class="ctl run">
            <span class="label">{m.opt_plan()}</span>
            <input
              class="input sm num budget"
              type="number"
              min="1"
              max="120"
              placeholder={String(unspent || 10)}
              bind:value={opt.planBudget}
              disabled={opt.planRunning}
              title={m.opt_plan_budget_title()}
            />
            <span class="dim small">{m.opt_plan_points()}</span>
            <button class="btn sm" onclick={() => opt.planTree(unspent)} disabled={opt.planRunning || opt.treeRunning || !build.loaded}>{opt.planRunning ? m.opt_planning() : m.opt_plan()}</button>
          </div>
          {#if opt.treeError}<div class="err small">{opt.treeError}</div>{/if}
          {#if opt.planError}<div class="err small">{opt.planError}</div>{/if}
        </div>
        {#if opt.plan}
          <div class="results">
            <div class="ghead">
              <span>{m.opt_plan_header()} <span class="num">{opt.plan.spent}</span> {m.opt_plan_points_label()} <span class="num up">+{fmtGain(opt.plan.total)}</span> {opt.plan.label}{#if planPct?.total}<span class="num up rel">({planPct.total})</span>{/if}</span>
              <span class="dim">{Math.round(opt.plan.ms / 100) / 10}s</span>
              {#if opt.planStale}<span class="warn">{m.opt_plan_stale()}</span>{/if}
              <button class="btn sm primary" onclick={opt.applyPlan} disabled={build.busy > 0 || opt.planStale || opt.plan.picks.length === 0}>{m.opt_allocate_all()}</button>
            </div>
            {#if opt.plan.picks.length === 0}
              <div class="dim small pad">{m.opt_plan_none({ budget: opt.plan.budget, stat: opt.plan.label })}</div>
            {/if}
            {#each opt.plan.picks as p, i (p.id)}
              <div class="node">
                <span class="nname" title={gameLocale.passive(p.name)}><span class="dim num">{i + 1}</span> {gameLocale.passive(p.name)}</span>
                <span class="ntype dim small">{p.type}</span>
                <span class="ngain num up">+{fmtGain(p.gain)}</span>
                <span class="npct num up">{planPct?.picks[i] ?? ""}</span>
                <span class="nnote dim small"><span class="num">{p.cost}</span> {p.cost === 1 ? m.opt_point_one() : m.opt_point_many()}</span>
                <span></span>
              </div>
            {/each}
          </div>
        {/if}
        {#if opt.treeRows}
          <div class="results">
            <div class="ghead"><span>{m.opt_best_to_add({ stat: opt.treeRows.stat })}</span><span class="dim">{Math.round(opt.treeRows.ms / 100) / 10}s</span>{#if opt.treeStale}<span class="warn">{m.opt_scan_stale()}</span>{/if}</div>
            {#each opt.treeRows.best as r (r.id)}
              <div class="node">
                <span class="nname" title={gameLocale.passive(r.name)}>{gameLocale.passive(r.name)}</span>
                <span class="ntype dim small">{r.type}</span>
                <span class="ngain num up">+{fmtGain(r.pathPower)}</span>
                <span class="npct num up">{relPct(opt.treeRows.key, r.pathPower, opt.treeRows.base)}</span>
                <span class="nnote dim small">{m.opt_per_point()} <span class="num">{r.pathDist}</span> {m.opt_to_reach()}</span>
                <button class="btn sm" onclick={() => opt.allocate(r.id)} disabled={build.busy > 0}>{m.opt_allocate()}</button>
              </div>
            {/each}
            <div class="ghead"><span>{m.opt_weakest()}</span></div>
            {#each opt.treeRows.weakest as r (r.id)}
              <div class="node">
                <span class="nname" title={gameLocale.passive(r.name)}>{gameLocale.passive(r.name)}</span>
                <span class="ntype dim small">{r.type}</span>
                <span class={["ngain num", { down: r.power < 0 }]}>{r.power < 0 ? fmtGain(r.power) : "0"}</span>
                <span class="npct num down">{r.power < 0 ? relPct(opt.treeRows.key, r.power, opt.treeRows.base) : ""}</span>
                <span class="nnote dim small">{m.opt_if_removed()} <span class="num">{r.pathDist}</span> {m.opt_depend_on_it()}</span>
                <button class="btn sm ghost" onclick={() => opt.remove(r.id)} disabled={build.busy > 0}>{m.common_remove()}</button>
              </div>
            {/each}
          </div>
        {/if}

        {#if game.isPoe1}
          <div class="head tree">
            <span class="title">{m.opt_cluster()}</span>
          </div>
          <div class="controls">
            <div class="ctl run">
              <button class="btn sm primary" onclick={opt.findClusters} disabled={opt.clusterRunning || opt.running || !build.loaded} title={m.opt_cluster_run_title()}>{opt.clusterRunning ? m.opt_cluster_running() : m.opt_cluster_run()}</button>
              <span class="dim small">{m.opt_cluster_hint()}</span>
            </div>
            {#if opt.clusterError}<div class="err small">{opt.clusterError}</div>{/if}
          </div>
          {#if opt.clusters}
            <div class="results">
              <div class="ghead">
                <span>{m.opt_result()}</span>
                <span class="dim">{m.opt_cluster_result({ count: opt.clusters.suggestions.length, seconds: Math.round(opt.clusters.ms / 100) / 10 })}</span>
                {#if opt.clusterStale}<span class="warn">{m.opt_cluster_stale()}</span>{/if}
              </div>
              {#if opt.clusters.suggestions.length === 0}
                <div class="dim small pad">{opt.clusters.sockets.length === 0 ? m.opt_cluster_no_sockets() : m.opt_cluster_none()}</div>
              {/if}
              {#each opt.clusters.suggestions as s, i (i)}
                <div class="prop">
                  <div class="phead">
                    <span class="pslot">{s.base}</span>
                    <span class="pbase">{s.enchant}</span>
                    <span class="dim small">{s.slot}, <span class="num">{s.points}</span> {s.points === 1 ? m.opt_point_one() : m.opt_point_many()}{s.socketAllocated ? "" : ` ${m.opt_cluster_path()}`}</span>
                    <button class="btn sm" onclick={() => opt.applyCluster(s)} disabled={build.busy > 0 || opt.clusterStale}>{m.opt_apply()}</button>
                  </div>
                  <div class="mods">
                    {#each s.enchantText as line}<div class="dim">{line}</div>{/each}
                    {#each s.notables as n}<div>{n}</div>{/each}
                  </div>
                  {#if s.alsoEnchants.length}<div class="lookfor"><span class="dim">{m.opt_cluster_also()}</span> {s.alsoEnchants.join(", ")}</div>{/if}
                  <div class="deltas">
                    {#each DELTA_KEYS as d}
                      {#if s.delta[d.key] !== undefined && Math.abs(s.delta[d.key]) >= 0.5}
                        {const rel = $derived(relPct(d.key, s.delta[d.key], opt.clusters.before?.[d.key]))}
                        <span class="dchip {deltaClass(s.delta[d.key])}"><span class="num">{fmtDelta(s.delta[d.key], d.pct)}</span> {d.label}{#if rel}<span class="num rel">({rel})</span>{/if}</span>
                      {/if}
                    {/each}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        {/if}
      </div>
    {/if}
  </section>
  {/if}
</div>

{#if buyFor}
  {const w = $derived(opt.result?.weights)}
  <BuySimilarDialog
    target={{ raw: buyFor.raw, slot: buyFor.slot }}
    weights={w
      ? [
          { stat: activeDpsKey === "CombinedDPS" ? "FullDPS" : activeDpsKey, weightMult: w.dps, label: m.opt_stat_dps() },
          { stat: "Life", weightMult: w.life, label: m.opt_stat_life() },
          { stat: "TotalEHP", weightMult: w.ehp, label: m.opt_stat_ehp() },
        ].filter((x) => x.weightMult > 0)
      : null}
    onclose={() => (buyFor = null)}
  />
{/if}

<style>
  .page {
    flex: 1;
    display: grid;
    grid-template-columns: minmax(320px, 400px) minmax(440px, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
    min-height: 0;
  }
  .page.part {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }
  .part .col.review {
    border-right: 0;
  }
  .disclaimer {
    grid-column: 1 / -1;
    margin: 0;
    padding: 7px 14px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    line-height: 1.45;
    color: var(--fg-2);
  }
  .disclaimer strong {
    color: var(--fg-1);
    font-weight: 600;
    margin-right: 4px;
  }
  .col {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .col.review {
    overflow-y: auto;
    border-right: 1px solid var(--line-0);
  }
  .col.main {
    overflow: hidden;
  }
  .tabbar {
    display: flex;
    align-items: stretch;
    gap: 3px;
    padding: 5px 12px;
    border-bottom: 1px solid var(--line-0);
    flex: 0 0 auto;
  }
  .tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 11px;
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-radius: 6px;
    transition: background-color 120ms ease, color 120ms ease;
  }
  .tab:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .tab.on {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .tab.on::after {
    content: "";
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    bottom: -5px;
    width: 16px;
    height: 2px;
    border-radius: 999px;
    background: var(--focus);
  }
  .tcount {
    padding: 0 5px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: var(--bg-3);
    border-radius: var(--r-2);
  }
  .pane {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 12px 14px 8px;
    border-bottom: 1px solid var(--line-0);
  }
  .title {
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .pad {
    padding: 8px 14px;
  }
  .facts {
    display: grid;
    grid-template-columns: 1fr;
    padding: 6px 0;
    border-bottom: 1px solid var(--line-0);
  }
  .fact {
    display: grid;
    grid-template-columns: 74px auto;
    align-items: baseline;
    gap: 10px;
    padding: 4px 14px;
    font-size: var(--fs-sm);
  }
  .fact .k {
    color: var(--fg-2);
  }
  .fact .v {
    font-size: var(--fs-md);
  }
  .fact .fire {
    color: var(--c-fire);
  }
  .fact .cold {
    color: var(--c-cold);
  }
  .fact .lightning {
    color: var(--c-lightning);
  }
  .fact .chaos {
    color: var(--c-chaos);
  }
  .fact .bad {
    color: var(--bad);
  }
  .bad {
    color: var(--bad);
  }
  .findings {
    display: flex;
    flex-direction: column;
  }
  .sev {
    flex: 0 0 auto;
    width: 6px;
    height: 6px;
    margin-top: 6px;
    border-radius: 50%;
    background: var(--fg-3);
  }
  .sev.bad {
    border-radius: 1px;
    rotate: 45deg;
    background: var(--bad);
  }
  .sev.warn {
    background: var(--warn);
  }
  .sev.low {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--fg-3);
  }
  .inline-sev {
    display: inline-block;
    margin: 0 4px 1px 0;
  }
  .counts {
    display: inline-flex;
    gap: 12px;
  }
  .count {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .count .sev {
    margin-top: 0;
  }
  .controls {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .ctl {
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: var(--fs-sm);
  }
  .ctl.wrap {
    flex-wrap: wrap;
    row-gap: 6px;
  }
  .ctl .label {
    width: 78px;
    flex: 0 0 auto;
    color: var(--fg-2);
  }
  .sublabel {
    margin-left: 6px;
    font-size: var(--fs-xs);
  }
  .labelcol {
    display: flex;
    flex-direction: column;
    gap: 4px;
    width: 78px;
    flex: 0 0 auto;
  }
  .slotacts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .linkbtn {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--fg-2);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: pointer;
  }
  .linkbtn:hover {
    color: var(--fg-0);
  }
  .xs {
    font-size: var(--fs-xs);
  }
  .ctl.slots {
    align-items: flex-start;
  }
  .weights {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .wfield {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: var(--fs-xs);
  }
  .hint {
    cursor: help;
    text-decoration: underline dotted var(--line-2);
    text-underline-offset: 2px;
  }
  .wnum {
    width: 48px;
    padding: 2px 5px;
    font-size: var(--fs-xs);
  }
  .defsel {
    padding: 2px 6px;
    font-size: var(--fs-xs);
  }
  .kw {
    width: 170px;
    padding: 3px 7px;
    font-size: var(--fs-xs);
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .seg button {
    padding: 3px 9px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--line-1);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button.on {
    color: var(--fg-0);
    background: var(--bg-3);
  }
  .ilvl,
  .budget {
    width: 60px;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .chip {
    padding: 2px 8px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .chip.on {
    color: var(--fg-0);
    border-color: var(--line-2);
    background: var(--bg-3);
  }
  .chip.locked {
    color: var(--fg-0);
    border-color: var(--warn);
    background: var(--bg-2);
  }
  .chip.muted {
    opacity: 0.55;
  }
  .lockrows {
    display: flex;
    flex-direction: column;
    gap: 5px;
    flex: 1;
  }
  .lockrow {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .lockgroup {
    min-width: 96px;
  }
  .run {
    margin-top: 2px;
  }
  .prog {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: 1;
  }
  .bar {
    width: 160px;
    height: 3px;
    background: var(--bg-3);
    border-radius: 2px;
    overflow: hidden;
  }
  .fill {
    display: block;
    height: 100%;
    background: var(--fg-1);
    transition: width 0.15s;
  }
  .err {
    color: var(--bad);
  }
  .results {
    display: flex;
    flex-direction: column;
  }
  .ghead {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px 6px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  .ghead-acts {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: auto;
  }
  .ghead > .btn {
    margin-left: auto;
  }
  table.before {
    margin: 0 14px 6px;
    border-collapse: collapse;
    font-size: var(--fs-sm);
    width: calc(100% - 28px);
    max-width: 520px;
  }
  table.before th,
  table.before td {
    padding: 3px 8px 3px 0;
    text-align: left;
    border-bottom: 1px solid var(--line-0);
  }
  table.before th {
    font-weight: 500;
    color: var(--fg-3);
  }
  .num {
    text-align: right !important;
  }
  .up {
    color: var(--ok);
  }
  .down {
    color: var(--bad);
  }
  .sgroup {
    margin-bottom: 6px;
  }
  .shead {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 6px 14px 2px;
    font-size: var(--fs-sm);
  }
  .prop {
    margin: 6px 14px;
    padding: 8px 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    font-size: var(--fs-sm);
  }
  .prop.done {
    opacity: 0.6;
  }
  .phead {
    display: flex;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 6px 8px;
  }
  .phead .btn {
    margin-left: auto;
  }
  .pacts {
    display: flex;
    gap: 6px;
    margin-left: auto;
  }
  .phead .pacts .btn {
    margin-left: 0;
  }
  .pslot {
    font-weight: 600;
  }
  .sfrom {
    color: var(--fg-2);
  }
  .pbase {
    color: var(--fg-2);
  }
  .tag {
    padding: 1px 6px;
    font-size: var(--fs-xs);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    color: var(--fg-2);
  }
  .tag.warn {
    border-color: var(--warn);
    color: var(--warn);
  }
  .sdesc {
    margin: 4px 0 6px;
    line-height: 1.4;
  }
  .alts {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-top: 6px;
  }
  .mrev {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 6px;
    padding-top: 6px;
    border-top: 1px solid var(--line-0);
  }
  .mbadge {
    padding: 1px 6px;
    font-size: var(--fs-xs);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .mbadge.ok {
    border-color: var(--ok);
    color: var(--ok);
  }
  .mbadge.warn {
    border-color: var(--warn);
    color: var(--warn);
  }
  .mods {
    margin: 6px 0;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    line-height: 1.5;
  }
  .lookfor {
    margin: 0 0 6px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    line-height: 1.5;
  }
  .deltas {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .dchip .num {
    color: var(--fg-1);
  }
  .dchip.up .num {
    color: var(--ok);
  }
  .dchip.down .num {
    color: var(--bad);
  }
  .head.tree {
    border-top: 1px solid var(--line-0);
    margin-top: 8px;
  }
  .node {
    display: grid;
    grid-template-columns: minmax(120px, 1fr) 56px 64px 52px minmax(150px, auto) auto;
    align-items: baseline;
    gap: 10px;
    padding: 5px 14px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .nname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ngain,
  .npct {
    text-align: right;
  }
  .rel {
    margin-left: 4px;
  }
  .nnote {
    white-space: nowrap;
  }
  .chk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-2);
  }
  .warn {
    color: var(--warn);
    text-transform: none;
    letter-spacing: 0;
    font-weight: 400;
  }
</style>
