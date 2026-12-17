import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { escapeRegex, solveShortestFragment } from "../src/lib/regex/fragment";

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
  solve(target: string, others: string[]): { fragment: string; collisions: number } {
    const own = samples(target);
    const same = template(target).toLowerCase();
    const foreign = [...others.flatMap(samples), ...this.lines].filter((l) => template(l).toLowerCase() !== same);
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
}
