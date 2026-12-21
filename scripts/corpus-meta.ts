#!/usr/bin/env bun
// bun scripts/corpus-meta.ts [--game poe2|poe1] [--report]
import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
const flag = (name: string) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const games = flag("--game") ? [flag("--game")!] : ["poe2", "poe1"];
const printReport = args.includes("--report");

interface IndexEntry {
  id: string;
  source: string;
  kind: string;
  path: string;
  loadout: string | null;
  name: string;
  className: string;
  ascendancy: string | null;
  level: number;
  mainSkill: string | null;
  stage: string;
  leagueType: string | null;
  gear: string;
  pointsSpent: number;
  pointsAvailableMax: number;
  stats: Record<string, number>;
  flags: string[];
  duplicateOf: string | null;
  unit?: string;
}

interface StageItem {
  slot: string;
  rarity: string;
  name: string;
  base: string;
  mods: number;
  explicit: number;
}

interface StageDetail {
  id: string;
  source: string;
  ascendancy: string | null;
  className: string;
  level: number;
  mainSkill: string | null;
  pointsSpent: number;
  ascendancyPoints?: number;
  activeSkills?: number;
  nodes: number[];
  ascendancyNodes: number[];
  items: StageItem[];
  skills: string[][];
  stats: Record<string, number>;
}

interface TreeNodeMeta {
  name: string;
  type: string;
  ascendancy?: string;
}

interface BuildRow {
  unit: string;
  snapshot: string;
  kind: string;
  leagueType: string;
  className: string;
  ascendancy: string;
  level: number;
  stage: string;
  gear: string;
  mainSkill: string | null;
  mainSupports: string[];
  otherSkills: string[];
  uniques: { name: string; slot: string }[];
  keystones: string[];
  notables: string[];
  ascNodes: string[];
  pointsSpent: number;
  activeSkills: number;
  totalSupports: number;
  totalSkillGroups: number;
  stats: Record<string, number>;
}

const HOURS: Record<string, number> = { hour: 1, day: 24, week: 168 };

function isLadderSnapshot(snapshot: string): boolean {
  return /^(hour|day|week)-\d+$/.test(snapshot) || /^\d{4}-\d{2}-\d{2}$/.test(snapshot);
}

function loadSupportNames(game: string): Set<string> {
  const path = game === "poe1" ? "src-tauri/resources/pob1/Data/Gems.lua" : "src-tauri/resources/pob/Data/Gems.lua";
  const out = new Set<string>();
  if (!existsSync(path)) return out;
  for (const block of readFileSync(path, "utf8").split(/\n\t\["/).slice(1)) {
    const name = block.match(/name = "([^"]+)"/)?.[1];
    if (!name) continue;
    if (/tagString = "[^"]*Support/i.test(block) || /support = true/.test(block) || /Support\s*= true/.test(block)) {
      out.add(name);
    }
  }
  return out;
}

function snapshotRank(snapshot: string): number {
  const rel = snapshot.match(/^(hour|day|week)-(\d+)$/);
  if (rel) return 1_000_000 + HOURS[rel[1]] * Number(rel[2]);
  const ts = Date.parse(snapshot);
  if (!Number.isNaN(ts)) return ts;
  if (snapshot === "guides") return 500_000;
  return 0;
}

const LEAGUE_ORDER: Record<string, string[]> = {
  poe2: ["conquerors-of-wraeclast", "forbidden-rites"],
  poe1: ["covens", "allflame"],
};

function pickLeague(game: string, units: string[]): string {
  const leagues = [...new Set(units.map((u) => u.split("/")[0]!))];
  const preferred = LEAGUE_ORDER[game] ?? [];
  for (const name of preferred) {
    if (leagues.includes(name)) return name;
  }
  return leagues.sort().at(-1)!;
}

function pct(count: number, total: number): number {
  return total === 0 ? 0 : Math.round((1000 * count) / total) / 10;
}

