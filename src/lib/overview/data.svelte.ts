import { untrack } from "svelte";
import {
  engine,
  type BuildSummary,
  type ItemInfo,
  type OverviewColumnId,
  type OverviewColumns,
  type OverviewStatEntry,
  type SanityCheck,
  type SanityFinding,
  type SlotInfo,
  type WeaponSet,
  type WeaponSetCount,
} from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { game } from "$lib/state/game.svelte";
import { loadTree, warmTreeArt } from "$lib/tree/load";
import type { TreeModel } from "$lib/tree/model";
import { stripPobText } from "$lib/pobtext";
import { gemArtNames, skillArtUrls } from "$lib/item-art";
import { HEADLINE_DPS } from "$lib/dps";
import { m } from "$lib/paraglide/messages";
import { formatNumber } from "$lib/i18n/format";

const FIELDS = [
  "FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS", "AverageDamage", "AverageHit",
  "Speed", "CritChance", "CritMultiplier", "HitChance",
  "Life", "EnergyShield", "Mana", "Spirit", "TotalEHP",
  "FireResist", "ColdResist", "LightningResist", "ChaosResist",
  "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken",
  "Armour", "Evasion", "MeleeEvadeChance", "EffectiveBlockChance", "EffectiveSpellBlockChance", "EffectiveSpellSuppressionChance",
  "LifeRegenRecovery", "ManaRegenRecovery", "EnergyShieldRegenRecovery", "EffectiveMovementSpeedMod",
  "Rage", "MaximumRage", "CurrentDarkness", "MaximumDarkness", "Nightguard", "Ward",
  "Minion.CombinedDPS", "Minion.TotalDPS", "Minion.Speed", "Minion.CritChance", "Minion.CritMultiplier", "Minion.HitChance",
];
const MINION_DPS = ["Minion.CombinedDPS", "Minion.TotalDPS"] as const;

export const fmt = (v: number, digits = 0) => formatNumber(v, { maximumFractionDigits: digits, minimumFractionDigits: digits });

export type OverviewPart = "stats" | "gear" | "summary" | "sanity" | "model";

const ORDER: Record<string, number> = { active: 0, trigger: 1, meta: 2, persistent: 3, granted: 4 };

class OverviewData {
  stats = $state.raw<Record<string, number>>({});
  columns = $state.raw<OverviewColumns | null>(null);
  minion = $state(false);
  catalog = $state.raw<Map<string, OverviewStatEntry>>(new Map());
  private catalogFor = "";
  private statsKey = "";
  summary = $state.raw<BuildSummary | null>(null);
  sanity = $state.raw<SanityCheck | null>(null);
  slots = $state.raw<SlotInfo[]>([]);
  weaponSet = $state<WeaponSet>(1);
  weaponSetCount = $state<WeaponSetCount>(2);
  items = $state.raw<ItemInfo[]>([]);
  model = $state.raw<TreeModel | null>(null);
  art = $state<Record<string, string>>({});

  private loaded: Partial<Record<OverviewPart, string>> = {};
  private seq: Partial<Record<OverviewPart, number>> = {};
  private modelVersion = "";

  readonly skillRows = $derived(
    (this.summary?.skills ?? [])
      .filter((r) => r.enabled)
      .slice()
      .sort((a, b) => Number(b.main) - Number(a.main) || ORDER[a.press] - ORDER[b.press] || a.group - b.group),
  );

  readonly hits = $derived(
    [
      { key: "PhysicalMaximumHitTaken", resist: null, label: m.ov_physical(), color: "var(--c-physical)" },
      { key: "FireMaximumHitTaken", resist: "FireResist", label: m.ov_fire(), color: "var(--c-fire)" },
      { key: "ColdMaximumHitTaken", resist: "ColdResist", label: m.ov_cold(), color: "var(--c-cold)" },
      { key: "LightningMaximumHitTaken", resist: "LightningResist", label: m.ov_lightning(), color: "var(--c-lightning)" },
      { key: "ChaosMaximumHitTaken", resist: "ChaosResist", label: m.ov_chaos(), color: "var(--c-chaos)" },
    ].map((h) => ({ ...h, value: this.n(h.key) })),
  );

  readonly weakest = $derived(this.hits.reduce((lo, h) => (h.value > 0 && (lo === null || h.value < lo.value) ? h : lo), null as (typeof this.hits)[number] | null));

  readonly headline = $derived.by(() => {
    const dps = [...HEADLINE_DPS, ...MINION_DPS].map((k) => [k, m.ov_dps()] as const);
    for (const [k, label] of [...dps, ["TotalDotDPS", m.ov_dot_dps()], ["AverageDamage", m.ov_average_damage()], ["AverageHit", m.ov_average_hit()]] as const) {
      if (this.n(k) > 0) return { key: k as string | null, value: this.n(k), label };
    }
    return { key: null, value: 0, label: m.ov_dps() };
  });

  readonly findings = $derived((this.sanity?.findings ?? []).filter((f) => !f.ignored));
  readonly ignored = $derived((this.sanity?.findings ?? []).filter((f) => f.ignored));

  readonly jewels = $derived(this.slots.filter((s) => s.nodeId && s.itemId > 0));

  n(key: string) {
    return this.stats[key] ?? 0;
  }

  use(...parts: OverviewPart[]) {
    $effect(() => {
      const key = `${game.current}:${build.info?.generation}:${build.rev}`;
      const sanityKey = `${key}:${build.info?.findingsRev}`;
      if (!build.loaded) return;
      untrack(() => {
        for (const part of parts) if (part !== "model") this.load(part, part === "sanity" ? sanityKey : key);
      });
    });
    if (parts.includes("model")) {
      $effect(() => {
        const version = build.tree?.treeVersion;
        if (!version) return;
        untrack(() => this.loadModel(`${game.current}:${version}`, version));
      });
    }
  }

