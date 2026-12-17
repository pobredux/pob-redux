import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { escapeRegex, solveShortestFragment } from "../src/lib/regex/fragment";
import { compileVendor, emptyVendor, linkPick, type VendorData } from "../src/lib/regex/vendor";

type Game = "poe1" | "poe2";
type Row = Record<string, any>;

const args = process.argv.slice(2);
const flag = (name: string) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const games: Game[] = flag("--game") ? [flag("--game") as Game] : ["poe1", "poe2"];
const reuse = args.includes("--reuse");
const TABLES = ["ClientStrings", "Words", "ItemClasses"];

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
    const dir = newestExport(root)!;
    run([explorer(), "export-tables", `--${game}`, "--cdn", "--flat", "--strip-null", "--only", TABLES.join(","), "-o", join(dir, "tables")]);
  }
  return newestExport(root)!;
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
  // Rare names are two words on one line, so a fragment with a space can straddle them.
  private straddles(fragment: string): string[] {
    if (!fragment.includes(" ")) return [];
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
        return ownSamples.every((o) => re.test(o)) && !foreign.some((f) => re.test(f));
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
}