function quantiles(values: number[]): { p25: number; med: number; p75: number } | null {
  const v = values.filter((x) => Number.isFinite(x)).sort((a, b) => a - b);
  if (!v.length) return null;
  const q = (p: number) => Math.round(v[Math.min(v.length - 1, Math.floor(p * (v.length - 1)))]);
  return { p25: q(0.25), med: q(0.5), p75: q(0.75) };
}

function median(values: number[]): number {
  return quantiles(values)?.med ?? 0;
}

function topPairs(counts: Map<string, number>, total: number, limit: number, minShare = 0): [string, number][] {
  return [...counts]
    .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
    .map(([k, c]): [string, number] => [k, pct(c, total)])
    .filter(([, share]) => share >= minShare)
    .slice(0, limit);
}

function topUniques(counts: Map<string, { count: number; slots: Map<string, number> }>, total: number, limit: number, minCount = 2): [string, string, number][] {
  return [...counts]
    .filter(([, v]) => v.count >= minCount)
    .sort((a, b) => b[1].count - a[1].count || a[0].localeCompare(b[0]))
    .slice(0, limit)
    .map(([name, v]) => {
      const slot = [...v.slots].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";
      return [name, slot, pct(v.count, total)];
    });
}

function normalizeSlot(slot: string): string {
  if (/^Ring [12]$/.test(slot)) return "Ring";
  if (/^Flask \d+$/.test(slot)) return "Flask";
  if (/^Charm \d+$/.test(slot)) return "Charm";
  if (slot.startsWith("Weapon 1 Swap")) return "Weapon Swap";
  if (slot.startsWith("Weapon 2 Swap")) return "Offhand Swap";
  return slot;
}

function isPlaceholderSkill(name: string | null): boolean {
  if (!name) return true;
  return /^(Default Attack|Bow Shot|Crossbow Shot|Mace Strike|Quarterstaff Strike|Spear Stab|Staff Strike|Sword Slash|Axe Strike|Dagger Stab|Flail Strike|Claw Strike|Unarmed|Wand Strike|Move|Portal)$/.test(name);
}

function summariseStats(rows: BuildRow[]) {
  const full = rows.filter((r) => r.gear === "full");
  const pool = full.length ? full : rows;
  const dpsVals = pool.map((r) => r.stats.EffectiveDPS ?? r.stats.CombinedDPS ?? 0).filter((v) => v > 0);
  const nonCi = pool.filter((r) => (r.stats.Life ?? 0) > 1);
  const ci = pool.filter((r) => (r.stats.Life ?? 0) === 1 && (r.stats.EnergyShield ?? 0) > 0);
  const eleCapped = pool.filter((r) => ["FireResist", "ColdResist", "LightningResist"].every((k) => (r.stats[k] ?? -999) >= 75));
  const out: Record<string, unknown> = {
    n: pool.length,
    life: quantiles(nonCi.map((r) => r.stats.Life ?? 0)),
    es: quantiles(pool.map((r) => r.stats.EnergyShield ?? 0)),
    ciEs: ci.length ? quantiles(ci.map((r) => r.stats.EnergyShield ?? 0)) : null,
    ehp: quantiles(pool.map((r) => r.stats.TotalEHP ?? 0)),
    dps: quantiles(dpsVals),
    physMaxHit: quantiles(pool.map((r) => r.stats.PhysicalMaximumHitTaken ?? 0).filter((v) => v > 0)),
    chaosRes: quantiles(nonCi.map((r) => r.stats.ChaosResist ?? 0)),
    eleCappedPct: pct(eleCapped.length, pool.length),
    ciPct: pct(ci.length, pool.length),
    mainSupportsMed: median(pool.map((r) => r.mainSupports.length).filter((n) => n > 0)),
  };
  return out;
}