  useArt(limit: number | null) {
    $effect(() => {
      const current = game.current;
      const shown = limit === null ? this.skillRows : this.skillRows.slice(0, limit);
      const groups = build.skills?.socketGroups ?? [];
      const supports = shown.flatMap((r) =>
        (groups.find((g) => g.index === r.group)?.gems ?? []).filter((x) => x.support && x.enabled !== false).flatMap((x) => gemArtNames(current, x)),
      );
      const names = [...this.artNames(build.info?.mainSocketGroup ?? 0, this.summary?.mainSkill), ...shown.flatMap((r) => this.artNames(r.group, r.skill)), ...supports];
      if (!names.length) return;
      let live = true;
      skillArtUrls(current, [...new Set(names)])
        .then((urls) => {
          if (live) this.art = { ...untrack(() => this.art), ...urls };
        })
        .catch(() => {});
      return () => {
        live = false;
      };
    });
  }

  artNames(group: number, skill: string | null | undefined) {
    return [
      skill && stripPobText(skill),
      ...(build.skills?.socketGroups.find((g) => g.index === group)?.gems.filter((x) => !x.support).map((x) => x.nameSpec ?? x.name) ?? []),
    ].filter((x): x is string => !!x);
  }

  artFor(group: number, skill: string | null | undefined) {
    return this.artNames(group, skill)
      .map((x) => this.art[x])
      .find(Boolean);
  }

  async swapWeaponSet(set: WeaponSet) {
    const prevSet = this.weaponSet;
    const prevSlots = this.slots;
    this.weaponSet = set;
    this.slots = this.slots.map((s) => (s.weaponSet !== null ? { ...s, shown: s.weaponSet === set, inactive: s.weaponSet !== set } : s));
    const res = await build.run(async () => {
      const r = await engine.setWeaponSet(set);
      this.slots = r.slots;
      this.weaponSet = r.weaponSet;
      this.weaponSetCount = r.weaponSetCount;
      return r;
    });
    if (!res) {
      this.weaponSet = prevSet;
      this.slots = prevSlots;
    }
  }

  setColumns(patch: Partial<Record<OverviewColumnId, string[] | "default">>) {
    return build.run(async () => {
      this.columns = (await engine.setOverviewStats(patch)).columns;
      this.loaded.stats = undefined;
    });
  }

  private loadCatalog() {
    const key = game.current;
    if (this.catalogFor === key) return;
    this.catalogFor = key;
    engine
      .overviewStatCatalog()
      .then((r) => {
        if (this.catalogFor === key) this.catalog = new Map(r.stats.map((e) => [e.key, e]));
      })
      .catch(() => (this.catalogFor = ""));
  }

  ignore(f: SanityFinding) {
    return build.run(async () => {
      this.sanity = await engine.ignoreFinding(f.id, f.severity);
    });
  }

  unignore(f: SanityFinding) {
    return build.run(async () => {
      this.sanity = await engine.restoreFinding(f.id);
    });
  }

  private load(part: Exclude<OverviewPart, "model">, key: string) {
    if (this.loaded[part] === key) return;
    this.loaded[part] = key;
    const seq = (this.seq[part] = (this.seq[part] ?? 0) + 1);
    const current = () => this.seq[part] === seq;
    if (part === "stats") {
      this.statsKey = key;
      this.loadCatalog();
      engine
        .getOverviewStats(FIELDS)
        .then((st) => {
          if (!current()) return;
          this.stats = Object.fromEntries(Object.entries(st.stats).filter(([, v]) => typeof v === "number")) as Record<string, number>;
          this.columns = st.columns;
          this.minion = st.minion;
        })
        .catch(() => (this.loaded[part] = undefined));
    } else if (part === "gear") {
      Promise.all([engine.listSlots(), engine.getItems()])
        .then(([l, i]) => {
          if (!current()) return;
          this.slots = l.slots;
          this.weaponSet = l.weaponSet;
          this.weaponSetCount = l.weaponSetCount;
          this.items = i.items;
        })
        .catch(() => (this.loaded[part] = undefined));
    } else if (part === "summary") {
      engine
        .buildSummary()
        .then((s) => {
          if (current()) this.summary = s;
        })
        .catch(() => (this.loaded[part] = undefined));
    } else {
      engine
        .sanityCheck()
        .then((c) => {
          if (current()) this.sanity = c;
        })
        .catch(() => (this.loaded[part] = undefined));
    }
  }

  reset() {
    this.loaded = {};
    for (const k of Object.keys(this.seq) as OverviewPart[]) this.seq[k] = (this.seq[k] ?? 0) + 1;
    this.statsKey = "";
    this.catalogFor = "";
    this.modelVersion = "";
    this.stats = {};
    this.columns = null;
    this.minion = false;
    this.catalog = new Map();
    this.summary = null;
    this.sanity = null;
    this.slots = [];
    this.weaponSet = 1;
    this.weaponSetCount = 2;
    this.items = [];
    this.model = null;
    this.art = {};
  }

  private loadModel(key: string, version: string) {
    if (this.modelVersion === key) return;
    this.modelVersion = key;
    loadTree(version)
      .then((t) => {
        if (this.modelVersion !== key) return;
        this.model = t.model;
        const store = t.assets;
        if (store) window.setTimeout(() => this.modelVersion === key && warmTreeArt(t.model, store, build.info?.className, build.info?.ascendClassName), 150);
      })
      .catch(() => (this.modelVersion = ""));
  }
}

export const overviewData = new OverviewData();
