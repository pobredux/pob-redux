import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { escapeRegex, solveShortestFragment } from "../src/lib/regex/fragment";
import { compileAffix, emptyAffix, type AffixData, type AffixMod } from "../src/lib/regex/affix";
import { compileVendor, emptyVendor, linkPick, type VendorData } from "../src/lib/regex/vendor";
import { compileChaos, emptyChaos, type ChaosData } from "../src/lib/regex/chaos";
import { compileUltimatum, emptyUltimatum, type UltimatumData, type UltimatumFamily } from "../src/lib/regex/ultimatum";
import { compileHeist, emptyHeist, type HeistData } from "../src/lib/regex/heist";
import { compileGems, emptyGems, type GemChoice, type GemKind, type GemsData } from "../src/lib/regex/gems";
import type { PickData, PickItem } from "../src/lib/regex/picks";

type Game = "poe1" | "poe2";
type Row = Record<string, any>;

const args = process.argv.slice(2);
const flag = (name: string) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const games: Game[] = flag("--game") ? [flag("--game") as Game] : ["poe1", "poe2"];
const reuse = args.includes("--reuse");
const COMMON_TABLES = ["ClientStrings", "Words", "ItemClasses"];
const TABLES: Record<Game, string[]> = {
  poe1: [
    ...COMMON_TABLES,
    "UltimatumModifiers",
    "UltimatumItemisedRewards",
    "UltimatumEncounterTypes",
    "HeistJobs",
    "HeistJobsExperiencePerLevel",
    "HeistNPCs",
    "HeistObjectives",
    "HeistObjectiveValueDescriptions",
    "BaseItemTypes",
    "FlavourText",
    "SkillGems",
    "GemEffects",
    "GemTags",
    "ActiveSkills",
    "GrantedEffects",
    "CurrencyItems",
    "BestiaryCapturableMonsters",
    "BestiaryGenus",
    "BestiaryGroups",
    "BestiaryFamilies",
    "MonsterVarieties",
    "ArchnemesisMods",
    "PassiveSkillTattoos",
    "PassiveSkillTattooTargetSets",
    "PassiveSkillOverrides",
  ],
  poe2: [...COMMON_TABLES, "UltimatumTrialLength"],
};

function explorer(): string {
  if (flag("--ggpk-explorer")) return flag("--ggpk-explorer")!;
  if (process.env.GGPK_EXPLORER) return process.env.GGPK_EXPLORER;
  for (const c of ["../ggpk-explorer/target/release/ggpk-explorer.exe", "../ggpk-explorer/target/release/ggpk-explorer"]) {
    if (existsSync(c)) return resolve(c);
  }
  return "ggpk-explorer";
}

function run(cmd: string[]) {
  const p = Bun.spawnSync(cmd, { stdout: "inherit", stderr: "inherit" });
  if (p.exitCode !== 0) throw new Error(`${cmd.slice(1, 3).join(" ")} failed with exit ${p.exitCode}`);
}

function newestExport(root: string): string | null {
  if (!existsSync(root)) return null;
  const dirs = readdirSync(root)
    .map((d) => join(root, d))
    .filter((d) => existsSync(join(d, "mods.min.json")))
    .sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs);
  return dirs[0] ?? null;
}

function exportGame(game: Game): string {
  const root = resolve("target", "regex-data", game);
  if (!reuse || !newestExport(root)) {
    mkdirSync(root, { recursive: true });
    run([explorer(), "export-data", `--${game}`, "--cdn", "--strip-null", "--only", "mods,stat_translations,base_items", "-o", root]);
  }
  const dir = newestExport(root)!;
  const missing = TABLES[game].filter((t) => !existsSync(join(dir, "tables", `${t}.json`)));
  if (missing.length) run([explorer(), "export-tables", `--${game}`, "--cdn", "--flat", "--strip-null", "--only", missing.join(","), "-o", join(dir, "tables")]);
  return dir;
}

const readJson = (path: string) => JSON.parse(readFileSync(path, "utf8"));
const rows = (v: any): Row[] => (Array.isArray(v) ? v : Object.entries(v).map(([id, r]) => ({ id, ...(r as Row) })));
const plain = (s: string) => s.replace(/\[([^\]|]+)\|([^\]]+)\]/g, "$2").replace(/\[([^\]]+)\]/g, "$1");
const RANGE = /\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/g;
const NUMBER = /[+-]?\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|[+-]?\d+(?:\.\d+)?/g;
const template = (line: string) => line.replace(NUMBER, "#");
const samples = (line: string) => {
  const lo = line.replace(RANGE, (_m, a) => a);
  const hi = line.replace(RANGE, (_m, _a, b) => b);
  return lo === hi ? [lo] : [lo, hi];
};

function widePair(target: string, own: string[], foreign: string[], limit: number): string | null {
  const lower = foreign.map((l) => l.toLowerCase());
  const pieces: { text: string; start: number; end: number }[] = [];
  let offset = 0;
  for (const chunk of template(target).toLowerCase().split("#")) {
    for (let len = 2; len <= 6; len++)
      for (let i = 0; i + len <= chunk.length; i++) {
        const text = chunk.slice(i, i + len);
        if (/[a-z]/.test(text)) pieces.push({ text, start: offset + i, end: offset + i + len });
      }
    offset += chunk.length + 1;
  }
  const holders = new Map<string, number[]>();
  const holding = (p: string) => holders.get(p) ?? holders.set(p, lower.flatMap((l, i) => (l.includes(p) ? [i] : []))).get(p)!;
  const pairs: string[] = [];
  for (const a of pieces) for (const b of pieces) if (b.start >= a.end && a.text.length + b.text.length + 2 <= limit) pairs.push(`${escapeRegex(a.text)}.*${escapeRegex(b.text)}`);
  pairs.sort((x, y) => x.length - y.length);
  for (const expr of new Set(pairs)) {
    const [a, b] = expr.split(".*").map((p) => p.replace(/\\(.)/g, "$1"));
    const re = new RegExp(expr, "i");
    const hb = new Set(holding(b));
    if (!own.every((s) => re.test(s))) continue;
    if (!holding(a).some((i) => hb.has(i) && re.test(lower[i]))) return expr;
  }
  return null;
}