function compactStats(rows: BuildRow[]) {
  const full = rows.filter((r) => r.gear === "full");
  const pool = full.length ? full : rows;
  const nonCi = pool.filter((r) => (r.stats.Life ?? 0) > 1);
  const ci = pool.filter((r) => (r.stats.Life ?? 0) === 1 && (r.stats.EnergyShield ?? 0) > 0);
  const dps = pool.map((r) => r.stats.EffectiveDPS ?? r.stats.CombinedDPS ?? 0).filter((v) => v > 0);
  const out: Record<string, unknown> = {
    lvl: median(pool.map((r) => r.level)),
    life: median(nonCi.map((r) => r.stats.Life ?? 0)),
    es: median(pool.map((r) => r.stats.EnergyShield ?? 0)),
    ehp: median(pool.map((r) => r.stats.TotalEHP ?? 0)),
    dps: median(dps),
    ciPct: pct(ci.length, pool.length),
  };
  const hc = pool.filter((r) => r.leagueType === "HC");
  if (hc.length >= 3) {
    const hcNonCi = hc.filter((r) => (r.stats.Life ?? 0) > 1);
    const hcDps = hc.map((r) => r.stats.EffectiveDPS ?? r.stats.CombinedDPS ?? 0).filter((v) => v > 0);
    out.hc = {
      n: hc.length,
      life: median(hcNonCi.map((r) => r.stats.Life ?? 0)),
      es: median(hc.map((r) => r.stats.EnergyShield ?? 0)),
      ehp: median(hc.map((r) => r.stats.TotalEHP ?? 0)),
      dps: median(hcDps),
    };
  }
  return out;
}

function buildProfile(rows: BuildRow[], opts: { includeSkills?: boolean; includeAsc?: boolean; includeSupports?: boolean; excludeUnique?: string }) {
  const n = rows.length;
  const byLeague: Record<string, number> = {};
  const ascCounts = new Map<string, number>();
  const skillCounts = new Map<string, number>();
  const supportCounts = new Map<string, number>();
  const otherSkillCounts = new Map<string, number>();
  const keystoneCounts = new Map<string, number>();
  const notableCounts = new Map<string, number>();
  const ascNodeCounts = new Map<string, number>();
  const uniqueCounts = new Map<string, { count: number; slots: Map<string, number> }>();

  for (const r of rows) {
    byLeague[r.leagueType] = (byLeague[r.leagueType] ?? 0) + 1;
    ascCounts.set(r.ascendancy, (ascCounts.get(r.ascendancy) ?? 0) + 1);
    if (r.mainSkill && !isPlaceholderSkill(r.mainSkill)) {
      skillCounts.set(r.mainSkill, (skillCounts.get(r.mainSkill) ?? 0) + 1);
    }
    for (const s of new Set(r.mainSupports)) supportCounts.set(s, (supportCounts.get(s) ?? 0) + 1);
    for (const s of new Set(r.otherSkills)) otherSkillCounts.set(s, (otherSkillCounts.get(s) ?? 0) + 1);
    for (const k of new Set(r.keystones)) keystoneCounts.set(k, (keystoneCounts.get(k) ?? 0) + 1);
    for (const no of new Set(r.notables)) notableCounts.set(no, (notableCounts.get(no) ?? 0) + 1);
    for (const an of new Set(r.ascNodes)) ascNodeCounts.set(an, (ascNodeCounts.get(an) ?? 0) + 1);
    const seenUniq = new Set<string>();
    for (const u of r.uniques) {
      if (u.name === opts.excludeUnique || seenUniq.has(u.name)) continue;
      seenUniq.add(u.name);
      const rec = uniqueCounts.get(u.name) ?? { count: 0, slots: new Map() };
      rec.count++;
      rec.slots.set(u.slot, (rec.slots.get(u.slot) ?? 0) + 1);
      uniqueCounts.set(u.name, rec);
    }
  }

  const out: Record<string, unknown> = { n, byLeague };
  if (opts.includeAsc) out.ascendancies = topPairs(ascCounts, n, 6, 5);
  if (opts.includeSkills) out.skills = topPairs(skillCounts, n, 10, 4);
  if (opts.includeSupports) out.supports = topPairs(supportCounts, n, 10, 10);
  out.otherSkills = topPairs(otherSkillCounts, n, 10, 15);
  out.uniques = topUniques(uniqueCounts, n, 10, n >= 6 ? 2 : 1);
  out.keystones = topPairs(keystoneCounts, n, 6, 8);
  out.notables = topPairs(notableCounts, n, 12, 20);
  if (opts.includeAsc !== true || rows.every((r) => r.ascendancy === rows[0]?.ascendancy)) {
    out.ascNodes = topPairs(ascNodeCounts, n, 8, 15);
  }
  out.stats = compactStats(rows);
  return out;
}

function loadUnitRows(game: string, unit: string, treeNodes: Record<string, TreeNodeMeta>, supports: Set<string>): BuildRow[] {
  const dir = join("corpus", game, unit);
  const idxPath = join(dir, "index.json");
  const stgPath = join(dir, "stages.jsonl");
  if (!existsSync(idxPath) || !existsSync(stgPath)) return [];
  const idx = JSON.parse(readFileSync(idxPath, "utf8")) as { stages: IndexEntry[] };
  const stageMap = new Map<string, StageDetail>();
  for (const line of readFileSync(stgPath, "utf8").split("\n")) {
    if (!line.trim()) continue;
    const rec = JSON.parse(line) as StageDetail & { error?: string };
    if (rec.error) continue;
    const key = rec.id ?? `${rec.source}`;
    stageMap.set(key, rec);
  }

  const snapshot = unit.split("/")[1] ?? unit;
  const rows: BuildRow[] = [];
  for (const e of idx.stages) {
    if (e.duplicateOf || (e.flags && e.flags.length > 0)) continue;
    const detail = stageMap.get(e.id) ?? stageMap.get(e.source);
    if (!detail) continue;

    const mainSkill = e.mainSkill ?? detail.mainSkill ?? null;
    const skillGroups = detail.skills ?? [];
    const mainGroup = mainSkill ? skillGroups.find((g) => g.includes(mainSkill)) : undefined;
    const mainSupports = mainGroup ? mainGroup.filter((g) => g !== mainSkill && (supports.size === 0 || supports.has(g))) : [];

    const otherSkills: string[] = [];
    let totalSupports = 0;
    for (const g of skillGroups) {
      if (!g.length) continue;
      for (const gem of g) {
        if (supports.has(gem)) {
          totalSupports++;
        } else if (!isPlaceholderSkill(gem) && gem !== mainSkill) {
          otherSkills.push(gem);
        }
      }
    }

    const uniques: { name: string; slot: string }[] = [];
    for (const it of detail.items ?? []) {
      if (it.rarity === "UNIQUE" && it.name) {
        uniques.push({ name: it.name, slot: normalizeSlot(it.slot) });
      }
    }

    const keystones: string[] = [];
    const notables: string[] = [];
    for (const id of detail.nodes ?? []) {
      const meta = treeNodes[String(id)];
      if (!meta || !meta.name) continue;
      if (meta.type === "Keystone") keystones.push(meta.name);
      else if (meta.type === "Notable") notables.push(meta.name);
    }

    const ascNodes: string[] = [];
    for (const id of detail.ascendancyNodes ?? []) {
      const meta = treeNodes[String(id)];
      if (!meta || !meta.name) continue;
      if (meta.type === "Notable" || meta.type === "Keystone") ascNodes.push(meta.name);
    }

    const ascendancy = e.ascendancy && e.ascendancy !== "None" ? e.ascendancy : `${e.className} (unascended)`;
    rows.push({
      unit,
      snapshot,
      kind: e.kind,
      leagueType: e.leagueType ?? "SC",
      className: e.className,
      ascendancy,
      level: e.level,
      stage: e.stage,
      gear: e.gear,
      mainSkill,
      mainSupports,
      otherSkills,
      uniques,
      keystones,
      notables,
      ascNodes,
      pointsSpent: e.pointsSpent ?? detail.pointsSpent ?? 0,
      activeSkills: detail.activeSkills ?? 0,
      totalSupports,
      totalSkillGroups: skillGroups.length,
      stats: { ...e.stats, ...detail.stats },
    });
  }
  return rows;
}