class Corpus {
  lines: string[] = [];
  private pairs: string[] = [];
  constructor(
    lines: string[],
    private prefixes: string[],
    private suffixes: string[],
  ) {
    this.lines = [...new Set(lines.flatMap(samples))];
  }
  // Rare names are two words on one line, so a fragment that can cross a space can straddle them.
  straddles(fragment: string): string[] {
    if (!/[ .]|\\s/.test(fragment)) return [];
    if (!this.pairs.length) for (const p of this.prefixes) for (const s of this.suffixes) this.pairs.push(s.startsWith(" ") ? p + s : `${p} ${s}`);
    const re = new RegExp(fragment, "i");
    return this.pairs.filter((l) => re.test(l));
  }
  solve(target: string, others: string[], isOwn?: (line: string) => boolean): { fragment: string; collisions: number } {
    const own = samples(target);
    const same = template(target).toLowerCase();
    const mine = isOwn ?? ((l: string) => template(l).toLowerCase() === same);
    const foreign = [...others.flatMap(samples), ...this.lines].filter((l) => !mine(l));
    let solved = solveShortestFragment(template(target).replace(/#/g, "(0-0)"), own, foreign);
    for (let i = 0; i < 4; i++) {
      const hit = this.straddles(solved.fragment);
      if (!hit.length) break;
      foreign.push(...hit);
      solved = solveShortestFragment(template(target).replace(/#/g, "(0-0)"), own, foreign);
    }
    if (solved.fragment.length > 10) {
      const wide = widePair(target, own, foreign, solved.fragment.length - 1);
      if (wide && !this.straddles(wide).length) return { fragment: wide, collisions: 0 };
    }
    return solved;
  }
}

const HANDLERS: Record<string, (v: number) => number> = {
  negate: (v) => -v,
  double: (v) => v * 2,
  negate_and_double: (v) => -v * 2,
  times_twenty: (v) => v * 20,
  multiply_by_four: (v) => v * 4,
  multiply_by_ten: (v) => v * 10,
  plus_two_hundred: (v) => v + 200,
  add_one: (v) => v + 1,
  subtract_one: (v) => v - 1,
  divide_by_two_0dp: (v) => Math.floor(v / 2),
  divide_by_three: (v) => v / 3,
  divide_by_four: (v) => v / 4,
  divide_by_five: (v) => v / 5,
  divide_by_fifty: (v) => v / 50,
  divide_by_one_hundred_and_negate: (v) => -v / 100,
};
const handler = (name: string): ((v: number) => number) => {
  if (HANDLERS[name]) return HANDLERS[name];
  if (name.startsWith("divide_by_one_hundred")) return (v) => v / 100;
  if (name.startsWith("divide_by_ten")) return (v) => v / 10;
  if (name.startsWith("per_minute_to_per_second")) return (v) => v / 60;
  if (name.startsWith("milliseconds_to_seconds")) return (v) => v / 1000;
  if (name === "deciseconds_to_seconds") return (v) => v / 10;
  return (v) => v;
};
const shown = (v: number) => String(Math.round(v * 100) / 100);

class StatText {
  private byStat = new Map<string, Row[]>();
  constructor(dir: string) {
    for (const f of readdirSync(join(dir, "stat_translations")).filter((f) => f.endsWith(".min.json")))
      for (const e of rows(readJson(join(dir, "stat_translations", f)))) for (const id of e.ids ?? []) (this.byStat.get(id) ?? this.byStat.set(id, []).get(id)!).push(e);
  }
  // The game takes the first variant whose conditions hold, so a value an earlier variant covers never reaches a later one.
  private render(entry: Row, values: Map<string, [number, number]>): string[] {
    const out: string[] = [];
    const ids = entry.ids as string[];
    const clip = ([lo, hi]: [number, number], c: Row): [number, number][] => {
      const [cl, ch] = [c.min ?? -Infinity, c.max ?? Infinity];
      const parts: [number, number][] = c.negated ? [[lo, Math.min(hi, cl - 1)], [Math.max(lo, ch + 1), hi]] : [[Math.max(lo, cl), Math.min(hi, ch)]];
      return parts.filter(([a, b]) => a <= b);
    };
    let left: [number, number][] = [values.get(ids[0]) ?? [0, 0]];
    for (const v of entry.English ?? []) {
      const firsts = left.flatMap((r) => clip(r, v.condition?.[0] ?? {}));
      const rest = ids.slice(1).map((id, j) => clip(values.get(id) ?? [0, 0], v.condition?.[j + 1] ?? {})[0]);
      if (!firsts.length || rest.some((r) => !r)) continue;
      if (ids.length === 1) left = left.flatMap((r) => clip(r, { ...(v.condition?.[0] ?? {}), negated: !v.condition?.[0]?.negated }));
      for (const first of firsts) {
        const ranges = [first, ...rest];
        const text = plain(String(v.string)).replace(/\{(\d+)\}/g, (_m, k) => {
          const i = Number(k);
          const fns = (v.index_handlers?.[i] ?? []).map(handler);
          const [a, b] = ranges[i].map((x) => fns.reduce((acc, f) => f(acc), x));
          const [lo, hi] = a <= b ? [a, b] : [b, a];
          const body = lo === hi ? shown(lo) : `(${shown(lo)}-${shown(hi)})`;
          return v.format?.[i] === "+#" && lo >= 0 ? `+${body}` : body;
        });
        out.push(...text.split("\n").map((l) => l.trim()).filter(Boolean));
      }
    }
    return out;
  }
  lines(stats: [string, number][]): string[] {
    const values = new Map<string, [number, number]>(stats.map(([id, v]) => [id, [v, v]]));
    const out = new Set<string>();
    const seen = new Set<Row>();
    for (const id of values.keys())
      for (const entry of this.byStat.get(id) ?? []) {
        if (seen.has(entry)) continue;
        seen.add(entry);
        for (const l of this.render(entry, values)) out.add(l);
      }
    return [...out];
  }
  alternates(mod: Row): string[] {
    const primary = plain(String(mod.text ?? "")).split("\n").map((l) => l.trim()).filter(Boolean);
    const shapes = new Set(primary.map((l) => template(l).toLowerCase()));
    const values = new Map<string, [number, number]>((mod.stats ?? []).map((st: Row) => [st.id, [Math.min(st.min, st.max), Math.max(st.min, st.max)]]));
    const out = new Set<string>();
    const seen = new Set<Row>();
    for (const id of values.keys()) {
      for (const entry of this.byStat.get(id) ?? []) {
        if (seen.has(entry)) continue;
        const forms = this.render(entry, values);
        if (!forms.some((l) => shapes.has(template(l).toLowerCase()))) continue;
        seen.add(entry);
        for (const l of forms) if (!shapes.has(template(l).toLowerCase())) out.add(l);
      }
    }
    return [...out];
  }
}

function propertyFilter(game: Game, dir: string): (line: string) => boolean {
  const isProperty = game === "poe1" ? (id: string) => /^map_(drop_scaling|pack_size|item_drop_rarity)_\+%$|_final_from_uber_mod$/.test(id) : (id: string) => /_final_from_map$/.test(id);
  const files = readdirSync(join(dir, "stat_translations")).filter((f) => f.endsWith(".min.json"));
  const entries = files.flatMap((f) => rows(readJson(join(dir, "stat_translations", f))));
  const patterns: RegExp[] = [];
  for (const e of entries) {
    if (!(e.ids as string[]).some(isProperty)) continue;
    for (const v of e.English ?? []) {
      for (const line of plain(v.string).split("\n")) {
        const body = escapeRegex(line.trim()).replace(/\\\{\d+\\\}|\{\d+\}/g, "[+-]?(?:\\(\\d+(?:\\.\\d+)?-\\d+(?:\\.\\d+)?\\)|\\d+(?:\\.\\d+)?)");
        patterns.push(new RegExp(`^${body}$`));
      }
    }
  }
  return (line) => patterns.some((p) => p.test(line));
}

const MAP_TAGS: Record<Game, RegExp> = {
  poe1: /^(default|low_tier_map|mid_tier_map|top_tier_map|uber_tier_map|has_uber_map_(prefix|suffix)|maven_map|primordial_map|maven_void_map.*)\s*$/,
  poe2: /^(default|map_key_(low|medium|high|highest))$/,
};

const UNTAGGED_AREA: Record<Game, RegExp | null> = { poe1: /^MapSupporter/, poe2: null };

type MapMod = { id: string; affix: "prefix" | "suffix"; text: string[]; frag: string; clash?: true; shares?: string[]; tags: string[] };

function mergedText(members: string[][]): string[] {
  return members[0].map((line, li) => {
    const abs = (x: RegExpMatchArray) => (x[1] !== undefined ? [Number(x[1]), Number(x[2])] : [Math.abs(Number(x[0])), Math.abs(Number(x[0]))]);
    const nums = members.map((m) => [...m[li].matchAll(NUMBER)].map(abs));
    let k = 0;
    return line.replace(NUMBER, (match) => {
      const sign = /^[+-]/.test(match) ? match[0] : "";
      const lo = Math.min(...nums.map((n) => n[k]?.[0] ?? Infinity));
      const hi = Math.max(...nums.map((n) => n[k]?.[1] ?? -Infinity));
      k++;
      return sign + (lo === hi ? String(lo) : `(${lo}-${hi})`);
    });
  });
}

function buildMaps(game: Game, dir: string) {
  const strings = new Map(rows(readJson(join(dir, "tables", "ClientStrings.json"))).map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const s = strings.get(id);
    if (!s) throw new Error(`ClientStrings ${id} missing`);
    return s;
  };
  const words = rows(readJson(join(dir, "tables", "Words.json")));
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classes = rows(readJson(join(dir, "tables", "ItemClasses.json")));
  const bases = rows(readJson(join(dir, "base_items.min.json")));
  const isProperty = propertyFilter(game, dir);

  const groups = new Map<string, { affix: "prefix" | "suffix"; ids: string[]; texts: string[][]; tags: Set<string> }>();
  const areaLines = new Set<string>();
  for (const m of rows(readJson(join(dir, "mods.min.json")))) {
    if (m.domain !== "area") continue;
    const lines = plain(String(m.text ?? ""))
      .split("\n")
      .map((l) => l.trim())
      .filter((l) => l && !isProperty(l));
    const tags = (m.spawn_weights ?? []).filter((w: Row) => w.weight > 0).map((w: Row) => String(w.tag).trim());
    const rolls = (m.generation_type === "prefix" || m.generation_type === "suffix") && tags.some((t: string) => MAP_TAGS[game].test(t));
    if (!rolls) {
      if (tags.some((t: string) => MAP_TAGS[game].test(t)) || UNTAGGED_AREA[game]?.test(m.id)) for (const l of lines) areaLines.add(l);
      continue;
    }
    if (!lines.length) continue;
    const key = `${m.generation_type}|${lines.map(template).join("\n")}`;
    const g = groups.get(key) ?? { affix: m.generation_type, ids: [], texts: [], tags: new Set<string>() };
    g.ids.push(m.id);
    g.texts.push(lines);
    for (const t of tags) g.tags.add(t);
    groups.set(key, g);
  }

  const P = game === "poe1"
    ? {
        className: classes.find((c) => c.Id === "Map")!.Name,
        props: {
          atlasDrops: cs("ItemDisplayMapDropScalingBonus"),
          quantity: cs("ItemDisplayMapQuantityIncrease"),
          rarity: cs("ItemDisplayMapRarityIncrease"),
          packSize: cs("ItemDisplayMapPackSizeIncrease"),
          maps: cs("ItemDisplayMapMapDropBonus"),
          currency: cs("ItemDisplayMapCurrencyDropBonus"),
          threads: cs("ItemDisplayMapScarabDropBonus"),
          divination: cs("ItemDisplayMapDivinationCardDropBonus"),
          quality: cs("Quality"),
        },
        extra: ["ItemDescriptionMap", "ItemDisplayMapConversionSection", "ItemDisplayMapConversionConqueror", "ItemDisplayMapConversionUnique", "ItemDisplayMapConversionShaper", "ItemDisplayMapConversionElder", "ItemDisplayMapConversionMavenInvite", "ItemDisplayMapGoldIncrease", "ItemDisplayMapItemsDropCorruptedChance", "ItemDisplayMapMapItemDropChanceIncrease"].map(cs),
        baseClasses: ["Map", "MapKey"],
        counts: {} as Record<string, string>,
      }
    : {
        className: classes.find((c) => c.Id === "Map")!.Name,
        props: {
          rarity: cs("ItemDisplayMapItemRarity"),
          packSize: cs("ItemDisplayMapPack"),
          monsterRarity: cs("ItemDisplayMapMonsterRarity"),
          effectiveness: cs("ItemDisplayMapMonsterEffectiveness"),
          waystones: cs("ItemDisplayMapWaystoneDropChance"),
          experience: cs("ItemDisplayMapExperienceGained"),
          magicMonsters: cs("ItemDisplayMapMagicMonsterQuantityBonus"),
          rareMonsters: cs("ItemDisplayMapRareMonsterQuantityBonus"),
        },
        extra: ["ItemDescriptionMap", "NumberOfPortalsPerWaystone"].map(cs).map((s, i) => (i === 1 ? `${s}: 2` : s)),
        baseClasses: ["Map"],
        counts: { revives: cs("NumberOfPortalsPerWaystone") } as Record<string, string>,
      };

  const rarityLabel = cs("ItemDisplayStringRarity");
  const rarities = { normal: cs("ItemDisplayStringNormal"), magic: cs("ItemDisplayStringMagic"), rare: cs("ItemDisplayStringRare"), unique: cs("ItemDisplayStringUnique") };
  const fixedLines = {
    corrupted: cs("ItemPopupCorrupted"),
    unidentified: cs("ItemPopupUnidentified"),
    ...Object.fromEntries(Object.entries(rarities).map(([k, v]) => [k, `${rarityLabel}: ${v}`])),
  } as Record<string, string>;
  const baseNames = bases.filter((b) => P.baseClasses.includes(b.item_class)).map((b) => String(b.name));
  const propLines = Object.values(P.props).map((l) => `${l}: +25%`);
  const background = [
    `${cs("ItemDisplayStringClass")}: ${P.className}`,
    `${cs("ItemDisplayStringItemLevel")}: 83`,
    `${cs("ItemDisplayStringNote")}: ~price 5 chaos`,
    `${cs("ItemPopupMirrored")}`,
    ...P.extra,
    ...propLines,
    ...Object.values(fixedLines),
    ...baseNames,
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
    ...wordsOf("UNIQUE_ITEM"),
    ...areaLines,
  ];
  const corpus = new Corpus(background, wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX"));

  const list = [...groups.values()].map((g) => ({ ...g, id: g.ids.sort()[0], templates: g.texts[0].map((l) => template(l).toLowerCase()) }));
  const owners = new Map<string, string[]>();
  for (const g of list) for (const t of new Set(g.templates)) owners.set(t, [...(owners.get(t) ?? []), g.id]);
  const mods: MapMod[] = list.map((g, gi) => {
    const others = list.flatMap((o, oi) => (oi === gi ? [] : o.texts.flat()));
    const text = mergedText(g.texts);
    const best = text
      .map((line, li) => ({ ...corpus.solve(line, others), owners: owners.get(g.templates[li])! }))
      .sort((a, b) => a.collisions - b.collisions || a.owners.length - b.owners.length || a.fragment.length - b.fragment.length)[0];
    const shares = best.owners.filter((id) => id !== g.id);
    const tags = [...g.tags].filter((t) => MAP_TAGS[game].test(t)).sort();
    return { id: g.id, affix: g.affix, text, frag: best.fragment, ...(best.collisions ? { clash: true as const } : {}), ...(shares.length ? { shares } : {}), tags };
  });
  mods.sort((a, b) => (a.affix === b.affix ? a.text[0].localeCompare(b.text[0]) : a.affix === "prefix" ? -1 : 1));

  const allModLines = list.flatMap((g) => g.texts.flat());
  const props = Object.entries(P.props).map(([id, label]) => {
    const lower = label.toLowerCase();
    const rest = [...allModLines, ...corpus.lines].filter((l) => !l.toLowerCase().startsWith(lower + ":"));
    for (let n = 2; n <= lower.length; n++) {
      const s = lower.slice(lower.length - n);
      if (/^[\s:]/.test(s)) continue;
      const re = new RegExp(`${escapeRegex(s)}:.\\+`, "i");
      if (!rest.some((l) => re.test(l))) return { id, label, frag: `${escapeRegex(s).replace(/ /g, ".")}:.\\+` };
    }
    return { id, label, frag: `${escapeRegex(lower).replace(/ /g, ".")}:.\\+` };
  });
  const fixed = Object.fromEntries(
    Object.entries(fixedLines).map(([id, line]) => {
      const rest = [...allModLines, ...background.filter((l) => l !== line)];
      return [id, corpus.solve(line, rest.filter((l) => l !== line)).fragment];
    }),
  );
  const counts = Object.entries(P.counts).map(([id, label]) => {
    const lower = label.toLowerCase();
    const rest = [...allModLines, ...corpus.lines].filter((l) => !l.toLowerCase().startsWith(lower + ":"));
    for (let n = 2; n <= lower.length; n++) {
      const s = lower.slice(lower.length - n);
      if (/^[\s:]/.test(s)) continue;
      const re = new RegExp(`${escapeRegex(s)}:.\\d+$`, "i");
      if (!rest.some((l) => re.test(l))) return { id, label, frag: `${escapeRegex(s).replace(/ /g, ".")}:.` };
    }
    return { id, label, frag: `${escapeRegex(lower).replace(/ /g, ".")}:.` };
  });
  return { mods, props, ...(counts.length ? { counts } : {}), fixed, className: P.className };
}

const VENDOR_STATS: Record<Game, [string, string][][]> = {
  poe1: [
    [["life", "+# to maximum Life"], ["mana", "+# to maximum Mana"], ["es", "+# to maximum Energy Shield"]],
    [["fireRes", "+#% to Fire Resistance"], ["coldRes", "+#% to Cold Resistance"], ["lightningRes", "+#% to Lightning Resistance"], ["chaosRes", "+#% to Chaos Resistance"], ["allRes", "+#% to all Elemental Resistances"]],
    [["str", "+# to Strength"], ["dex", "+# to Dexterity"], ["int", "+# to Intelligence"], ["allAttr", "+# to all Attributes"]],
    [["moveSpeed", "#% increased Movement Speed"], ["attackSpeed", "#% increased Attack Speed"], ["castSpeed", "#% increased Cast Speed"], ["rarity", "+#% to Item Rarity"]],
    [["physDamage", "#% increased Physical Damage"], ["addsPhys", "Adds # to # Physical Damage"], ["addsFire", "Adds # to # Fire Damage"], ["addsCold", "Adds # to # Cold Damage"], ["addsLightning", "Adds # to # Lightning Damage"], ["addsChaos", "Adds # to # Chaos Damage"]],
    [["spellDamage", "#% increased Spell Damage"], ["spellFire", "Adds # to # Fire Damage to Spells"], ["spellCold", "Adds # to # Cold Damage to Spells"], ["spellLightning", "Adds # to # Lightning Damage to Spells"]],
    [["crit", "#% increased Critical Strike Chance"], ["critGlobal", "#% increased Global Critical Strike Chance"], ["critMulti", "+#% to Global Critical Strike Multiplier"]],
    [["dot", "+#% to Damage over Time Multiplier"], ["fireDot", "+#% to Fire Damage over Time Multiplier"], ["coldDot", "+#% to Cold Damage over Time Multiplier"], ["chaosDot", "+#% to Chaos Damage over Time Multiplier"], ["physDot", "+#% to Physical Damage over Time Multiplier"]],
    [["gems", "+# to Level of Socketed Gems"], ["fireGems", "+# to Level of Socketed Fire Gems"], ["coldGems", "+# to Level of Socketed Cold Gems"], ["lightningGems", "+# to Level of Socketed Lightning Gems"], ["chaosGems", "+# to Level of Socketed Chaos Gems"], ["bowGems", "+# to Level of Socketed Bow Gems"], ["meleeGems", "+# to Level of Socketed Melee Gems"]],
    [["spellLevels", "+# to Level of all Spell Skill Gems"], ["fireSpells", "+# to Level of all Fire Spell Skill Gems"], ["coldSpells", "+# to Level of all Cold Spell Skill Gems"], ["lightningSpells", "+# to Level of all Lightning Spell Skill Gems"], ["chaosSpells", "+# to Level of all Chaos Spell Skill Gems"], ["physSpells", "+# to Level of all Physical Spell Skill Gems"], ["minionLevels", "+# to Level of all Minion Skill Gems"]],
  ],
  poe2: [
    [["life", "+# to maximum Life"], ["mana", "+# to maximum Mana"], ["es", "+# to maximum Energy Shield"], ["spirit", "+# to Spirit"]],
    [["fireRes", "+#% to Fire Resistance"], ["coldRes", "+#% to Cold Resistance"], ["lightningRes", "+#% to Lightning Resistance"], ["chaosRes", "+#% to Chaos Resistance"], ["allRes", "+#% to all Elemental Resistances"]],
    [["str", "+# to Strength"], ["dex", "+# to Dexterity"], ["int", "+# to Intelligence"], ["allAttr", "+# to all Attributes"]],
    [["moveSpeed", "#% increased Movement Speed"], ["attackSpeed", "#% increased Attack Speed"], ["castSpeed", "#% increased Cast Speed"], ["rarity", "#% increased Rarity of Items found"]],
    [["physDamage", "#% increased Physical Damage"], ["addsPhys", "Adds # to # Physical Damage"], ["addsFire", "Adds # to # Fire Damage"], ["addsCold", "Adds # to # Cold Damage"], ["addsLightning", "Adds # to # Lightning Damage"]],
    [["spellDamage", "#% increased Spell Damage"], ["extraFire", "Gain #% of Damage as Extra Fire Damage"], ["extraCold", "Gain #% of Damage as Extra Cold Damage"], ["extraLightning", "Gain #% of Damage as Extra Lightning Damage"]],
    [["crit", "#% increased Critical Hit Chance"], ["critBonus", "#% increased Critical Damage Bonus"]],
    [["spellLevels", "+# to Level of all Spell Skills"], ["fireSpells", "+# to Level of all Fire Spell Skills"], ["coldSpells", "+# to Level of all Cold Spell Skills"], ["lightningSpells", "+# to Level of all Lightning Spell Skills"], ["chaosSpells", "+# to Level of all Chaos Spell Skills"], ["physSpells", "+# to Level of all Physical Spell Skills"]],
    [["minionLevels", "+# to Level of all Minion Skills"], ["meleeLevels", "+# to Level of all Melee Skills"], ["projectileLevels", "+# to Level of all Projectile Skills"]],
  ],
};

const INFLUENCE_TAG = /_(shaper|elder|crusader|eyrie|basilisk|adjudicator)$/;
const sellable = (m: Row) =>
  (m.domain === "item" || m.domain === "flask") &&
  (m.generation_type === "prefix" || m.generation_type === "suffix") &&
  (m.spawn_weights ?? []).some((w: Row) => w.weight > 0 && !INFLUENCE_TAG.test(String(w.tag)));
const NOT_FOR_SALE = new Set(["FishingRod", "HiddenItem"]);

function pieces(s: string, min = 2, max = 6): string[] {
  const out = new Set<string>();
  for (let len = min; len <= max; len++) for (let i = 0; i + len <= s.length; i++) out.add(s.slice(i, i + len));
  return [...out];
}

const UNSIGNED = /\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|\d+(?:\.\d+)?/g;
const signedTemplate = (line: string) => line.replace(UNSIGNED, "#").toLowerCase();

// Patterns hug the number at #index: the left part stops a minimum from matching the tail of a longer number.
function anchored(text: string, index: number, own: string[], foreign: string[], free: boolean): string | undefined {
  const parts = text.toLowerCase().split("#");
  const pre = parts[index];
  const post = parts[index + 1];
  const last = index + 1 === parts.length - 1;
  const lefts = [...[...pre].map((_, k) => escapeRegex(pre.slice(pre.length - 1 - k))), ...(index === 0 ? [`^${escapeRegex(pre)}`] : [])];
  if (free) lefts.unshift("");
  const lower = foreign.map((l) => l.toLowerCase()).filter((l) => /\d/.test(l));
  const first = (rights: string[], under = Infinity) => {
    const exprs = [...new Set(lefts.flatMap((l) => rights.map((r) => (l ? `${l}\\d+${r}` : `\\d${r}`))))].filter((e) => e.length < under);
    exprs.sort((a, b) => a.length - b.length);
    return exprs.find((expr) => {
      const re = new RegExp(expr, "i");
      return own.every((o) => re.test(o)) && !lower.some((f) => re.test(f));
    });
  };
  const single: string[] = [];
  const double: string[] = [];
  for (let k = 1; k <= post.length; k++) {
    const head = escapeRegex(post.slice(0, k));
    single.push(k === post.length && last ? `${head}$` : head);
    if (k > 6) continue;
    const tail = post.slice(k);
    for (const p of pieces(tail, 2, 8)) {
      single.push(`${head}.*${escapeRegex(p)}`);
      if (last && tail.endsWith(p)) single.push(`${head}.*${escapeRegex(p)}$`);
    }
    if (!last) continue;
    for (let n = 2; n <= 4; n++) {
      const end = tail.slice(tail.length - n);
      for (const p of pieces(tail.slice(0, tail.length - n), 2, 4)) double.push(`${head}.*${escapeRegex(p)}.*${escapeRegex(end)}$`);
    }
  }
  const best = first(single);
  return best && best.length <= 14 ? best : (first(double, best?.length ?? Infinity) ?? best);
}

function labelFrag(label: string, tail: RegExp, foreign: string[]): string {
  const lower = label.toLowerCase();
  for (let n = 2; n <= lower.length; n++) {
    const s = lower.slice(lower.length - n);
    if (/^[\s:]/.test(s)) continue;
    const frag = escapeRegex(s).replace(/ /g, ".");
    const re = new RegExp(frag + tail.source, "i");
    if (!foreign.some((l) => re.test(l))) return frag;
  }
  return escapeRegex(lower).replace(/ /g, ".");
}

function buildVendor(game: Game, dir: string): Omit<VendorData, "version"> {
  const strings = new Map(rows(readJson(join(dir, "tables", "ClientStrings.json"))).map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const s = strings.get(id);
    if (!s) throw new Error(`ClientStrings ${id} missing`);
    return s;
  };
  const csMaybe = (id: string) => strings.get(id);
  const words = rows(readJson(join(dir, "tables", "Words.json")));
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classRows = rows(readJson(join(dir, "tables", "ItemClasses.json")));
  const bases = rows(readJson(join(dir, "base_items.min.json"))).filter((b) => b.domain === "item" || b.domain === "flask");
  const mods = rows(readJson(join(dir, "mods.min.json"))).filter(sellable);

  const modLines = new Set<string>();
  for (const m of mods) for (const l of plain(String(m.text ?? "")).split("\n")) if (l.trim()) modLines.add(l.trim());
  for (const b of bases) for (const t of b.implicit_text ?? []) for (const l of plain(String(t)).split("\n")) if (l.trim()) modLines.add(l.trim());
  const affixNames = [...new Set(mods.map((m) => String(m.name ?? "")).filter(Boolean))];

  const classLabel = cs("ItemDisplayStringClass");
  const classLine = (name: string) => `${classLabel}: ${name}`;
  const sale = new Set(bases.filter((b) => b.release_state === "released" && !NOT_FOR_SALE.has(b.item_class)).map((b) => b.item_class as string));
  const forSale = classRows.filter((c) => sale.has(c.Id));
  const rarityLabel = cs("ItemDisplayStringRarity");
  const rarities = { normal: cs("ItemDisplayStringNormal"), magic: cs("ItemDisplayStringMagic"), rare: cs("ItemDisplayStringRare"), unique: cs("ItemDisplayStringUnique") };
  const rarityLines = Object.fromEntries(Object.entries(rarities).map(([k, v]) => [k, `${rarityLabel}: ${v}`])) as Record<keyof typeof rarities, string>;
  const props = ["ItemDisplayWeaponPhysicalDamage", "ItemDisplayWeaponElementalDamage", "ItemDisplayWeaponChaosDamage", "ItemDisplayWeaponFireDamage", "ItemDisplayWeaponColdDamage", "ItemDisplayWeaponLightningDamage", "ItemDisplayWeaponCriticalStrikeChance", "ItemDisplayWeaponAttacksPerSecond", "ItemDisplayWeaponRange", "ItemDisplayShieldBlockChance", "ItemDisplayArmourArmour", "ItemDisplayArmourEvasionRating", "ItemDisplayArmourEnergyShield", "ItemDisplayArmourWard", "ItemDisplayBeltCharmSlots", "ItemDisplaySpiritValue", "ItemDisplayStackSize"]
    .map(csMaybe)
    .filter((s): s is string => !!s);
  const levelWord = cs("Level");
  const requires = cs("ItemRequirementsLabel");
  const socketLabel = cs("ItemDisplayStringSockets");
  const itemLevelLabel = cs("ItemDisplayStringItemLevel");
  const qualityLabel = cs("Quality");
  const socketSample = game === "poe1" ? `${socketLabel}: R-G-B W` : `${socketLabel}: S S`;
  const granted = csMaybe("ItemDisplayGrantedSkill")?.replace(/<\w+>\{\{(.*)\}\}/, "$1").replace("{1}", "18").replace("{0}", "Skill");
  const background = [
    ...classRows.map((c) => classLine(String(c.Name))),
    ...Object.values(rarityLines),
    ...props.flatMap((p) => [`${p}: 25`, `${p}: 12-24`, `${p}: 5.00%`]),
    `${qualityLabel}: +20%`,
    ...["StrengthShort", "DexterityShort", "IntelligenceShort"].map(cs).flatMap((attr) => [`${requires}${levelWord} 12, 30 ${attr}`, `${attr}: 30`]),
    `${cs("ItemPopupRequirements")}:`,
    `${levelWord}: 12`,
    socketSample,
    `${itemLevelLabel}: 68`,
    `${cs("ItemDisplayStringNote")}: ~price 5 chaos`,
    cs("ItemPopupCorrupted"),
    cs("ItemPopupMirrored"),
    cs("ItemPopupUnidentified"),
    ...(granted ? [granted] : []),
    ...bases.map((b) => String(b.name)),
    ...affixNames,
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
  ];
  const corpus = new Corpus(background, wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX"));
  const allLines = [...modLines, ...corpus.lines];
  const stats = VENDOR_STATS[game].map((group) =>
    group.map(([id, text]) => {
      const k = text.toLowerCase();
      const loose = template(text.replace(/#/g, "0")).toLowerCase();
      const isOwn = (l: string) => signedTemplate(l) === k && !/\(-/.test(l);
      const isForeign = (l: string) => template(l).toLowerCase() !== loose;
      const own = [...modLines].filter(isOwn);
      if (!own.length) throw new Error(`${game} vendor stat ${id}: no mod has "${text}"`);
      const ownSamples = own.flatMap(samples);
      const foreignMods = [...modLines].filter(isForeign);
      const foreign = [...foreignMods.flatMap(samples), ...corpus.lines];
      const valid = (expr: string) => {
        const re = new RegExp(expr, "i");
        return ownSamples.every((o) => re.test(o)) && !foreign.some((f) => re.test(f)) && !corpus.straddles(expr).length;
      };
      const numbers = text.split("#").length - 1;
      const solved = corpus.solve(own[0], foreignMods, (l) => !isForeign(l)).fragment;
      const options = [valid(solved) ? solved : null, ...Array.from({ length: numbers }, (_, i) => anchored(text, i, ownSamples, foreign, true) ?? null)];
      const frag = options.filter((o): o is string => !!o).sort((a, b) => a.length - b.length)[0];
      if (!frag) throw new Error(`${game} vendor stat ${id}: no fragment`);
      const whole = numbers === 1 && !ownSamples.some((l) => /\d\.\d/.test(l));
      const bound = whole ? anchored(text, 0, ownSamples, foreign, false) : undefined;
      const at = bound?.indexOf("\\d+") ?? -1;
      return { id, text, frag, ...(bound && at >= 0 ? { min: [bound.slice(0, at), bound.slice(at + 3)] as [string, string] } : {}) };
    }),
  );

  const classForeign = allLines.filter((l) => !l.startsWith(`${classLabel}: `));
  const label = labelFrag(`${classLabel}:`, /.[a-z]/, classForeign);
  const head = `${label}.`;
  const classLines = classRows.map((c) => classLine(String(c.Name)).toLowerCase());
  const classes = forSale.map((c) => {
    const own = classLine(String(c.Name)).toLowerCase();
    const name = String(c.Name).toLowerCase();
    const options = [...[...name].map((_, n) => escapeRegex(name.slice(0, n + 1)).replace(/ /g, ".")), ...pieces(name, 2, 8).map((p) => `.*${escapeRegex(p).replace(/ /g, ".")}`)];
    options.sort((a, b) => a.length - b.length);
    const frag = options.find((o) => {
      const re = new RegExp(head + o, "i");
      return re.test(own) && !classLines.some((l) => l !== own && re.test(l)) && !classForeign.some((l) => re.test(l));
    });
    if (!frag) throw new Error(`${game} vendor class ${c.Id}: no fragment`);
    return { id: String(c.Id), name: String(c.Name), frag };
  });

  const fixed = Object.fromEntries(
    (["normal", "magic", "rare"] as const).map((r) => {
      const line = rarityLines[r];
      return [r, corpus.solve(line, [...modLines, ...background.filter((l) => l !== line)]).fragment];
    }),
  ) as VendorData["fixed"];

  const labels: VendorData["labels"] = {
    className: head,
    sockets: `${labelFrag(`${socketLabel}:`, /\s\S/, allLines.filter((l) => l !== socketSample))}`,
    quality: `${labelFrag(`${qualityLabel}:`, /.\+/, allLines.filter((l) => !l.startsWith(`${qualityLabel}:`)))}.\\+`,
  };
  if (game === "poe2") {
    labels.itemLevel = `${labelFrag(`${itemLevelLabel}:`, /.\d+$/, allLines.filter((l) => !l.startsWith(`${itemLevelLabel}:`)))}.`;
    labels.reqLevel = `${labelFrag(`${requires}${levelWord}`, /.\d+\b/, allLines.filter((l) => !l.startsWith(requires)))}.`;
  }

  const data: VendorData = { version: "", links: game === "poe1", stats, classes, labels, fixed };
  const probes = game === "poe1"
    ? [linkPick(2), linkPick(6), linkPick(3, 1, 1, 1), linkPick(4, 2, 0, 1), linkPick(3, 0, 0, 3)].map((p) => ({ ...emptyVendor(), links: [p] }))
    : [{ ...emptyVendor(), sockets: 1 }, { ...emptyVendor(), sockets: 2 }];
  probes.push({ ...emptyVendor(), sockets: game === "poe1" ? 6 : 3 }, { ...emptyVendor(), quality: 10 });
  if (game === "poe2") probes.push({ ...emptyVendor(), itemLevel: [70, null] }, { ...emptyVendor(), reqLevel: [10, 40] });
  for (const p of probes) {
    const body = compileVendor(data, p).query.replace(/^"|"$/g, "");
    const re = new RegExp(body, "i");
    const hit = allLines.find((l) => re.test(l) && l !== socketSample && !l.startsWith(`${qualityLabel}:`) && !l.startsWith(`${itemLevelLabel}:`) && !l.startsWith(requires));
    if (hit) throw new Error(`${game} vendor ${body} also hits "${hit}"`);
  }
  return { links: data.links, stats, classes, labels, fixed };
}

type AffixSpec = { page: string; domain: string; classes: string[]; baseTag: RegExp; extra: string[]; property: string; rarity: boolean; uses: boolean };

const AFFIX_PAGES: Record<Game, AffixSpec[]> = {
  poe1: [],
  poe2: [
    { page: "tablets", domain: "tablet", classes: ["TowerAugmentation"], baseTag: /^tower_augment_/, extra: ["ItemDescriptionPrecursorTablet"], property: "Tablet", rarity: true, uses: true },
    { page: "relics", domain: "sanctum_relic", classes: ["Relic"], baseTag: /_sanctum_relic$/, extra: ["ItemDescriptionSanctumRelic"], property: "SanctumMerchantItemTypeRelic", rarity: false, uses: false },
  ],
};

function sharedPieces(line: string, others: string[], valid: (expr: string) => boolean): string[] {
  const text = template(line).toLowerCase().replace(/#/g, "\u0000");
  const singles = pieces(text, 2, 10).filter((p) => /[a-z]/.test(p) && !p.includes("\u0000"));
  const lower = others.map((o) => o.toLowerCase());
  const shared = singles.filter((p) => lower.every((o) => o.includes(p))).sort((a, b) => a.length - b.length);
  const single = shared.map(escapeRegex).find(valid);
  if (single) return [single];
  const short = shared.filter((p) => p.length <= 5);
  const pairs: string[] = [];
  for (const a of short) for (const b of short) {
    const i = text.indexOf(a);
    if (i >= 0 && text.indexOf(b, i + a.length) >= 0) pairs.push(`${escapeRegex(a)}.*${escapeRegex(b)}`);
  }
  return [...new Set(pairs)].sort((x, y) => x.length - y.length).filter((e) => e.length <= 16).slice(0, 4000).filter(valid).slice(0, 1);
}

function rollsOn(mod: Row, tags: string[]): boolean {
  for (const w of mod.spawn_weights ?? []) if (tags.includes(String(w.tag).trim())) return w.weight > 0;
  return false;
}

function buildAffix(game: Game, dir: string, spec: AffixSpec): Omit<AffixData, "version"> {
  const strings = new Map(rows(readJson(join(dir, "tables", "ClientStrings.json"))).map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const v = strings.get(id);
    if (!v) throw new Error(`ClientStrings ${id} missing`);
    return v;
  };
  const words = rows(readJson(join(dir, "tables", "Words.json")));
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classRows = rows(readJson(join(dir, "tables", "ItemClasses.json")));
  const bases = rows(readJson(join(dir, "base_items.min.json"))).filter((b) => spec.classes.includes(b.item_class) && b.release_state === "released");
  const all = rows(readJson(join(dir, "mods.min.json"))).filter((m) => m.domain === spec.domain);
  const linesOf = (text: unknown) => plain(String(text ?? "")).split("\n").map((l) => l.trim()).filter(Boolean);

  const stats = new StatText(dir);
  const rolling = all.filter((m) => (m.generation_type === "prefix" || m.generation_type === "suffix") && bases.some((b) => rollsOn(m, b.tags)));
  const groups = new Map<string, { affix: "prefix" | "suffix"; ids: string[]; texts: string[][]; alt: Map<string, string>; on: Set<string> }>();
  for (const m of rolling) {
    const lines = linesOf(m.text);
    if (!lines.length) continue;
    const key = lines.map(template).join("\n").toLowerCase();
    const g = groups.get(key) ?? { affix: m.generation_type, ids: [], texts: [], alt: new Map<string, string>(), on: new Set<string>() };
    g.ids.push(m.id);
    g.texts.push(lines);
    for (const l of stats.alternates(m)) if (!g.alt.has(template(l).toLowerCase())) g.alt.set(template(l).toLowerCase(), l);
    for (const b of bases) if (rollsOn(m, b.tags)) g.on.add(String(b.id));
    groups.set(key, g);
  }

  const implicitLines = bases.flatMap((b) => (b.implicit_text ?? []).flatMap(linesOf));
  const fixedLines = all.filter((m) => !rolling.includes(m)).flatMap((m) => [...linesOf(m.text), ...stats.alternates(m)]);
  const rarityLabel = cs("ItemDisplayStringRarity");
  const rarities = { normal: cs("ItemDisplayStringNormal"), magic: cs("ItemDisplayStringMagic"), rare: cs("ItemDisplayStringRare"), unique: cs("ItemDisplayStringUnique") };
  const rarityLines = Object.fromEntries(Object.entries(rarities).map(([k, v]) => [k, `${rarityLabel}: ${v}`])) as Record<keyof typeof rarities, string>;
  const className = String(classRows.find((c) => c.Id === spec.classes[0])!.Name);
  const usesLabel = cs("AtlasModUsesRemainingPlural");
  const background = [
    `${cs("ItemDisplayStringClass")}: ${className}`,
    className,
    strings.get(spec.property) ?? spec.property,
    ...Object.values(rarityLines),
    `${cs("ItemDisplayStringItemLevel")}: 80`,
    `${cs("ItemDisplayStringNote")}: ~price 5 exalted`,
    cs("ItemPopupCorrupted"),
    cs("ItemPopupMirrored"),
    cs("ItemPopupUnidentified"),
    ...spec.extra.map(cs),
    ...bases.map((b) => String(b.name)),
    ...implicitLines,
    ...fixedLines,
    ...all.map((m) => String(m.name ?? "")).filter(Boolean),
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
    ...wordsOf("UNIQUE_ITEM"),
  ];
  const corpus = new Corpus(background, wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX"));

  const list = [...groups.values()].map((g) => ({ ...g, id: g.ids.sort()[0], text: mergedText(g.texts), alts: [...g.alt.values()] }));
  const groupLines = (g: (typeof list)[number]) => [...g.texts.flat(), ...g.alts];
  const mods: AffixMod[] = list.map((g, gi) => {
    const otherLines = list.flatMap((o, oi) => (oi === gi ? [] : groupLines(o)));
    const ownSamples = g.texts.flat().flatMap(samples);
    const altSamples = g.text.length === 1 ? g.alts.flatMap(samples) : [];
    const mine = new Set([...g.text, ...g.alts].map((l) => template(l).toLowerCase()));
    const foreign = [...otherLines.flatMap(samples), ...corpus.lines].filter((l) => !mine.has(template(l).toLowerCase()));
    const clean = (expr: string) => {
      const re = new RegExp(expr, "i");
      return !foreign.some((f) => re.test(f)) && !corpus.straddles(expr).length;
    };
    const hitsAll = (expr: string, need: string[]) => {
      const re = new RegExp(expr, "i");
      return need.every((x) => re.test(x));
    };
    const hitsText = (expr: string) => {
      const re = new RegExp(expr, "i");
      return g.texts.every((t) => t.some((l) => samples(l).every((x) => re.test(x))));
    };
    const shortest = (lines: string[][], ok: (expr: string) => boolean) => {
      const options: string[] = [];
      lines[0].forEach((line, li) => {
        const own = lines.map((t) => t[li]).flatMap(samples);
        const solved = corpus.solve(line, otherLines).fragment;
        if (ok(solved)) options.push(solved);
        const shape = line.replace(UNSIGNED, "#");
        for (let i = 0; i < shape.split("#").length - 1; i++) {
          const a = anchored(shape, i, own, foreign, true);
          if (a && ok(a)) options.push(a);
        }
      });
      return options.sort((a, b) => a.length - b.length)[0];
    };
    const both = (expr: string) => hitsText(expr) && hitsAll(expr, altSamples) && clean(expr);
    const joint = [...(altSamples.length ? sharedPieces(g.text[0], altSamples, both) : []), shortest(g.texts, both)].filter((x): x is string => !!x).sort((a, b) => a.length - b.length)[0];
    const main = joint ?? shortest(g.texts, (e) => hitsText(e) && clean(e));
    const side = joint || !altSamples.length ? undefined : shortest(g.alts.map((l) => [l]), (e) => hitsAll(e, altSamples) && clean(e));
    const frag = joint ?? (main && side ? `(${main}|${side})` : undefined);
    if (!frag) throw new Error(`${game} ${spec.page} ${g.id}: no fragment`);
    const shape = g.text[0].replace(UNSIGNED, "#");
    const whole = g.text.length === 1 && shape.split("#").length === 2 && g.text[0].includes("(") && !ownSamples.some((l) => /\d\.\d/.test(l));
    const bound = whole ? anchored(shape, 0, ownSamples, foreign, false) : undefined;
    const at = bound?.indexOf("\\d+") ?? -1;
    const on = g.on.size === bases.length ? undefined : bases.map((b) => String(b.id)).filter((id) => g.on.has(id));
    return { id: g.id, affix: g.affix, text: g.text, ...(g.alts.length ? { alt: g.alts } : {}), frag, ...(bound && at >= 0 ? { min: [bound.slice(0, at), bound.slice(at + 3)] as [string, string] } : {}), ...(on ? { on } : {}) };
  });
  const sortKey = (m: AffixMod) => m.text[0].replace(/^[^A-Za-z]+/, "");
  mods.sort((a, b) => (a.affix === b.affix ? sortKey(a).localeCompare(sortKey(b)) : a.affix === "prefix" ? -1 : 1));

  const affixNames = (kind: string) => [...new Set(rolling.filter((m) => m.generation_type === kind).map((m) => String(m.name ?? "")).filter(Boolean))];
  const [prefixNames, suffixNames] = [affixNames("prefix"), affixNames("suffix")];
  const magicNames = (name: string) => [name, ...prefixNames.map((p) => `${p} ${name}`), ...suffixNames.map((x) => `${name} ${x}`), ...prefixNames.flatMap((p) => suffixNames.map((x) => `${p} ${name} ${x}`))];
  const baseList = bases.map((b) => {
    const id = String(b.id);
    const name = String(b.name);
    const exclusive = (g: (typeof list)[number]) => g.on.size === 1 && g.on.has(id);
    const own = new Set([...(b.implicit_text ?? []).flatMap(linesOf), ...list.filter(exclusive).flatMap(groupLines)].flatMap(samples));
    const elsewhere = [...bases.filter((o) => o !== b).flatMap((o) => [...magicNames(String(o.name)), ...(o.implicit_text ?? []).flatMap(linesOf)]), ...list.filter((g) => !exclusive(g)).flatMap(groupLines)].flatMap(samples);
    const foreign = [...elsewhere, ...corpus.lines.filter((l) => !own.has(l) && l !== name)].filter((l) => !own.has(l)).map((l) => l.toLowerCase());
    const mine = magicNames(name).map((l) => l.toLowerCase());
    const lower = name.toLowerCase();
    const singles = pieces(lower, 2, 10).filter((p) => /[a-z]/.test(p)).map(escapeRegex);
    const short = pieces(lower, 2, 5).filter((p) => /[a-z]/.test(p));
    const pairs = short.flatMap((a) => short.filter((x) => lower.indexOf(x, lower.indexOf(a) + a.length) >= 0).map((x) => `${escapeRegex(a)}.*${escapeRegex(x)}`));
    const frag = [...new Set([...singles, ...pairs])]
      .sort((x, y) => x.length - y.length)
      .find((expr) => {
        const re = new RegExp(expr, "i");
        return mine.every((l) => re.test(l)) && !foreign.some((l) => re.test(l)) && !corpus.straddles(expr).length;
      });
    if (!frag) throw new Error(`${game} ${spec.page} base ${name}: no fragment`);
    return { id, name, frag };
  });

  const fixed = spec.rarity
    ? (Object.fromEntries(
        (["normal", "magic", "rare"] as const).map((r) => {
          const line = rarityLines[r];
          return [r, corpus.solve(line, [...list.flatMap((g) => g.texts.flat()), ...background.filter((l) => l !== line)]).fragment];
        }),
      ) as AffixData["fixed"])
    : undefined;

  let uses: [string, string] | undefined;
  if (spec.uses) {
    const word = usesLabel.replace("{0}", "").trim().toLowerCase();
    const allLines = [...list.flatMap((g) => g.texts.flat()).flatMap(samples), ...corpus.lines];
    const own = allLines.filter((l) => /^\d+ uses? /i.test(l));
    for (let n = 1; n <= word.length && !uses; n++) {
      const tail = ` ${escapeRegex(word.slice(0, n))}`;
      const re = new RegExp(`^\\d+${tail}`, "i");
      if (own.every((l) => re.test(l) || / use /.test(l)) && !allLines.filter((l) => !own.includes(l)).some((l) => re.test(l))) uses = ["^", tail];
    }
    if (!uses) throw new Error(`${game} ${spec.page}: no uses fragment`);
  }

  const data: AffixData = { version: "", className, bases: baseList, mods, ...(fixed ? { fixed } : {}), ...(uses ? { uses } : {}) };
  const allLines = [...list.flatMap((g) => g.texts.flat()).flatMap(samples), ...corpus.lines];
  for (const b of baseList) {
    const body = compileAffix(data, { ...emptyAffix(), bases: [b.id] }).query.replace(/^"|"$/g, "");
    const re = new RegExp(body, "i");
    const hit = allLines.find((l) => re.test(l) && !isOwnBase(b.id, l));
    if (hit) throw new Error(`${game} ${spec.page} base ${b.id} ${body} also hits "${hit}"`);
  }
  function isOwnBase(id: string, l: string) {
    const b = bases.find((x) => String(x.id) === id)!;
    return samples(String(b.name)).includes(l) || (b.implicit_text ?? []).flatMap(linesOf).flatMap(samples).includes(l) || list.some((g) => g.on.size === 1 && g.on.has(id) && groupLines(g).flatMap(samples).includes(l));
  }
  return data;
}

function buildChaos(game: Game, dir: string): Omit<ChaosData, "version"> {
  const strings = new Map(rows(readJson(join(dir, "tables", "ClientStrings.json"))).map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const v = strings.get(id);
    if (!v) throw new Error(`ClientStrings ${id} missing`);
    return v;
  };
  const words = rows(readJson(join(dir, "tables", "Words.json")));
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classes = new Map(rows(readJson(join(dir, "tables", "ItemClasses.json"))).map((c) => [c.Id as string, String(c.Name)]));
  const bases = rows(readJson(join(dir, "base_items.min.json"))).filter((b) => b.release_state === "released");
  const base = bases.find((b) => b.id === "Metadata/Items/Ultimatum/ItemisedTrial");
  if (!base) throw new Error(`${game} chaos: no Inscribed Ultimatum base`);
  const lengths = rows(readJson(join(dir, "tables", "UltimatumTrialLength.json")))
    .map((r) => ({ length: Number(r.Length), minLevel: Number(r.MinAreaLevel) }))
    .sort((a, b) => a.length - b.length);
  const levelLabel = cs("UltimatumItemisedTrialLevel");
  const trialsLabel = cs("ItemDisplayUltimatumRooms");
  const fateWords = (["Cowardly", "Deadly", "Victorious"] as const).map((k) => ({ id: k.toLowerCase(), name: cs(`ItemDisplayUltimatumBossHint${k}`) }));
  const name = String(base.name);
  const ownLines = [
    `${cs("ItemDisplayStringClass")}: ${classes.get(base.item_class)}`,
    `${cs("ItemDisplayStringRarity")}: ${cs("ItemDisplayStringNormal")}`,
    name,
    ...Array.from({ length: 100 }, (_, i) => `${levelLabel}: ${i + 1}`),
    ...lengths.map((l) => `${trialsLabel}: ${l.length}`),
    ...fateWords.map((f) => f.name),
    ...Array.from({ length: 100 }, (_, i) => `${cs("ItemDisplayStringItemLevel")}: ${i + 1}`),
    cs("ItemFunctionUltimatumKey"),
  ];
  const numbered = (label: string) => {
    const foreign = ownLines.filter((l) => !l.startsWith(`${label}: `));
    const frag = labelFrag(label, /: \d+$/, foreign);
    return [`${frag}: `, "$"] as [string, string];
  };
  const level = numbered(levelLabel);
  const trials = numbered(trialsLabel);
  const small = new Corpus(ownLines, [], []);
  const fates = fateWords.map((f) => ({ ...f, frag: small.solve(f.name, []).fragment }));
  const mods = rows(readJson(join(dir, "mods.min.json"))).flatMap((m) => plain(String(m.text ?? "")).split("\n")).map((l) => l.trim()).filter(Boolean);
  const background = [
    ...bases.map((b) => String(b.name)).filter((n) => n !== name),
    ...[...classes.values()],
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
    ...wordsOf("UNIQUE_ITEM"),
    ...[...strings].filter(([id]) => /^Item(Function|Description|Display|Popup)/.test(id)).map(([, v]) => v).filter((v) => v.length < 200 && !v.includes(name)),
  ];
  const corpus = new Corpus(background, wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX"));
  const baseFrag = corpus.solve(name, mods.filter((l) => !l.includes(name))).fragment;
  return { base: baseFrag, name, level, trials, lengths: lengths.map((l) => ({ length: l.length, minLevel: l.minLevel })), fates };
}

const ROMAN = ["", "I", "II", "III", "IV", "V"];
const REWARD_KINDS: Record<number, string> = { 1: "currency", 2: "cards", 3: "mirror" };

function buildUltimatum(game: Game, dir: string, otherItems: string[] | null): { data?: Omit<UltimatumData, "version">; lines: string[] } {
  const table = (name: string) => rows(readJson(join(dir, "tables", `${name}.json`)));
  const strings = new Map(table("ClientStrings").map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const v = strings.get(id);
    if (!v) throw new Error(`ClientStrings ${id} missing`);
    return v;
  };
  const fill = (id: string, ...args: string[]) => cs(id).replace(/\{(\d)\}/g, (_m, i) => args[Number(i)] ?? "");
  const words = table("Words");
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classes = new Map(table("ItemClasses").map((c) => [c.Id as string, String(c.Name)]));
  const bases = rows(readJson(join(dir, "base_items.min.json"))).filter((b) => b.release_state === "released");
  const baseName = new Map(bases.map((b) => [String(b.id), String(b.name)]));
  const base = bases.find((b) => b.id === "Metadata/Items/Ultimatum/ItemisedTrial");
  if (!base) throw new Error(`${game} ultimatum: no Inscribed Ultimatum base`);
  const name = String(base.name);
  const mods = rows(readJson(join(dir, "mods.min.json")));
  const modText = new Map(mods.map((m) => [String(m.id), plain(String(m.text ?? "")).split("\n").map((l) => l.trim()).filter(Boolean)]));
  const uniques = wordsOf("UNIQUE_ITEM");
  const cards = bases.filter((b) => b.item_class === "DivinationCard").map((b) => String(b.name));

  const challenges = table("UltimatumEncounterTypes").filter((t) => t.InscribedAchievement).map((t) => ({ id: String(t.Id), name: String(t.Name) }));
  const rewardRows = table("UltimatumItemisedRewards");
  const rewards = Object.entries(REWARD_KINDS).map(([type, id]) => {
    const row = rewardRows.find((r) => r.RewardType === Number(type) && r.RewardText);
    if (!row) throw new Error(`${game} ultimatum: no reward of type ${type}`);
    return { id, name: String(row.RewardText), sacrifice: String(row.SacrificeText ?? "") };
  });
  const sacrificeAmounts = new Map<string, Set<number>>();
  for (const r of rewardRows.filter((x) => x.RewardType === 1 && x.SacrificeItem?.Id)) {
    const id = String(r.SacrificeItem.Id);
    (sacrificeAmounts.get(id) ?? sacrificeAmounts.set(id, new Set()).get(id)!).add(Number(r.SacrificeAmount));
  }
  const sacrifices = [...sacrificeAmounts].map(([id, amounts]) => ({ id, name: baseName.get(id) ?? id, amounts: [...amounts].sort((a, b) => a - b) }));
  const sacrificeLine = (item: string, n?: number) => (n ? fill("UltimatumItemisedTrialItemRequirementQuantity", item, `x${n}`) : fill("UltimatumItemisedTrialItemRequirement", item));
  const rewardLine = (text: string) => fill("UltimatumItemisedTrialReward", text);
  const modRows = table("UltimatumModifiers");
  const trialLines = [...new Set(rewardRows.flatMap((r) => (r.TrialMods?.Ids ?? []).flatMap((m: string) => modText.get(m) ?? [])))];

  const families = new Map<string, { name: string; tiers: Map<number, { id: string; name: string; text: string }> }>();
  for (const m of modRows.filter((x) => String(x.Name ?? "").trim())) {
    const tier = Number(m.Tier) || 1;
    const nm = String(m.Name);
    const familyName = nm.endsWith(` ${ROMAN[tier]}`) ? nm.slice(0, -ROMAN[tier].length - 1) : nm;
    const f = families.get(familyName) ?? families.set(familyName, { name: familyName, tiers: new Map() }).get(familyName)!;
    if (!f.tiers.has(tier)) f.tiers.set(tier, { id: String(m.Id), name: nm, text: plain(String(m.Description ?? "")) });
  }

  const levelLabel = cs("UltimatumItemisedTrialLevel");
  const lines = [
    `${cs("ItemDisplayStringClass")}: ${classes.get(base.item_class)}`,
    `${cs("ItemDisplayStringRarity")}: ${cs("ItemDisplayStringCurrency")}`,
    name,
    ...challenges.map((c) => `${cs("UltimatumItemisedTrialEncounter")}: ${c.name}`),
    ...Array.from({ length: 100 }, (_, i) => `${levelLabel}: ${i + 1}`),
    ...sacrifices.flatMap((x) => x.amounts.map((n) => sacrificeLine(x.name, n))),
    ...cards.flatMap((c) => Array.from({ length: 10 }, (_, i) => sacrificeLine(c, i + 1))),
    ...uniques.flatMap((u) => [sacrificeLine(u), rewardLine(u)]),
    ...rewards.flatMap((r) => [rewardLine(r.name), ...(r.sacrifice ? [sacrificeLine(r.sacrifice)] : [])]),
    ...[...families.values()].flatMap((f) => [...f.tiers.values()].map((t) => t.name)),
    ...trialLines,
    ...Array.from({ length: 100 }, (_, i) => `${cs("ItemDisplayStringItemLevel")}: ${i + 1}`),
    cs("UltimatumItemisedTrialDescriptionText"),
  ];
  if (!otherItems) return { lines };
  const lower = [...new Set(lines)].map((l) => [l, l.toLowerCase()] as const);
  const solve = (template: string, own: string[], isOwn: (l: string) => boolean) => {
    const foreign = lower.filter(([l]) => !isOwn(l)).map(([l]) => l);
    const solved = solveShortestFragment(template, own, foreign).fragment;
    const re = new RegExp(solved, "i");
    if (!own.every((l) => re.test(l)) || foreign.some((l) => re.test(l))) throw new Error(`${game} ultimatum: no fragment for ${template}: ${solved} hits ${foreign.find((l) => re.test(l))}`);
    return solved;
  };
  const challengeLine = (c: { name: string }) => `${cs("UltimatumItemisedTrialEncounter")}: ${c.name}`;
  const outChallenges = challenges.map((c) => ({ ...c, frag: solve(challengeLine(c), [challengeLine(c)], (l) => l === challengeLine(c)) }));
  const outRewards = rewards.map((r) => {
    const own = new Set([rewardLine(r.name), ...(r.sacrifice ? [sacrificeLine(r.sacrifice)] : [])]);
    if (r.id === "currency") for (const x of sacrifices) for (const n of x.amounts) own.add(sacrificeLine(x.name, n));
    if (r.id === "cards") for (const c of cards) for (let i = 1; i <= 10; i++) own.add(sacrificeLine(c, i));
    return { id: r.id, name: r.name, frag: solve(rewardLine(r.name), [rewardLine(r.name)], (l) => own.has(l)) };
  });
  const outSacrifices = sacrifices.map((x) => {
    const own = x.amounts.map((n) => sacrificeLine(x.name, n));
    return { id: x.id, name: x.name, frag: solve(sacrificeLine(x.name, x.amounts[0]), own, (l) => own.includes(l)) };
  });
  const outFamilies: UltimatumFamily[] = [...families.values()].map((f) => {
    const tiers = [...f.tiers].sort((a, b) => a[0] - b[0]).map(([tier, t]) => ({ id: t.id, tier, name: t.name, text: t.text, frag: solve(t.name, [t.name], (l) => l === t.name) }));
    const names = tiers.map((t) => t.name);
    return { id: tiers[0].id, name: f.name, frag: tiers.length > 1 ? solve(f.name, names, (l) => names.includes(l)) : tiers[0].frag, tiers };
  });
  outFamilies.sort((a, b) => a.name.localeCompare(b.name));
  const ownLevel = (l: string) => l.startsWith(`${levelLabel}: `);
  const levelFrag = labelFrag(levelLabel, /: \d+$/, lines.filter((l) => !ownLevel(l)));
  // A unique reward names a random unique, so its item is the one whose sacrifice has no amount and is not the mirror's.
  const sacrificeLabel = sacrificeLine("").replace(/:\s*$/, "");
  const sacrificeFrag = labelFrag(sacrificeLabel, /: /, lines.filter((l) => !l.startsWith(`${sacrificeLabel}: `)));
  const mirror = rewards.find((r) => r.id === "mirror")!.sacrifice.toLowerCase();
  const mirrorStart = [...mirror].map((_, i) => mirror.slice(0, i + 1)).find((p) => p.length >= 3 && !uniques.some((u) => u.toLowerCase().startsWith(p)))!;
  const unique = `${sacrificeFrag}: (?!.* x\\d|${escapeRegex(mirrorStart)})`;
  const uniqueRe = new RegExp(unique, "i");
  const uniqueOwn = uniques.map((u) => sacrificeLine(u));
  const uniqueHit = lines.find((l) => uniqueRe.test(l) !== uniqueOwn.includes(l));
  if (uniqueHit !== undefined) throw new Error(`${game} ultimatum: unique fragment ${unique} is wrong for ${uniqueHit}`);

  const background = [
    ...bases.map((b) => String(b.name)).filter((n) => n !== name),
    ...[...classes.values()],
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
    ...uniques,
    ...otherItems,
  ];
  const corpus = new Corpus(background, wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX"));
  const modLines = [...modText.values()].flat().filter((l) => !l.includes(name));
  const data = {
    base: corpus.solve(name, modLines).fragment,
    level: [`${levelFrag}: `, "$"] as [string, string],
    unique,
    challenges: outChallenges,
    rewards: outRewards,
    sacrifices: outSacrifices,
    families: outFamilies,
  };
  return { data, lines };
}

function solveLines(corpus: Corpus, line: string, own: string[], isOwn: (l: string) => boolean, extra: string[] = []): string {
  const tmpl = template(line).replace(/#/g, "(0-0)");
  const foreign = [...new Set([...extra.flatMap(samples), ...corpus.lines])].filter((l) => !isOwn(l));
  let frag = solveShortestFragment(tmpl, own, foreign).fragment;
  for (let i = 0; i < 4; i++) {
    const hit = corpus.straddles(frag);
    if (!hit.length) break;
    foreign.push(...hit);
    frag = solveShortestFragment(tmpl, own, foreign).fragment;
  }
  const wrong = (expr: string) => {
    const re = new RegExp(expr, "i");
    return own.find((l) => !re.test(l)) ?? foreign.find((l) => re.test(l)) ?? corpus.straddles(expr)[0];
  };
  const bad = wrong(frag);
  if (bad === undefined) return frag;
  const whole = `^${escapeRegex(line.toLowerCase())}$`;
  if (own.length === 1 && wrong(whole) === undefined) return whole;
  throw new Error(`no fragment for ${line}: ${frag} is wrong for ${bad}; ${whole} is wrong for ${wrong(whole)}`);
}

function buildHeist(game: Game, dir: string, otherItems: string[] | null): { data?: Omit<HeistData, "version">; lines: string[] } {
  const table = (name: string) => rows(readJson(join(dir, "tables", `${name}.json`)));
  const strings = new Map(table("ClientStrings").map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const v = strings.get(id);
    if (!v) throw new Error(`ClientStrings ${id} missing`);
    return v;
  };
  const fill = (id: string, ...args: (string | number)[]) => cs(id).replace(/\{(\d)\}/g, (_m, i) => String(args[Number(i)] ?? ""));
  const words = table("Words");
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classes = new Map(table("ItemClasses").map((c) => [c.Id as string, String(c.Name)]));
  const allBases = rows(readJson(join(dir, "base_items.min.json")));
  const baseName = new Map(allBases.map((b) => [String(b.id), String(b.name)]));
  const bases = allBases.filter((b) => b.release_state === "released");
  const mods = rows(readJson(join(dir, "mods.min.json")));
  const modLinesOf = (list: Row[]) => [...new Set(list.flatMap((m) => plain(String(m.text ?? "")).split("\n").map((l) => l.trim()).filter(Boolean)))];
  const heistMods = mods.filter((m) => m.domain === "heist_area");
  const enchants = modLinesOf(mods.filter((m) => m.domain !== "heist_area" && /^Heist(Blueprint|Contract)/.test(String(m.id))));
  const prefixes = [...new Set(heistMods.filter((m) => m.generation_type === "prefix" && m.name).map((m) => String(m.name)))];
  const suffixes = [...new Set(heistMods.filter((m) => m.generation_type === "suffix" && m.name).map((m) => String(m.name)))];

  const TYPES = [
    { id: "contract", cls: "HeistContract", descr: "ItemDescriptionHeistContract" },
    { id: "blueprint", cls: "HeistBlueprint", descr: "ItemDescriptionHeistBlueprint" },
  ];
  const classLine = (cls: string) => `${cs("ItemDisplayStringClass")}: ${classes.get(cls)}`;
  const typeLines = new Map(
    TYPES.map((t) => {
      const names = bases.filter((b) => b.item_class === t.cls).map((b) => String(b.name));
      if (!names.length) throw new Error(`${game} heist: no ${t.cls} bases`);
      const magic = names.flatMap((n) => [...prefixes.map((p) => `${p} ${n}`), ...suffixes.map((x) => `${n} ${x}`)]);
      return [t.id, [classLine(t.cls), ...names, ...magic, cs(t.descr)]];
    }),
  );

  const jobs = table("HeistJobs").map((j) => ({ id: String(j.Id), name: String(j.Name) }));
  const maxJob = Math.max(...table("HeistJobsExperiencePerLevel").map((r) => Number(r.Tier) || 0));
  const objectives = table("HeistObjectives");
  const clients = [...new Set(objectives.map((o) => String(o.Client ?? "")).filter(Boolean))];
  const targets = [...new Set(objectives.map((o) => baseName.get(String(o.BaseItemType?.Id)) ?? "").filter(Boolean))];
  const tiers = table("HeistObjectiveValueDescriptions").filter((t) => t.Description).map((t) => ({ id: `t${t.Tier}`, name: String(t.Description) }));
  const flavourOf = new Map(table("FlavourText").map((f) => [String(f.Id), plain(String(f.Text ?? ""))]));
  const baseRows = new Map(table("BaseItemTypes").map((b) => [String(b.Id), b]));
  const flavour = objectives.flatMap((o) => {
    const key = baseRows.get(String(o.BaseItemType?.Id))?.FlavourTextKey?.Id;
    return key ? (flavourOf.get(String(key)) ?? "").split(/\r?\n/).map((l) => l.trim()).filter(Boolean) : [];
  });
  const rogues = table("HeistNPCs")
    .filter((n) => n.Equip_AchievementItemsKeys?.Ids?.length && n.SkillLevel_HeistJobsKeys?.Ids?.length)
    .map((n) => {
      const keys: string[] = n.SkillLevel_HeistJobsKeys.Ids;
      const levels: number[] = n.SkillLevel_Values ?? [];
      if (keys.length !== levels.length || keys.some((k) => !jobs.some((j) => j.id === k))) throw new Error(`${game} heist: bad rogue jobs for ${n.Name}`);
      return { id: String(n.NPCsKey?.Id ?? n.Name).split("/").pop()!, name: String(n.Name).split(",")[0].trim(), jobs: Object.fromEntries(keys.map((k, i) => [k, levels[i]])) };
    });

  const rarity = (id: string) => `${cs("ItemDisplayStringRarity")}: ${cs(id)}`;
  const levelLabel = cs("ItemDisplayHeistContractLevel");
  const jobLine = (job: string, n: number) => fill("ItemDisplayHeistContractJob", n, job);
  const targetLine = (target: string, tier: string) => fill("ItemDisplayHeistContractObjectiveWithValue", target, tier);
  const revealed = (id: string, max: number) => Array.from({ length: max }, (_, b) => Array.from({ length: b + 2 }, (_, a) => `${cs(id)}: ${a}/${b + 1}`)).flat();
  const heistLines = [
    ...["ItemDisplayStringNormal", "ItemDisplayStringMagic", "ItemDisplayStringRare", "ItemDisplayStringUnique"].map(rarity),
    ...[...typeLines.values()].flat(),
    ...clients.map((c) => `${cs("ItemDisplayHeistClient")}: ${c}`),
    ...targets.flatMap((t) => tiers.map((tier) => targetLine(t, tier.name))),
    ...Array.from({ length: 100 }, (_, i) => `${levelLabel}: ${i + 1}`),
    ...revealed("ItemDisplayHeistBlueprintWings", 6),
    ...revealed("ItemDisplayHeistBlueprintEscapeRooms", 12),
    ...revealed("ItemDisplayHeistBlueprintRewardRooms", 40),
    ...jobs.flatMap((j) => Array.from({ length: maxJob }, (_, i) => jobLine(j.name, i + 1))),
    ...["ItemDisplayMapRarityIncrease", "ItemDisplayHeistAlertLevelReduction", "ItemDisplayHeistLockdownTimeIncrease", "ItemDisplayHeistMaxReinforcements"].flatMap((id) => [10, 25, 74].map((n) => `${cs(id)}: +${n}% (augmented)`)),
    ...Array.from({ length: 100 }, (_, i) => `${cs("ItemDisplayStringItemLevel")}: ${i + 1}`),
    ...modLinesOf(heistMods),
    ...enchants.flatMap((l) => [l, `${l} (enchant)`]),
    ...flavour,
    cs("ItemPopupUnidentified"),
    cs("ItemPopupCorrupted"),
    `${cs("ItemDisplayStringNote")}: ~price 5 chaos`,
  ];
  if (!otherItems) return { lines: heistLines };
  const rare = [wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX")] as const;
  const heist = new Corpus(heistLines, ...rare);
  const world = new Corpus(
    [...heistLines, ...[...classes.values()].map((c) => `${cs("ItemDisplayStringClass")}: ${c}`), ...bases.map((b) => String(b.name)), ...wordsOf("UNIQUE_ITEM"), ...rare.flat(), ...otherItems],
    ...rare,
  );
  const everyMod = modLinesOf(mods);

  const outTypes = TYPES.map((t) => {
    const own = new Set(typeLines.get(t.id)!);
    return { id: t.id, name: classes.get(t.cls)!, frag: solveLines(world, classLine(t.cls), [classLine(t.cls)], (l) => own.has(l), everyMod) };
  });
  const outJobs = jobs.map((j) => {
    const own = Array.from({ length: maxJob }, (_, i) => jobLine(j.name, i + 1));
    return { ...j, frag: solveLines(heist, own[0], own, (l) => own.includes(l)) };
  });
  const outValues = tiers.map((tier) => {
    const own = targets.map((t) => targetLine(t, tier.name));
    return { ...tier, frag: solveLines(heist, own[0], own, (l) => own.includes(l)) };
  });
  const levelFrag = labelFrag(levelLabel, /: \d+$/, heist.lines.filter((l) => !l.startsWith(`${levelLabel}: `)));
  return { data: { types: outTypes, level: [`${levelFrag}: `, "$"], maxJob, jobs: outJobs, values: outValues, rogues }, lines: heistLines };
}

const GEM_MAX_LEVEL = 21;
const GEM_MAX_QUALITY = 23;

function buildGems(game: Game, dir: string, otherItems: string[] | null): { data?: Omit<GemsData, "version">; lines: string[] } {
  const table = (name: string) => rows(readJson(join(dir, "tables", `${name}.json`)));
  const clientStrings = table("ClientStrings");
  const strings = new Map(clientStrings.map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const v = strings.get(id);
    if (!v) throw new Error(`ClientStrings ${id} missing`);
    return v;
  };
  const words = table("Words");
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const classes = new Map(table("ItemClasses").map((c) => [c.Id as string, String(c.Name)]));
  const bases = rows(readJson(join(dir, "base_items.min.json"))).filter((b) => b.release_state === "released");
  const baseById = new Map(bases.map((b) => [String(b.id), b]));
  const effects = new Map(table("GemEffects").map((e) => [String(e.Id), e]));
  const tagName = new Map(table("GemTags").map((t) => [String(t.Id), String(t.Tag ?? "")]));
  const splitLines = (text: unknown) => plain(String(text ?? "")).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);

  const gems: GemChoice[] = [];
  const gemClasses = new Set<string>();
  const tagLines = new Set<string>();
  for (const g of table("SkillGems")) {
    const base = baseById.get(String(g.BaseItemTypesKey?.Id));
    if (!base) continue;
    gemClasses.add(String(base.item_class));
    const support = !!g.IsSupport;
    const vaal = !!g.IsVaalVariant;
    for (const id of g.GemVariants?.Ids ?? [String(base.id)]) {
      const e = effects.get(String(id));
      const tags = (e?.GemTags?.Ids ?? []).map((t: string) => tagName.get(t) ?? "").filter(Boolean);
      if (tags.length) tagLines.add(tags.join(", "));
      const name = String(e?.Name || base.name).trim();
      if (!/[a-z]/i.test(name) || name.startsWith("[") || gems.some((x) => x.name === name)) continue;
      const kinds: GemKind[] = [support ? "support" : "skill"];
      if (support && /Plus$/.test(String(base.id))) kinds.push("awakened");
      if (vaal) kinds.push("vaal");
      else if (String(e?.ItemColor?.Id ?? "").startsWith("TRANSFIGURED")) kinds.push("transfigured");
      gems.push({ id: String(id), name, frag: "", kinds });
    }
  }
  if (gems.length < 500) throw new Error(`${game} gems: only ${gems.length} gems`);

  const statDir = join(dir, "stat_translations");
  const statFileLines = (f: string) =>
    (readJson(join(statDir, f)) as Row[]).flatMap((entry) => (entry.English ?? []).flatMap((v: Row) => splitLines(String(v.string ?? "").replace(/\{\d+(?::[^}]*)?\}/g, "1"))));
  const statLines = new Set(readdirSync(statDir).filter((f) => /^(?!passive_).*(skill|gem)_stat_descriptions\.min\.json$/.test(f)).flatMap(statFileLines));
  const sharedStatLines = new Set(statFileLines("stat_descriptions.min.json").filter((l) => !statLines.has(l)));
  const descriptions = [
    ...table("ActiveSkills").flatMap((a) => splitLines(a.Description)),
    ...table("GrantedEffects").flatMap((g) => splitLines(g.SupportDescription)),
    ...[...effects.values()].flatMap((e) => splitLines(e.SupportText)),
  ];
  const levelWord = cs("Level");
  const qualityWord = cs("Quality");
  const rarityLine = `${cs("ItemDisplayStringRarity")}: ${cs("ItemDisplayStringGem")}`;
  const maxLine = (n: number) => `${levelWord}: ${cs("ItemDisplaySkillGemMaxLevel").replace("{0}", String(n))}`;
  const fromGemMax = ["ItemDisplaySkillGemLevelFromGemMaxLevel", "ItemDisplaySkillGemLevelsFromGemMaxLevel"].map((id) => `${levelWord}: ${cs(id).replace("{0}", "1")}`);
  const itemStrings = clientStrings.filter((r) => /^Item(Display|Popup|Description)/.test(String(r.Id))).flatMap((r) => splitLines(String(r.Text ?? "").replace(/\{\d+(?::[^}]*)?\}/g, "1")));
  const levelLines = Array.from({ length: 100 }, (_, i) => `${levelWord}: ${i + 1}`);
  const maxLines = Array.from({ length: GEM_MAX_LEVEL }, (_, i) => maxLine(i + 1));
  const qualityLines = Array.from({ length: 30 }, (_, i) => `${qualityWord}: +${i + 1}% (augmented)`);
  const gemLines = [
    ...[...gemClasses].map((c) => `${cs("ItemDisplayStringClass")}: ${classes.get(c)}`),
    rarityLine,
    ...gems.map((g) => g.name),
    ...tagLines,
    ...levelLines,
    ...maxLines,
    ...qualityLines,
    ...descriptions,
    ...statLines,
    ...fromGemMax,
    ...itemStrings,
  ];
  if (!otherItems) return { lines: gemLines };
  const background = [
    ...[...classes.values()].map((c) => `${cs("ItemDisplayStringClass")}: ${c}`),
    ...["ItemDisplayStringNormal", "ItemDisplayStringMagic", "ItemDisplayStringRare", "ItemDisplayStringUnique", "ItemDisplayStringCurrency"].map((id) => `${cs("ItemDisplayStringRarity")}: ${cs(id)}`),
    ...bases.map((b) => String(b.name)),
    ...wordsOf("UNIQUE_ITEM"),
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
    ...otherItems,
    ...Array.from({ length: 100 }, (_, i) => `${cs("ItemDisplayStringItemLevel")}: ${i + 1}`),
  ];
  const corpus = new Corpus([...gemLines, ...sharedStatLines, ...background], wordsOf("ITEM_PREFIX"), wordsOf("ITEM_SUFFIX"));
  const modLines = [...new Set(rows(readJson(join(dir, "mods.min.json"))).flatMap((m) => splitLines(m.text)))];

  const gemOnly = new Corpus([...gemLines, ...sharedStatLines], [], []);
  for (const g of gems) g.frag = solveLines(gemOnly, g.name, [g.name], (l) => l.toLowerCase() === g.name.toLowerCase());
  const notLevel = new Set([...levelLines, ...maxLines]);
  const levelFrag = labelFrag(levelWord, /: \d+/, [...gemOnly.lines, ...background].filter((l) => !notLevel.has(l)));
  const qualityFrag = labelFrag(qualityWord, /: \+\d+%/, [...gemOnly.lines, ...background].filter((l) => !qualityLines.includes(l)));
  const maxOwn = [...maxLines, ...fromGemMax];
  const max = solveLines(gemOnly, maxLines[19], maxOwn, (l) => maxOwn.includes(l) || /\(max\)$/i.test(l));
  const data = {
    scope: solveLines(corpus, rarityLine, [rarityLine], (l) => l === rarityLine, modLines),
    level: [`${levelFrag}: `, "( |$)"] as [string, string],
    max,
    quality: [`${qualityFrag}: \\+`, "%"] as [string, string],
    maxLevel: GEM_MAX_LEVEL,
    maxQuality: GEM_MAX_QUALITY,
    gems: gems.sort((a, b) => a.name.localeCompare(b.name)),
  };
  return { data, lines: gemLines };
}

type PickSpec = { items: (Omit<PickItem, "frag"> & { shows: string[] })[]; lines: string[]; facets: string[]; kinds: string[] };

const stripMarkup = (s: string) => {
  let out = s;
  for (let prev = ""; prev !== out; ) [prev, out] = [out, out.replace(/<[^<>{}]+>\{([^{}]*)\}/g, "$1")];
  return out;
};

function pickTables(dir: string) {
  const table = (name: string) => rows(readJson(join(dir, "tables", `${name}.json`)));
  const strings = new Map(table("ClientStrings").map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const v = strings.get(id);
    if (!v) throw new Error(`ClientStrings ${id} missing`);
    return v;
  };
  const classes = new Map(table("ItemClasses").map((c) => [c.Id as string, String(c.Name)]));
  const baseTypes = new Map(table("BaseItemTypes").map((b) => [String(b.Id), b]));
  const currency = new Map(table("CurrencyItems").map((c) => [String(c.BaseItemTypesKey?.Id), c]));
  const flavour = new Map(table("FlavourText").map((f) => [String(f.Id), String(f.Text ?? "")]));
  const words = table("Words");
  const wordsOf = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => String(w.Text));
  const splitLines = (text: unknown) => plain(String(text ?? "")).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const classLine = (id: string) => `${cs("ItemDisplayStringClass")}: ${classes.get(id)}`;
  const rarityLine = (id: string) => `${cs("ItemDisplayStringRarity")}: ${cs(id)}`;
  const stackLines = (max: number) => [...new Set([1, 2, max].filter((n) => n <= max))].map((n) => `${cs("ItemDisplayStackSize")}: ${n}/${max}`);
  const flavourOf = (base: Row | undefined) => splitLines(flavour.get(String(base?.FlavourTextKey?.Id)) ?? "");
  const common = [cs("ItemDisplayStackDescription"), `${cs("ItemDisplayStringNote")}: ~price 5 chaos`, `${cs("ItemDisplayStringNote")}: ~b/o 1 divine`];
  return { table, cs, classes, baseTypes, currency, flavourOf, wordsOf, splitLines, classLine, rarityLine, stackLines, common };
}

function cardSpec(dir: string): PickSpec {
  const t = pickTables(dir);
  const released = new Set(rows(readJson(join(dir, "base_items.min.json"))).filter((b) => b.release_state === "released").map((b) => String(b.id)));
  const kindOf = (desc: string) => {
    const tag = [...desc.matchAll(/<([a-z]+)>/gi)].map((m) => m[1].toLowerCase()).find((x) => !/^(size|default|corrupted|enchanted|normal|augmented|fractured)$/.test(x));
    return ({ currencyitem: "currency", uniqueitem: "unique", gemitem: "gem", divination: "card", rareitem: "item", magicitem: "item", whiteitem: "item" } as Record<string, string>)[tag ?? ""] ?? "other";
  };
  const items: PickSpec["items"] = [];
  const lines = [t.classLine("DivinationCard"), t.rarityLine("ItemDisplayStringDivinationCard"), ...t.common];
  for (const b of t.baseTypes.values()) {
    if (b.ItemClassesKey?.Id !== "DivinationCard" || !released.has(String(b.Id))) continue;
    const name = String(b.Name ?? "").trim();
    if (!/[a-z]/i.test(name) || name.startsWith("[") || items.some((x) => x.name === name)) continue;
    const c = t.currency.get(String(b.Id));
    const desc = String(c?.Description ?? "");
    const raw = desc.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const shown = raw.map((l) => stripMarkup(l).trim()).filter(Boolean);
    const shows = [...raw, ...shown, ...t.flavourOf(b), ...t.stackLines(Number(c?.StackSize ?? 1))];
    items.push({ id: String(b.Id).split("/").pop()!, name, kinds: [kindOf(desc)], facets: {}, note: shown.join(", "), shows });
    lines.push(name, ...shows);
  }
  if (items.length < 400) throw new Error(`cards: only ${items.length}`);
  return { items, lines, facets: [], kinds: ["currency", "unique", "gem", "item", "card", "other"] };
}

function beastSpec(dir: string): PickSpec {
  const t = pickTables(dir);
  const varieties = new Map(t.table("MonsterVarieties").map((m) => [String(m.Id), m]));
  const genus = new Map(t.table("BestiaryGenus").map((g) => [String(g.Id), g]));
  const groups = new Map(t.table("BestiaryGroups").map((g) => [String(g.Id), g]));
  const families = new Map(t.table("BestiaryFamilies").map((f) => [String(f.Id), f]));
  const label = (id: string, v: unknown) => `${t.cs(id)}: ${v}`;
  const items: PickSpec["items"] = [];
  for (const r of t.table("BestiaryCapturableMonsters")) {
    const id = String(r.MonsterVarietiesKey?.Id ?? "");
    const name = String(varieties.get(id)?.Name ?? "").trim();
    if (!/[a-z]/i.test(name) || name.startsWith("[")) continue;
    const ge = genus.get(String(r.BestiaryGenusKey?.Id));
    const gr = groups.get(String(r.BestiaryGroupsKey?.Id ?? ge?.BestiaryGroupsKey?.Id));
    const fa = families.get(String(gr?.BestiaryFamiliesKey?.Id));
    const kinds = [/\/LeagueBestiary\//.test(id) ? "red" : "", /\/LeagueHarvest\//.test(id) ? "harvest" : ""].filter(Boolean);
    const known = items.find((x) => x.name === name);
    if (known) {
      for (const k of kinds) if (!known.kinds.includes(k)) known.kinds.push(k);
      continue;
    }
    const facets: Record<string, string> = {};
    if (fa?.Name) facets.family = String(fa.Name);
    if (gr?.Name) facets.group = String(gr.Name);
    if (ge?.Name) facets.genus = String(ge.Name);
    const shows = [ge && label("ItemDisplayMonsterGenus", ge.Name), gr && label("ItemDisplayMonsterGroup", gr.Name), fa && label("ItemDisplayMonsterFamily", fa.Name)].filter((l): l is string => !!l);
    items.push({ id: name.toLowerCase().replace(/[^a-z0-9]+/g, "-"), name, kinds, facets, ...(ge?.Name ? { note: String(ge.Name) } : {}), shows });
  }
  if (items.length < 300) throw new Error(`beasts: only ${items.length}`);
  const modNames = [
    ...t.table("ArchnemesisMods").map((a) => String(a.Name ?? "")),
    ...rows(readJson(join(dir, "mods.min.json"))).filter((m) => m.domain === "monster").map((m) => String(m.name ?? "")),
  ].filter(Boolean);
  const lines = [
    t.classLine("StackableCurrency"),
    ...["ItemDisplayStringNormal", "ItemDisplayStringMagic", "ItemDisplayStringRare", "ItemDisplayStringUnique"].map(t.rarityLine),
    ...items.flatMap((x) => [x.name, ...x.shows]),
    ...[...genus.values()].map((g) => label("ItemDisplayMonsterGenus", g.Name)),
    ...[...groups.values()].map((g) => label("ItemDisplayMonsterGroup", g.Name)),
    ...[...families.values()].map((f) => label("ItemDisplayMonsterFamily", f.Name)),
    ...Array.from({ length: 100 }, (_, i) => `${t.cs("ItemDisplayStringItemLevel")}: ${i + 1}`),
    ...modNames,
    t.cs("ItemDescriptionItemisedCapturedMonster"),
    ...t.common,
  ];
  return { items, lines, facets: ["family", "group", "genus"], kinds: ["red", "harvest"] };
}

function tattooSpec(dir: string, stats: StatText, runegrafts: boolean): PickSpec {
  const t = pickTables(dir);
  const overrides = t.table("PassiveSkillOverrides");
  const targets = t.table("PassiveSkillTattooTargetSets");
  const replaces = (set: Row | undefined) =>
    !set ? [] : set.Qualifier
      ? [`${set.Qualifier} (augmented)`, String(set.Qualifier)].map((q) => t.cs("TattooDisplayReplacesSpecific").replace("{0}", q).replace("{1}", String(set.Name)))
      : [t.cs("TattooDisplayReplaces").replace("{0}", String(set.Name))];
  const items: PickSpec["items"] = [];
  const lines = [t.classLine("StackableCurrency"), t.rarityLine("ItemDisplayStringCurrency"), ...t.common];
  for (const r of t.table("PassiveSkillTattoos")) {
    const base = t.baseTypes.get(String(r.Tattoo?.Id));
    const name = String(base?.Name ?? "").trim();
    if (!/[a-z]/i.test(name) || name.startsWith("[") || /^runegraft/i.test(name) !== runegrafts || items.some((x) => x.name === name)) continue;
    const o = overrides[r.Override?.RowIndex] ?? {};
    const set = targets[r.Set?.RowIndex];
    const ids: string[] = o.Stats?.Ids ?? [];
    const statLines = stats.lines(ids.map((id, i) => [id, Number(o.StatValues?.[i] ?? 0)]));
    const c = t.currency.get(String(r.Tattoo?.Id));
    const shows = [...replaces(set), ...statLines, ...t.splitLines(c?.Directions), ...t.stackLines(Number(c?.StackSize ?? 1)), ...t.flavourOf(base)];
    const facets: Record<string, string> = {};
    if (!runegrafts) facets.group = name.match(/^Tattoo of the (\S+)/)?.[1] ?? name.split(" ")[0];
    if (set?.Name) facets.target = String(set.Name);
    items.push({ id: String(r.Tattoo?.Id).split("/").pop()!, name, kinds: [], facets, note: statLines.join(", "), shows });
    lines.push(name, ...shows);
  }
  if (items.length < (runegrafts ? 20 : 80)) throw new Error(`${runegrafts ? "runegrafts" : "tattoos"}: only ${items.length}`);
  const facets = ["group", "target"].filter((f) => new Set(items.map((x) => x.facets[f]).filter(Boolean)).size > 1);
  for (const x of items) for (const f of Object.keys(x.facets)) if (!facets.includes(f)) delete x.facets[f];
  return { items, lines, facets, kinds: [] };
}

class NameCorpus {
  private glued: string;
  private titled: string;
  private spaced: string;
  constructor(
    item: [string[], string[]],
    monster: [string[], string[], string[]],
  ) {
    const [mp, ms, mt] = monster;
    this.glued = mp.flatMap((p) => ms.map((s) => p + s)).join("\n");
    this.titled = ms.flatMap((s) => mt.map((x) => s + x)).join("\n");
    this.spaced = item[0].flatMap((p) => item[1].map((s) => (s.startsWith(" ") ? p + s : `${p} ${s}`))).join("\n");
  }
  straddles(frag: string): string[] {
    const re = new RegExp(frag, "im");
    const line = new RegExp(frag, "i");
    return [this.glued, this.titled, this.spaced].filter((p) => re.test(p)).flatMap((p) => p.split("\n").filter((l) => line.test(l)));
  }
}

function pickBackground(dir: string): { lines: string[]; bases: string[] } {
  const t = pickTables(dir);
  const bases = rows(readJson(join(dir, "base_items.min.json"))).filter((b) => b.release_state === "released").map((b) => String(b.name));
  const lines = [
    ...[...t.classes.keys()].map(t.classLine),
    ...["ItemDisplayStringNormal", "ItemDisplayStringMagic", "ItemDisplayStringRare", "ItemDisplayStringUnique", "ItemDisplayStringCurrency", "ItemDisplayStringGem"].map(t.rarityLine),
    ...t.wordsOf("UNIQUE_ITEM"),
    ...Array.from({ length: 100 }, (_, i) => `${t.cs("ItemDisplayStringItemLevel")}: ${i + 1}`),
    ...new Set(rows(readJson(join(dir, "mods.min.json"))).flatMap((m) => t.splitLines(m.text))),
    ...magicNames(dir),
  ];
  return { lines, bases };
}

function magicNames(dir: string): string[] {
  const named = rows(readJson(join(dir, "mods.min.json"))).filter((m) => m.name && (m.generation_type === "prefix" || m.generation_type === "suffix"));
  return [...new Set(named.map((m) => (m.generation_type === "prefix" ? `${String(m.name)} Base` : `Base ${String(m.name)}`)))];
}

function pickNames(dir: string): NameCorpus {
  const t = pickTables(dir);
  return new NameCorpus([t.wordsOf("ITEM_PREFIX"), t.wordsOf("ITEM_SUFFIX")], [t.wordsOf("MONSTER_PREFIX"), t.wordsOf("MONSTER_SUFFIX"), t.wordsOf("MONSTER_TITLE")]);
}

function solvePicks(spec: PickSpec, others: string[], names: NameCorpus): PickItem[] {
  const world = [...new Set([...others, ...spec.lines])];
  const out: PickItem[] = [];
  for (const x of spec.items) {
    const lower = x.name.toLowerCase();
    const same = (l: string) => l.toLowerCase() === lower;
    const clash = spec.items.filter((y) => y !== x && y.shows.some(same)).map((y) => y.name);
    const shared = others.some(same) || names.straddles(`^${escapeRegex(lower)}$`).length > 0;
    const foreign = world.filter((l) => !same(l));
    const tmpl = template(x.name).replace(/#/g, "(0-0)");
    const wrong = (expr: string) => {
      const re = new RegExp(expr, "i");
      return !re.test(x.name) ? x.name : (foreign.find((l) => re.test(l)) ?? names.straddles(expr).find((l) => !same(l)));
    };
    let frag = solveShortestFragment(tmpl, [x.name], foreign).fragment;
    for (let i = 0; i < 6; i++) {
      const hit = names.straddles(frag).filter((l) => !same(l));
      if (!hit.length) break;
      foreign.push(...hit);
      frag = solveShortestFragment(tmpl, [x.name], foreign).fragment;
    }
    if (wrong(frag) !== undefined) {
      const whole = `^${escapeRegex(lower)}$`;
      if (wrong(whole) !== undefined) throw new Error(`no fragment for ${x.name}: ${frag} hits ${wrong(frag)}; ${whole} hits ${wrong(whole)}`);
      frag = whole;
    }
    const { shows: _shows, ...item } = x;
    out.push({ ...item, frag, ...(clash.length ? { also: clash } : {}), ...(shared ? { shared: true as const } : {}) });
  }
  return out.sort((a, b) => a.name.localeCompare(b.name));
}

function crossCheck(scopes: { page: string; frag: string; own: string[] }[]) {
  for (const a of scopes.filter((x) => x.frag)) {
    const re = new RegExp(a.frag, "i");
    for (const b of scopes) {
      if (b === a) continue;
      const hit = b.own.find((l) => re.test(l));
      if (hit !== undefined) throw new Error(`${a.page} scope ${a.frag} matches a ${b.page} line: ${hit}`);
    }
  }
}

for (const game of games) {
  const dir = exportGame(game);
  const version = dir.split(/[\\/]/).pop()!.replace(/-stripped$/, "");
  const page = game === "poe1" ? "maps" : "waystones";
  const out = { version, ...buildMaps(game, dir) };
  const outDir = join("src", "lib", "regex", "data", game);
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, `${page}.json`), JSON.stringify(out, null, 1) + "\n");
  const clashes = out.mods.filter((m) => m.clash).length;
  console.log(`${game} ${version}: ${page} ${out.mods.length} mods, ${clashes} without a unique fragment`);
  const vendor = { version, ...buildVendor(game, dir) };
  writeFileSync(join(outDir, "vendor.json"), JSON.stringify(vendor, null, 1) + "\n");
  const stats = vendor.stats.flat();
  console.log(`${game} ${version}: vendor ${stats.length} stats (${stats.filter((s) => s.min).length} with minimums), ${vendor.classes.length} classes`);
  if (game === "poe1") {
    const stats = new StatText(dir);
    const specs = { cards: cardSpec(dir), beasts: beastSpec(dir), tattoos: tattooSpec(dir, stats, false), runegrafts: tattooSpec(dir, stats, true) };
    const lines = {
      heist: buildHeist(game, dir, null).lines,
      ultimatum: buildUltimatum(game, dir, null).lines,
      gems: buildGems(game, dir, null).lines,
      cards: specs.cards.lines,
      beasts: specs.beasts.lines,
      tattoos: specs.tattoos.lines,
      runegrafts: specs.runegrafts.lines,
    };
    const others = (page: keyof typeof lines) => Object.entries(lines).flatMap(([k, v]) => (k === page ? [] : v));
    const built = buildHeist(game, dir, others("heist"));
    const heist = { version, ...built.data! };
    writeFileSync(join(outDir, "heist.json"), JSON.stringify(heist, null, 1) + "\n");
    const heistProbe = compileHeist(heist, { ...emptyHeist(), jobs: { [heist.jobs[0].id]: [2, 4] }, values: [heist.values[1].id] }).query;
    console.log(`${game} ${version}: heist ${heist.jobs.length} jobs, ${heist.values.length} values, ${heist.rogues.length} rogues, types ${heist.types.map((t) => t.frag).join(" ")}, probe ${heistProbe}`);
    const ultBuilt = buildUltimatum(game, dir, others("ultimatum"));
    const gemsBuilt = buildGems(game, dir, others("gems"));
    const gemsData = { version, ...gemsBuilt.data! };
    writeFileSync(join(outDir, "gems.json"), JSON.stringify(gemsData, null, 1) + "\n");
    const gemProbe = compileGems(gemsData, { ...emptyGems(), gems: [gemsData.gems[0].id], level: [20, null], quality: [null, 10] }).query;
    const gemLongest = Math.max(...gemsData.gems.map((g) => g.frag.length));
    console.log(`${game} ${version}: gems ${gemsData.gems.length}, scope ${gemsData.scope}, max ${gemsData.max}, longest fragment ${gemLongest}, probe ${gemProbe}`);
    const ult = { version, ...ultBuilt.data! };
    crossCheck([
      { page: "heist", frag: heist.types.map((t) => t.frag).join("|"), own: built.lines },
      { page: "ultimatum", frag: ult.base, own: ultBuilt.lines },
      { page: "gems", frag: gemsData.scope, own: gemsBuilt.lines },
      ...Object.entries(specs).map(([page, spec]) => ({ page, frag: "", own: spec.lines })),
    ]);
    const background = pickBackground(dir);
    const names = pickNames(dir);
    for (const [page, spec] of Object.entries(specs) as [keyof typeof specs, PickSpec][]) {
      const own = new Set(spec.items.map((x) => x.name.toLowerCase()));
      const items = solvePicks(spec, [...others(page), ...background.lines, ...background.bases.filter((b) => !own.has(b.toLowerCase()))], names);
      const picks: PickData = { version, scope: "", kinds: spec.kinds, facets: spec.facets, items };
      writeFileSync(join(outDir, `${page}.json`), JSON.stringify(picks, null, 1) + "\n");
      const longest = items.reduce((a, b) => (b.frag.length > a.frag.length ? b : a));
      console.log(`${game} ${version}: ${page} ${items.length}, longest ${longest.name} ${longest.frag}, ${items.filter((x) => x.also).length} find other ${page}, ${items.filter((x) => x.shared).length} share a name`);
    }
    const probe = compileUltimatum(ult, { ...emptyUltimatum(), avoid: [ult.families[0].tiers[0].id], rewards: ["currency"], sacrifices: [ult.sacrifices[0].id] }).query;
    writeFileSync(join(outDir, "ultimatum.json"), JSON.stringify(ult, null, 1) + "\n");
    const longest = Math.max(...[...ult.families.flatMap((f) => [f.frag, ...f.tiers.map((t) => t.frag)]), ...ult.sacrifices.map((x) => x.frag)].map((f) => f.length));
    console.log(`${game} ${version}: ultimatum ${ult.families.length} modifier families, ${ult.sacrifices.length} sacrifices, base ${ult.base}, longest fragment ${longest}, probe ${probe}`);
  }
  if (game === "poe2") {
    const chaos = { version, ...buildChaos(game, dir) };
    const probe = compileChaos(chaos, { ...emptyChaos(), level: [75, null], trials: [10], fates: ["victorious"] }).query;
    writeFileSync(join(outDir, "chaos.json"), JSON.stringify(chaos, null, 1) + "\n");
    console.log(`${game} ${version}: chaos ${chaos.lengths.map((l) => l.length).join("/")} trials, base ${chaos.base}, probe ${probe}`);
  }
  for (const spec of AFFIX_PAGES[game]) {
    const data = { version, ...buildAffix(game, dir, spec) };
    writeFileSync(join(outDir, `${spec.page}.json`), JSON.stringify(data, null, 1) + "\n");
    const frags = data.mods.map((m) => m.frag.length);
    console.log(`${game} ${version}: ${spec.page} ${data.mods.length} mods (${data.mods.filter((m) => m.min).length} with minimums), ${data.bases.length} bases, longest fragment ${Math.max(...frags)}`);
  }
}