for (const game of games) {
  const gameDir = join("corpus", game);
  const treePath = join(gameDir, "tree-nodes.json");
  const treeNodes: Record<string, TreeNodeMeta> = existsSync(treePath)
    ? (JSON.parse(readFileSync(treePath, "utf8")) as { nodes: Record<string, TreeNodeMeta> }).nodes
    : {};

  const units: string[] = [];
  for (const league of readdirSync(gameDir)) {
    const lp = join(gameDir, league);
    if (!statSync(lp).isDirectory() || league.startsWith(".")) continue;
    for (const snap of readdirSync(lp)) {
      const sp = join(lp, snap);
      if (statSync(sp).isDirectory() && existsSync(join(sp, "index.json")) && existsSync(join(sp, "stages.jsonl"))) {
        units.push(`${league}/${snap}`);
      }
    }
  }

  const league = pickLeague(game, units);
  const leagueUnits = units
    .filter((u) => u.startsWith(`${league}/`))
    .sort((a, b) => snapshotRank(a.split("/")[1]!) - snapshotRank(b.split("/")[1]!));

  const supports = loadSupportNames(game);
  const unitRows = new Map<string, BuildRow[]>();
  for (const u of leagueUnits) {
    unitRows.set(u, loadUnitRows(game, u, treeNodes, supports));
  }

  const ladderUnits = leagueUnits.filter((u) => isLadderSnapshot(u.split("/")[1]!));
  const latestLadderUnit = ladderUnits.at(-1)!;
  const latestSnapshot = latestLadderUnit.split("/")[1]!;
  const latestRows = unitRows.get(latestLadderUnit) ?? [];
  const guideUnit = leagueUnits.find((u) => u.split("/")[1] === "guides");
  const guideRows = guideUnit ? (unitRows.get(guideUnit) ?? []) : [];

  // Keep only the latest ladder snapshot as the primary cohort so the same character is not double-counted across days.
  const primary = latestRows.filter((r) => r.stage === "endgame" || r.stage === "ladder");
  const endgame = primary.filter((r) => r.level >= 65);
  const cohort = endgame.length >= 50 ? endgame : primary;

  const band = (lvl: number) => (lvl < 60 ? "1-59" : lvl < 80 ? "60-79" : lvl < 90 ? "80-89" : lvl < 95 ? "90-94" : "95-100");
  const baseGroups = new Map<string, BuildRow[]>();
  for (const r of primary) {
    for (const k of [`all|${band(r.level)}`, `${r.leagueType}|${band(r.level)}`]) {
      baseGroups.set(k, [...(baseGroups.get(k) ?? []), r]);
    }
  }
  const baselines = Object.fromEntries(
    [...baseGroups]
      .filter(([, rows]) => rows.length >= 5)
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([k, rows]) => [k, summariseStats(rows)]),
  );

  const byAsc = new Map<string, BuildRow[]>();
  for (const r of cohort) {
    if (r.ascendancy.endsWith("(unascended)")) continue;
    byAsc.set(r.ascendancy, [...(byAsc.get(r.ascendancy) ?? []), r]);
  }
  const ascendancies = Object.fromEntries(
    [...byAsc]
      .sort(([a], [b]) => a.localeCompare(b))
      .map(([asc, rows]) => [asc, buildProfile(rows, { includeSkills: true })]),
  );

  const bySkill = new Map<string, BuildRow[]>();
  for (const r of cohort) {
    if (!r.mainSkill || isPlaceholderSkill(r.mainSkill)) continue;
    bySkill.set(r.mainSkill, [...(bySkill.get(r.mainSkill) ?? []), r]);
  }
  const skills = Object.fromEntries(
    [...bySkill]
      .filter(([, rows]) => rows.length >= 2)
      .sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]))
      .map(([skill, rows]) => [skill, buildProfile(rows, { includeAsc: true, includeSupports: true })]),
  );

  const byPair = new Map<string, BuildRow[]>();
  for (const r of cohort) {
    if (!r.mainSkill || isPlaceholderSkill(r.mainSkill) || r.ascendancy.endsWith("(unascended)")) continue;
    const key = `${r.mainSkill} | ${r.ascendancy}`;
    byPair.set(key, [...(byPair.get(key) ?? []), r]);
  }
  const pairs = Object.fromEntries(
    [...byPair]
      .filter(([, rows]) => rows.length >= 3)
      .sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]))
      .map(([key, rows]) => [key, buildProfile(rows, { includeSupports: true })]),
  );

  const byUnique = new Map<string, BuildRow[]>();
  for (const r of cohort) {
    for (const name of new Set(r.uniques.map((u) => u.name))) {
      byUnique.set(name, [...(byUnique.get(name) ?? []), r]);
    }
  }
  const uniques = Object.fromEntries(
    [...byUnique]
      .filter(([, rows]) => rows.length >= 3)
      .sort((a, b) => b[1].length - a[1].length || a[0].localeCompare(b[0]))
      .map(([name, rows]) => {
        const slotCounts = new Map<string, number>();
        for (const r of rows) {
          for (const u of r.uniques) if (u.name === name) slotCounts.set(u.slot, (slotCounts.get(u.slot) ?? 0) + 1);
        }
        const slot = [...slotCounts].sort((a, b) => b[1] - a[1])[0]?.[0] ?? "";
        return [name, { slot, ...buildProfile(rows, { includeAsc: true, includeSkills: true, excludeUnique: name }) }];
      }),
  );

  const progression = ladderUnits.map((u) => {
    const rows = unitRows.get(u) ?? [];
    const sk = new Map<string, number>();
    for (const r of rows) if (r.mainSkill && !isPlaceholderSkill(r.mainSkill)) sk.set(r.mainSkill, (sk.get(r.mainSkill) ?? 0) + 1);
    const nonCi = rows.filter((r) => (r.stats.Life ?? 0) > 1);
    const ci = rows.filter((r) => (r.stats.Life ?? 0) === 1 && (r.stats.EnergyShield ?? 0) > 0);
    return {
      snapshot: u.split("/")[1]!,
      n: rows.length,
      lvlMed: median(rows.map((r) => r.level)),
      ptsMed: median(rows.map((r) => r.pointsSpent)),
      mainSupMed: median(rows.map((r) => r.mainSupports.length)),
      uniquesMed: median(rows.map((r) => r.uniques.length)),
      lifeMed: median(nonCi.map((r) => r.stats.Life ?? 0)),
      esMed: median(rows.map((r) => r.stats.EnergyShield ?? 0)),
      ehpMed: median(rows.map((r) => r.stats.TotalEHP ?? 0)),
      ciPct: pct(ci.length, rows.length),
      topSkills: topPairs(sk, rows.length, 6),
    };
  });

  const leagueSplit: Record<string, number> = {};
  for (const r of cohort) leagueSplit[r.leagueType] = (leagueSplit[r.leagueType] ?? 0) + 1;

  const payload = {
    meta: {
      game,
      league,
      latestSnapshot,
      snapshots: ladderUnits.map((u) => u.split("/")[1]!),
      builds: cohort.length,
      allLatestBuilds: primary.length,
      guideStages: guideRows.length,
      leagueSplit,
      note:
        game === "poe2"
          ? "Balanced ladder sample per ascendancy (SC, HC, SSF). Shows how each skill, ascendancy, and unique is built rather than raw league popularity. PoE2 poe.ninja exports omit campaign quest resistances and Spirit, so eleCappedPct understates real resistance capping."
          : "Balanced ladder sample per ascendancy (SC, HC, SSF). Shows how each skill, ascendancy, and unique is built rather than raw league popularity.",
    },
    baselines,
    progression,
    ascendancies,
    skills,
    pairs,
    uniques,
  };

  const outPath = join("library", game, "corpus-meta.json");
  mkdirSync(join("library", game), { recursive: true });
  const text = JSON.stringify(payload);
  writeFileSync(outPath, text + "\n");
  console.log(`${game}: wrote ${outPath} (${(text.length / 1024).toFixed(1)} KiB) — league=${league}/${latestSnapshot}, builds=${cohort.length}, asc=${Object.keys(ascendancies).length}, skills=${Object.keys(skills).length}, pairs=${Object.keys(pairs).length}, uniques=${Object.keys(uniques).length}`);

  if (printReport) {
    console.log(`\n=== ${game.toUpperCase()} RESEARCH REPORT (${league} / ${latestSnapshot}) ===`);
    console.log("Progression:");
    for (const p of progression) {
      console.log(`  ${p.snapshot.padEnd(12)} n=${String(p.n).padStart(3)} lvl=${p.lvlMed} pts=${p.ptsMed} sup=${p.mainSupMed} uniq=${p.uniquesMed} life=${p.lifeMed} es=${p.esMed} ehp=${p.ehpMed} ci=${p.ciPct}% | ${p.topSkills.slice(0, 4).map(([s, sh]) => `${s} ${sh}%`).join(", ")}`);
    }
    const allSupports = new Map<string, number>();
    const allKeystones = new Map<string, number>();
    const allOther = new Map<string, number>();
    const allUniq = new Map<string, { count: number; slots: Map<string, number> }>();
    const mainSupDist = new Map<number, number>();
    for (const r of cohort) {
      const sc = r.mainSupports.length;
      mainSupDist.set(sc, (mainSupDist.get(sc) ?? 0) + 1);
      for (const s of new Set(r.mainSupports)) allSupports.set(s, (allSupports.get(s) ?? 0) + 1);
      for (const k of new Set(r.keystones)) allKeystones.set(k, (allKeystones.get(k) ?? 0) + 1);
      for (const o of new Set(r.otherSkills)) allOther.set(o, (allOther.get(o) ?? 0) + 1);
      for (const u of new Set(r.uniques.map((x) => `${x.name}::${x.slot}`))) {
        const [name, slot] = u.split("::");
        const rec = allUniq.get(name!) ?? { count: 0, slots: new Map() };
        rec.count++;
        rec.slots.set(slot!, (rec.slots.get(slot!) ?? 0) + 1);
        allUniq.set(name!, rec);
      }
    }
    console.log("Main support count dist:", Object.fromEntries([...mainSupDist].sort((a, b) => a[0] - b[0])));
    console.log("Median activeSkills:", median(cohort.map((r) => r.activeSkills)), "totalSkillGroups:", median(cohort.map((r) => r.totalSkillGroups)), "totalSupports:", median(cohort.map((r) => r.totalSupports)), "pointsSpent:", median(cohort.map((r) => r.pointsSpent)), "uniques:", median(cohort.map((r) => r.uniques.length)));
    console.log("Top 15 main skills:", Object.entries(skills).slice(0, 15).map(([k, v]: any) => `${k} (${v.n})`).join(", "));
    console.log("Top 15 main supports:", topPairs(allSupports, cohort.length, 15).map(([k, v]) => `${k} ${v}%`).join(", "));
    console.log("Top 15 other skills/buffs:", topPairs(allOther, cohort.length, 15).map(([k, v]) => `${k} ${v}%`).join(", "));
    console.log("Top 15 keystones:", topPairs(allKeystones, cohort.length, 15).map(([k, v]) => `${k} ${v}%`).join(", "));
    console.log("Top 15 uniques:", topUniques(allUniq, cohort.length, 15).map(([n, sl, sh]) => `${n} [${sl}] ${sh}%`).join(", "));
    console.log("Baselines:");
    for (const [k, b] of Object.entries(baselines) as [string, any][]) {
      const q = (x: any) => (x ? `${x.med} (${x.p25}-${x.p75})` : "-");
      console.log(`  ${k.padEnd(14)} n=${String(b.n).padStart(3)} life=${q(b.life)} es=${q(b.es)} ciEs=${q(b.ciEs)} ehp=${q(b.ehp)} dps=${q(b.dps)} phys=${q(b.physMaxHit)} ci=${b.ciPct}% eleCap=${b.eleCappedPct}%`);
    }
    if (guideRows.length) {
      const endGuides = guideRows.filter((r) => r.stage === "endgame" || r.level >= 80);
      console.log(`Guides (${guideRows.length} stages, ${endGuides.length} endgame): med sup=${median(endGuides.map((r) => r.mainSupports.length))}, med active=${median(endGuides.map((r) => r.activeSkills))}, med uniq=${median(endGuides.map((r) => r.uniques.length))}`);
    }
  }
}
