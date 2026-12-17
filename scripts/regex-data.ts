import { existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { escapeRegex, solveShortestFragment } from "../src/lib/regex/fragment";
import { compileAffix, emptyAffix, type AffixData, type AffixMod } from "../src/lib/regex/affix";
import { compileVendor, emptyVendor, linkPick, type VendorData, type VendorName } from "../src/lib/regex/vendor";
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
    "AncestralTrialTribes",
    "WorldAreas",
    "RelicItemEffectVariations",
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

type Lang = { code: string; folder: string; csd: string };
const LANGS: Lang[] = [
  { code: "de", folder: "german", csd: "German" },
  { code: "es", folder: "spanish", csd: "Spanish" },
  { code: "fr", folder: "french", csd: "French" },
  { code: "ja", folder: "japanese", csd: "Japanese" },
  { code: "ko", folder: "korean", csd: "Korean" },
  { code: "pt-BR", folder: "portuguese", csd: "Portuguese" },
  { code: "ru", folder: "russian", csd: "Russian" },
  { code: "th", folder: "thai", csd: "Thai" },
  { code: "tr", folder: "turkish", csd: "Turkish" },
  { code: "zh-TW", folder: "traditional chinese", csd: "Traditional Chinese" },
];
const DOMAIN_FILES: Record<string, string> = { tablet: "tablet", sanctum_relic: "sanctum_relic", expedition_relic: "expedition_relic", area: "map", atlas: "atlas", leaguestone: "leaguestone", sentinel: "sentinel", graft: "graft", tincture: "tincture" };
const STAT_DIRS: Record<Game, string> = { poe1: "Metadata/StatDescriptions", poe2: "Data/StatDescriptions" };

function localTemplate(dir: string, text: string): string {
  if (!existsSync(join(dir, "lines.json"))) return text;
  const map = readJson(join(dir, "lines.json")) as Record<string, string[]>;
  const want = text.toLowerCase();
  const votes = new Map<string, number>();
  const cased = new Map<string, string>();
  for (const [en, local] of Object.entries(map))
    if (signedTemplate(en) === want && !/\(-/.test(en))
      for (const l of local.filter((x) => !/\(-/.test(x))) {
        votes.set(signedTemplate(l), (votes.get(signedTemplate(l)) ?? 0) + 1);
        if (!cased.has(signedTemplate(l))) cased.set(signedTemplate(l), l.replace(UNSIGNED, "#"));
      }
  const best = [...votes].sort((a, b) => b[1] - a[1])[0];
  if (!best) throw new Error(`no translation for "${text}" in ${dir}`);
  return cased.get(best[0])!;
}

const statKey = (dir: string) => (existsSync(join(dir, "lang.json")) ? String(readJson(join(dir, "lang.json")).csd) : "English");

function parseCondition(token: string): Row {
  const num = (x: string) => (/^-?\d+$/.test(x) ? Number(x) : undefined);
  if (token.startsWith("!")) return { min: num(token.slice(1)), max: num(token.slice(1)), negated: true };
  const bar = token.indexOf("|");
  const [a, b] = bar >= 0 ? [token.slice(0, bar), token.slice(bar + 1)] : [token, token];
  return { min: a === "#" ? undefined : num(a), max: b === "#" ? undefined : num(b) };
}

function convertSub(sub: Row, count: number): Row {
  const tokens = String(sub.operator ?? "").split(/\s+/).filter(Boolean);
  const condition = Array.from({ length: count }, (_, i) => parseCondition(tokens[i] ?? "#"));
  const format: string[] = Array(count).fill("ignore");
  const chars = [...String(sub.description ?? "")];
  let string = "";
  let anonymous = 0;
  for (let i = 0; i < chars.length; i++) {
    if (chars[i] === "{" && chars[i - 1] !== "{") {
      const rel = chars.slice(i).indexOf("}");
      const token = rel >= 0 ? chars.slice(i + 1, i + rel).join("") : "";
      const head = token.split(":")[0];
      if (rel >= 0 && (head === "" || /^\d+$/.test(head))) {
        const index = head === "" ? anonymous++ : Number(head);
        const colon = token.indexOf(":");
        string += `{${index}}`;
        if (index < count) format[index] = colon >= 0 && token.slice(colon + 1) === "+d" ? "+#" : "#";
        i += rel;
        continue;
      }
    }
    string += chars[i];
  }
  const index_handlers: string[][] = Array.from({ length: count }, () => []);
  for (const q of sub.parameters ?? []) if (q.value >= 1 && q.value <= count) index_handlers[q.value - 1].push(String(q.name));
  return { condition, format, index_handlers, string };
}

// A file can state the same stat ids twice; a second, different statement replaces the first.
function keptEntries(entries: Row[]): Row[] {
  const kept: Row[] = [];
  for (const e of entries.filter((x) => x.descriptions?.length)) {
    const ids = JSON.stringify(e.ids);
    if (kept.some((k) => JSON.stringify(k.ids) === ids && JSON.stringify(k.descriptions) !== JSON.stringify(e.descriptions)))
      kept.splice(0, kept.length, ...kept.filter((k) => JSON.stringify(k.ids) !== ids));
    kept.push(e);
  }
  return kept;
}

async function exportFile(game: Game, path: string, out: string): Promise<void> {
  const p = Bun.spawn([explorer(), "export", path, `--${game}`, "--cdn", "--data", "json", "-o", out], { stdout: "ignore", stderr: "ignore" });
  await p.exited;
}

const MARKUP = /<if:[^>]+>\{\{?[^{}]*\}?\}(?:<elif:[^>]+>\{\{?[^{}]*\}?\})*(?:<else>\{\{?[^{}]*\}?\})?/g;
const MARKUP_FORM = /<(if:[^>]+|elif:[^>]+|else)>\{\{?([^{}]*)\}?\}/g;
const shownForm = (s: string) => s.replace(MARKUP, (g) => {
  const forms = [...g.matchAll(MARKUP_FORM)];
  return (forms.find((f) => f[1] === "else") ?? forms[0])[2];
});

const overlay = (en: Row[], loc: Row[], show: (s: string) => string): Row[] =>
  en.map((row, i) => {
    const l = loc[i];
    if (!l || (row.Id !== undefined && l.Id !== row.Id)) return row;
    const out = { ...row };
    for (const [k, v] of Object.entries(l)) {
      if (typeof v === "string") out[k] = show(v);
      else if (Array.isArray(v) && v.every((x) => typeof x === "string")) out[k] = v.map(show);
    }
    return out;
  });

async function exportLang(game: Game, dir: string, lang: Lang): Promise<string | null> {
  const ldir = join(dir, "lang", lang.code);
  if (reuse && existsSync(join(ldir, "lang.json")) && TABLES[game].every((t) => existsSync(join(ldir, "tables", `${t}.json`)))) return ldir;
  const rawStats = join(dir, "raw");
  if (!existsSync(join(rawStats, STAT_DIRS[game].toLowerCase()))) run([explorer(), "export", STAT_DIRS[game], `--${game}`, "--cdn", "--data", "json", "-o", rawStats]);
  const names = [...new Set([...TABLES[game], "Mods", "BaseItemTypes"])];
  const rawTables = join(ldir, "raw");
  const found = (t: string) => ["data", "data/balance"].map((d) => join(rawTables, d, lang.folder, `${t.toLowerCase()}.json`)).find(existsSync);
  for (let i = 0; i < names.length; i += 6) await Promise.all(names.slice(i, i + 6).map((t) => (found(t) ? null : exportFile(game, `data/${lang.folder}/${t.toLowerCase()}.datc64`, rawTables))));
  for (const t of names.filter((t) => !found(t))) await exportFile(game, `data/balance/${lang.folder}/${t.toLowerCase()}.datc64`, rawTables);
  if (!found("BaseItemTypes")) return null;
  mkdirSync(join(ldir, "tables"), { recursive: true });
  for (const t of TABLES[game]) {
    const en = rows(readJson(join(dir, "tables", `${t}.json`)));
    const at = found(t);
    writeFileSync(join(ldir, "tables", `${t}.json`), JSON.stringify(at ? overlay(en, readJson(at), t === "Words" ? (x) => x : shownForm) : en));
  }
  const nameOf = (t: string) => new Map((readJson(found(t)!) as Row[]).map((r) => [String(r.Id), r.Name == null ? undefined : shownForm(String(r.Name))]));
  const modNames = nameOf("Mods");
  const baseNames = nameOf("BaseItemTypes");

  const statOut = join(ldir, "stat_translations");
  mkdirSync(statOut, { recursive: true });
  const rawDir = join(rawStats, STAT_DIRS[game].toLowerCase());
  let untranslated = 0;
  for (const f of readdirSync(rawDir).filter((f) => f.endsWith(".json"))) {
    const entries = keptEntries(readJson(join(rawDir, f)).entries ?? []).map((e) => {
      const own = e.descriptions.filter((d: Row) => d.language === lang.csd);
      if (!own.length) untranslated++;
      return { ids: e.ids, [lang.csd]: (own.length ? own : e.descriptions.filter((d: Row) => d.language == null)).map((d: Row) => convertSub(d, e.ids.length)) };
    });
    writeFileSync(join(statOut, f.replace(/\.json$/, ".min.json")), JSON.stringify(entries));
  }
  writeFileSync(join(ldir, "lang.json"), JSON.stringify({ code: lang.code, csd: lang.csd, en: dir }));

  const english = new StatText(dir);
  const local = new StatText(ldir);
  const localAt = local.byPlace();
  const mods = readJson(join(dir, "mods.min.json"));
  const lineMap: Record<string, string[]> = {};
  let lost = 0;
  for (const [id, m] of Object.entries(mods) as [string, Row][]) {
    if (modNames.get(id)) m.name = modNames.get(id);
    if (!m.text) continue;
    const values = new Map<string, [number, number]>((m.stats ?? []).map((st: Row) => [st.id, [Math.min(st.min, st.max), Math.max(st.min, st.max)]]));
    const own = DOMAIN_FILES[String(m.domain)];
    const rank = (e: Row) => (String(e.at).startsWith(`${own}_stat_descriptions.`) ? 0 : String(e.at).startsWith("stat_descriptions.") ? 1 : 2);
    const candidates = english.entriesFor([...values.keys()]).sort((a, b) => rank(a) - rank(b));
    const out: string[] = [];
    for (const line of plain(String(m.text)).split("\n").map((l) => l.trim()).filter(Boolean)) {
      const shape = template(line).toLowerCase();
      const source = candidates.find((e) => english.renderEntry(e, values).some((f) => template(f).toLowerCase() === shape));
      const target = source && localAt.get(source.at);
      const whole = source && english.renderFull(source, values).some((f) => f === line);
      const lines = !target ? [] : whole ? local.renderFull(target, values) : local.renderEntry(target, values);
      if (!lines.length) lost++;
      for (const l of lines.length ? lines : [line]) if (!out.includes(l)) out.push(l);
      if (lines.length) lineMap[line] = lines;
    }
    m.text = out.join("\n");
  }
  writeFileSync(join(ldir, "mods.min.json"), JSON.stringify(mods));
  writeFileSync(join(ldir, "lines.json"), JSON.stringify(lineMap));
  const bases = readJson(join(dir, "base_items.min.json"));
  const localLines = (t: unknown) => plain(String(t)).split("\n").map((l) => l.trim()).filter(Boolean).flatMap((l) => lineMap[l] ?? [l]);
  for (const [id, b] of Object.entries(bases) as [string, Row][]) {
    if (baseNames.get(id)) b.name = baseNames.get(id);
    if (Array.isArray(b.implicit_text)) b.implicit_text = b.implicit_text.flatMap(localLines);
  }
  writeFileSync(join(ldir, "base_items.min.json"), JSON.stringify(bases));
  console.log(`${game} ${lang.code}: ${untranslated} stat descriptions fall back to English, ${lost} mod lines kept English`);
  return ldir;
}

const readJson = (path: string) => JSON.parse(readFileSync(path, "utf8"));
const rows = (v: any): Row[] => (Array.isArray(v) ? v : Object.entries(v).map(([id, r]) => ({ id, ...(r as Row) })));
const hasLetter = (s: string) => /\p{L}/u.test(s);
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
        if (hasLetter(text)) pieces.push({ text, start: offset + i, end: offset + i + len });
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

const WORD_FORM = /<(?:if|elif):(\w+)>\{([^}]*)\}/g;
const wordForms = (w: Row): Record<string, string> => {
  const text = String(w.Text2 || w.Text || "");
  const forms = [...text.matchAll(WORD_FORM)].filter((m) => !m[2].includes("NONEXISTENT"));
  return forms.length ? Object.fromEntries(forms.map((m) => [m[1], m[2]])) : { "": text };
};
const wordList = (words: Row[], list: string) => [...new Set(words.filter((w) => w.Wordlist?.Id === list).flatMap((w) => Object.values(wordForms(w))))];
const GENDER: Record<string, string> = { M: "MS", F: "FS", N: "NS" };
const langOf = (dir: string) => (existsSync(join(dir, "lang.json")) ? String(readJson(join(dir, "lang.json")).code) : "en");
const spaceless = (dir: string) => ["ja", "zh-TW"].includes(langOf(dir));
const unwrap = (s: string) => s.replace(/<[^<>{}]+>\{/g, "").replace(/[{}]/g, "");
type RareNames = [names: string[], glued: boolean];
function rareNames(words: Row[], dir: string): RareNames {
  const glued = spaceless(dir);
  const suffixes = words.filter((w) => w.Wordlist?.Id === "ITEM_SUFFIX").map((w) => ({ text: Object.values(wordForms(w))[0], gender: GENDER[String(w.Inflection)] ?? String(w.Inflection ?? "") }));
  const prefixes = words.filter((w) => w.Wordlist?.Id === "ITEM_PREFIX").map(wordForms);
  const names = new Set<string>();
  for (const forms of prefixes)
    for (const sfx of suffixes) {
      const p = forms[sfx.gender] ?? forms[""] ?? Object.values(forms)[0];
      if (p.startsWith(" ")) names.add(sfx.text.trim() + p);
      else if (/[\s-]$/.test(p) || sfx.text.startsWith(" ")) names.add(p + sfx.text);
      else names.add(`${p} ${sfx.text}`);
      if (glued) names.add(p.trim() + sfx.text.trim());
    }
  return [[...names], glued];
}

class Corpus {
  lines: string[] = [];
  constructor(
    lines: string[],
    private names: string[] = [],
    private glued = false,
  ) {
    this.lines = [...new Set(lines.flatMap(samples))];
  }
  // Rare names are two words on one line, so a fragment that can cross a space can straddle them.
  straddles(fragment: string): string[] {
    if (!this.glued && !/[ .]|\\s/.test(fragment)) return [];
    const re = new RegExp(fragment, "i");
    return this.names.filter((l) => re.test(l));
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
  private key: string;
  constructor(dir: string) {
    this.key = statKey(dir);
    for (const f of readdirSync(join(dir, "stat_translations")).filter((f) => f.endsWith(".min.json")))
      rows(readJson(join(dir, "stat_translations", f))).forEach((e, i) => {
        e.at = `${f}#${i}`;
        for (const id of e.ids ?? []) (this.byStat.get(id) ?? this.byStat.set(id, []).get(id)!).push(e);
      });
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
    for (const v of entry[this.key] ?? []) {
      const firsts = left.flatMap((r) => clip(r, v.condition?.[0] ?? {}));
      const rest = ids.slice(1).map((id, j) => clip(values.get(id) ?? [0, 0], v.condition?.[j + 1] ?? {})[0]);
      if (!firsts.length || rest.some((r) => !r)) continue;
      if (ids.length === 1) left = left.flatMap((r) => clip(r, { ...(v.condition?.[0] ?? {}), negated: !v.condition?.[0]?.negated }));
      for (const first of firsts) out.push(...this.fill(v, [first, ...rest]));
    }
    return out;
  }
  private fill(v: Row, ranges: [number, number][]): string[] {
    const text = plain(String(v.string)).replace(/\{(\d+)\}/g, (_m, k) => {
      const i = Number(k);
      const fns = (v.index_handlers?.[i] ?? []).map(handler);
      const [a, b] = ranges[i].map((x) => fns.reduce((acc, f) => f(acc), x));
      const [lo, hi] = a <= b ? [a, b] : [b, a];
      const body = lo === hi ? shown(lo) : `(${shown(lo)}-${shown(hi)})`;
      return v.format?.[i] === "+#" && lo >= 0 ? `+${body}` : body;
    });
    return text.split("\n").map((l) => l.trim()).filter(Boolean);
  }
  // The export prints a range with the variant its largest value takes.
  renderFull(entry: Row, values: Map<string, [number, number]>): string[] {
    const ids = entry.ids as string[];
    const ranges = ids.map((id) => values.get(id) ?? ([0, 0] as [number, number]));
    const holds = (c: Row | undefined, x: number) => {
      const inside = (c?.min ?? -Infinity) <= x && x <= (c?.max ?? Infinity);
      return c?.negated ? !inside : inside;
    };
    const v = (entry[this.key] ?? []).find((v: Row) => ranges.every(([, hi], j) => holds(v.condition?.[j], hi)));
    return v ? this.fill(v, ranges) : [];
  }
  byPlace(): Map<string, Row> {
    return new Map([...this.byStat.values()].flat().map((e) => [e.at as string, e]));
  }
  entriesFor(ids: string[]): Row[] {
    return [...new Set(ids.flatMap((id) => this.byStat.get(id) ?? []))];
  }
  renderEntry(entry: Row, values: Map<string, [number, number]>): string[] {
    return this.render(entry, values);
  }
  lines(stats: [string, number][]): string[] {
    return this.rendered(new Map(stats.map(([id, v]) => [id, [v, v]])));
  }
  private rendered(values: Map<string, [number, number]>): string[] {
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
  const key = statKey(dir);
  const patterns: RegExp[] = [];
  for (const e of entries) {
    if (!(e.ids as string[]).some(isProperty)) continue;
    for (const v of e[key] ?? []) {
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

function foilLines(dir: string, strings: Map<string, string>): string[] {
  const file = join(dir, "tables", "RelicItemEffectVariations.json");
  if (!existsSync(file) || !strings.has("ItemPopupFoilVariant")) return [];
  const names = rows(readJson(file)).map((r) => String(r.Description ?? "")).filter(Boolean);
  return names.flatMap((n) => ["ItemPopupFoilVariant", "ItemPopupFoilUniqueVariant"].filter((id) => strings.has(id)).map((id) => strings.get(id)!.replace("{0}", n)));
}

function valdoLines(dir: string, strings: Map<string, string>, uniques: string[]): string[] {
  const areas = join(dir, "tables", "WorldAreas.json");
  const reward = strings.get("ItemDisplayCompletionReward");
  const foil = strings.get("ItemDisplayFoilReliquaryReward");
  const areaLabel = strings.get("MapKeyWorldArea");
  return [
    ...foilLines(dir, strings),
    ...(reward && foil ? uniques.map((u) => `${reward}: ${foil.replace("{0}", u)}`) : []),
    ...(areaLabel && existsSync(areas) ? [...new Set(rows(readJson(areas)).filter((w) => w.IsMapArea && w.Name).map((w) => `${areaLabel}: ${w.Name}`))] : []),
    ...["ItemDisplayReliquaryMapDescriptionOverride", "ItemPopupUnmodifiable"].filter((id) => strings.has(id)).map((id) => strings.get(id)!),
  ];
}

function followedBy(name: string, mine: string[], foreign: string[], fits: (expr: string) => boolean): string | undefined {
  const after = (lines: string[], word: boolean) =>
    lines.flatMap((l) => [...l.matchAll(new RegExp(escapeRegex(name), "gi"))].filter((m) => !word || m.index === 0 || /\s/.test(l[m.index! - 1])).map((m) => l.slice(m.index! + name.length)));
  for (const word of [false, true]) {
    const ownTails = after(mine, word);
    const stops = [...new Set(after(foreign, word).map((t) => [...t].map((_, k) => t.slice(0, k + 1)).find((stop) => !ownTails.some((o) => o.startsWith(stop))) ?? ""))];
    if (stops.includes("")) continue;
    const expr = `${word ? "(^|\\s)" : ""}${escapeRegex(name)}${stops.length ? `(?!${stops.map(escapeRegex).join("|")})` : ""}`;
    if (fits(expr)) return expr;
  }
}

function buildMaps(game: Game, dir: string) {
  const strings = new Map(rows(readJson(join(dir, "tables", "ClientStrings.json"))).map((r) => [r.Id as string, plain(String(r.Text ?? ""))]));
  const cs = (id: string) => {
    const s = strings.get(id);
    if (!s) throw new Error(`ClientStrings ${id} missing`);
    return s;
  };
  const words = rows(readJson(join(dir, "tables", "Words.json")));
  const wordsOf = (list: string) => wordList(words, list);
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
  const tierFormat = strings.get("MapKeyNameAndTierFormat");
  const tierStems = [...new Set(baseNames.map((n) => n.match(/^(.*?)\s*[(（][^)）]*\d+[^)）]*[)）]$/)?.[1]).filter((x): x is string => !!x))];
  const shownNames = tierFormat ? tierStems.flatMap((stem) => Array.from({ length: 17 }, (_, i) => tierFormat.replace("{0}", stem).replace("{1}", String(i + 1)))) : [];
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
    ...shownNames,
    ...(strings.has("MonsterLevelPopup") ? [strings.get("MonsterLevelPopup")!.replace("{0}", "68")] : []),
    ...wordsOf("ITEM_PREFIX"),
    ...wordsOf("ITEM_SUFFIX"),
    ...wordsOf("UNIQUE_ITEM"),
    ...areaLines,
    ...valdoLines(dir, strings, wordsOf("UNIQUE_ITEM")),
  ];
  const corpus = new Corpus(background, ...rareNames(words, dir));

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
  const tierNames = (shownNames.length ? shownNames : baseNames).map((n) => n.match(/([(（][^)）\d]*?)(\s?)\d+(\s?)([^)）\d]*[)）])$/)).filter((x): x is RegExpMatchArray => !!x);
  const tierShape = new Set(tierNames.map((x) => x.slice(1).join("|")));
  if (tierShape.size !== 1) throw new Error(`${game} maps: tier names disagree ${[...tierShape]}`);
  const [, open, gapBefore, gapAfter, close] = tierNames[0];
  const tier: [string, string] = [`${escapeRegex(open.slice(-1).toLowerCase())}${gapBefore ? "." : ""}`, `${gapAfter ? "." : ""}${escapeRegex(close[0].toLowerCase())}`];
  const tierRe = new RegExp(`${tier[0]}\\d+${tier[1]}`, "i");
  const tierHits = [...allModLines, ...background].filter((l) => tierRe.test(l) && !tierNames.some((x) => x.input === l) && !baseNames.includes(l));
  if (tierHits.length) throw new Error(`${game} maps: tier pattern ${tierRe} also finds ${tierHits[0]}`);
  return { mods, props, ...(counts.length ? { counts } : {}), fixed, className: P.className, tier };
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
const vendorRolls = (m: Row) => (m.spawn_weights ?? []).some((w: Row) => w.weight > 0 && !INFLUENCE_TAG.test(String(w.tag)) && !String(w.tag).startsWith("necropolis_"));

function rawModNames(dir: string): Map<string, string> {
  const root = join(dir, "raw", "data");
  const files = existsSync(root) ? [root, join(root, "balance")].filter(existsSync).flatMap((d) => readdirSync(d).map((f) => join(d, f, "mods.json"))).filter(existsSync) : [];
  return new Map(files.flatMap((f) => (readJson(f) as Row[]).filter((r) => r.Name).map((r) => [String(r.Id), String(r.Name)] as [string, string])));
}

const nameForms = (raw: string) => {
  const forms = [...raw.matchAll(MARKUP_FORM)].map((f) => plain(f[2]).trim()).filter(Boolean);
  return [...new Set(forms.length ? forms : [plain(raw).trim()])];
};

function firstRange(line: string): [number, number] {
  const m = /\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)|(-?\d+(?:\.\d+)?)/.exec(line);
  if (!m) return [0, 0];
  if (m[3] !== undefined) return [Number(m[3]), Number(m[3])];
  return [Math.min(Number(m[1]), Number(m[2])), Math.max(Number(m[1]), Number(m[2]))];
}

// A magic item's name line holds its affix names, so a name that only ever carries one stat finds that stat.
function vendorNames(dir: string, mods: Row[], baseNames: string[], foreignLines: string[], corpus: Corpus) {
  const raw = rawModNames(dir);
  const keyOf = (m: Row) => raw.get(String(m.id)) ?? String(m.name ?? "");
  const rolled = mods.filter(vendorRolls);
  const formsOf = new Map<string, string[]>();
  const modsByKey = new Map<string, Row[]>();
  for (const m of rolled) {
    const k = keyOf(m);
    if (!k) continue;
    if (!formsOf.has(k)) formsOf.set(k, nameForms(k));
    (modsByKey.get(k) ?? modsByKey.set(k, []).get(k)!).push(m);
  }
  const keysByForm = new Map<string, Set<string>>();
  for (const [k, forms] of formsOf) for (const f of forms) (keysByForm.get(f.toLowerCase()) ?? keysByForm.set(f.toLowerCase(), new Set()).get(f.toLowerCase())!).add(k);
  const peersOf = (k: string) => [...new Set(formsOf.get(k)!.flatMap((f) => [...keysByForm.get(f.toLowerCase())!]))].flatMap((x) => modsByKey.get(x)!);
  const lines = [...new Set([...foreignLines, ...[...formsOf.values()].flat()].map((l) => l.toLowerCase()))];
  const words = [...new Set([...baseNames, ...[...formsOf.values()].flat()].map((l) => l.toLowerCase()))];
  // The name line joins prefix, base and suffix with spaces, so a term with a space could start in one and end in the next.
  const crosses = (sub: string) =>
    sub.split(" ").some((_, j, parts) => j > 0 && words.some((w) => w.endsWith(parts.slice(0, j).join(" "))) && words.some((w) => w.startsWith(parts.slice(j).join(" "))));
  const frags = new Map<string, string | null>();
  const fragOf = (k: string): string | null => {
    if (frags.has(k)) return frags.get(k)!;
    const forms = formsOf.get(k)!.map((f) => f.toLowerCase());
    const own = new Set(forms);
    const foreign = lines.filter((l) => !own.has(l));
    const hits = new Map<string, string[]>();
    const hitsOf = (sub: string) => hits.get(sub) ?? hits.set(sub, foreign.filter((l) => l.includes(sub))).get(sub)!;
    const options: [string, string][] = [];
    for (let len = 2; len <= forms[0].length; len++)
      for (let i = 0; i + len <= forms[0].length; i++) {
        const sub = forms[0].slice(i, i + len);
        if (!/\p{L}/u.test(sub) || /^\s|\s$/.test(sub) || !forms.every((f) => f.includes(sub))) continue;
        const lit = escapeRegex(sub);
        options.push([sub, lit]);
        if (spaceless(dir)) continue;
        if (/^[a-z]/.test(sub)) options.push([sub, `\\b${lit}`]);
        if (/[a-z]$/.test(sub)) options.push([sub, `${lit}\\b`]);
        if (/^[a-z]/.test(sub) && /[a-z]$/.test(sub)) options.push([sub, `\\b${lit}\\b`]);
      }
    options.sort((a, b) => a[1].length - b[1].length);
    const found =
      options.find(([sub, expr]) => {
        const re = new RegExp(expr, "i");
        return forms.every((f) => re.test(f)) && !hitsOf(sub).some((l) => re.test(l)) && !corpus.straddles(expr).length && !crosses(sub);
      })?.[1] ?? null;
    frags.set(k, found);
    return found;
  };
  return (isOwn: (line: string) => boolean): VendorName[] | undefined => {
    const lineOf = (m: Row) => plain(String(m.text ?? "")).split("\n").map((l) => l.trim()).find(isOwn);
    const tiers = new Map<string, VendorName>();
    for (const m of rolled) {
      const line = lineOf(m);
      if (!line) continue;
      const k = keyOf(m);
      const [lo, hi] = firstRange(line);
      const level = Number(m.required_level ?? 1);
      const t = tiers.get(k);
      if (t) Object.assign(t, { lo: Math.min(t.lo, lo), hi: Math.max(t.hi, hi), level: Math.min(t.level, level) });
      else tiers.set(k, { name: shownForm(k), lo, hi, level });
    }
    const out = [...tiers].map(([k, t]) => {
      const frag = k && peersOf(k).every((p) => !!lineOf(p)) ? fragOf(k) : null;
      return frag ? { ...t, frag } : t;
    });
    return out.some((t) => t.frag) ? out.sort((a, b) => a.level - b.level || a.lo - b.lo) : undefined;
  };
}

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
  const single: string[] = post === "" && last ? ["$"] : [];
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
  const wordsOf = (list: string) => wordList(words, list);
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
    ...["StrengthShort", "DexterityShort", "IntelligenceShort", "Strength", "Dexterity", "Intelligence"].map(cs).flatMap((attr) => [`${requires}${levelWord} 12, 30 ${attr}`, `${attr}: 30`]),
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
  const corpus = new Corpus(background, ...rareNames(words, dir));
  const allLines = [...modLines, ...corpus.lines];
  const namesFor = vendorNames(dir, mods, bases.map((b) => String(b.name)), [...[...modLines].flatMap(samples), ...corpus.lines], corpus);
  const stats = VENDOR_STATS[game].map((group) =>
    group.map(([id, english]) => {
      const text = localTemplate(dir, english);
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
      const names = namesFor(isOwn);
      return { id, text, frag, ...(bound && at >= 0 ? { min: [bound.slice(0, at), bound.slice(at + 3)] as [string, string] } : {}), ...(names ? { names } : {}) };
    }),
  );

  const classForeign = allLines.filter((l) => !l.startsWith(`${classLabel}: `));
  const label = labelFrag(`${classLabel}:`, /.[^\s\d:]/, classForeign);
  const head = `${label}.`;
  const classLines = classRows.map((c) => classLine(String(c.Name)).toLowerCase());
  const classes = forSale.map((c) => {
    const own = classLine(String(c.Name)).toLowerCase();
    const name = String(c.Name).toLowerCase();
    const tail = (p: string) => escapeRegex(p).replace(/ /g, ".");
    const options = [...[...name].map((_, n) => tail(name.slice(0, n + 1))), ...pieces(name, 2, 8).map((p) => `.*${tail(p)}`), `${tail(name)}$`, ...pieces(name, 2, 8).filter((p) => name.endsWith(p)).map((p) => `.*${tail(p)}$`)];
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
  const singles = pieces(text, 2, 10).filter((p) => hasLetter(p) && !p.includes("\u0000"));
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
  const wordsOf = (list: string) => wordList(words, list);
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
  const usesSingular = cs("AtlasModUsesRemaining");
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
  const corpus = new Corpus(background, ...rareNames(words, dir));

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
    const singles = pieces(lower, 2, 10).filter(hasLetter).map(escapeRegex);
    const short = pieces(lower, 2, 5).filter(hasLetter);
    const pairs = short.flatMap((a) => short.filter((x) => lower.indexOf(x, lower.indexOf(a) + a.length) >= 0).map((x) => `${escapeRegex(a)}.*${escapeRegex(x)}`));
    const fits = (expr: string) => {
      const re = new RegExp(expr, "i");
      return mine.every((l) => re.test(l)) && !foreign.some((l) => re.test(l)) && !corpus.straddles(expr).length;
    };
    const frag = [...new Set([...singles, ...pairs])].sort((x, y) => x.length - y.length).find(fits) ?? followedBy(lower, mine, foreign, fits);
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
    const [pre, post] = usesLabel.toLowerCase().split("{0}");
    const shapes = [usesLabel, usesSingular].map((t) => new RegExp(`^${t.split("{0}").map(escapeRegex).join("\\d+")}$`, "i"));
    const allLines = [...list.flatMap((g) => g.texts.flat()).flatMap(samples), ...corpus.lines].filter((l) => !shapes.some((r) => r.test(l)));
    const own = Array.from({ length: 29 }, (_, i) => usesLabel.replace("{0}", String(i + 2)));
    const lefts = pre ? [...[...pre].map((_, k) => escapeRegex(pre.slice(pre.length - 1 - k))), `^${escapeRegex(pre)}`] : ["^"];
    const rights = post ? [...[...post].map((_, k) => escapeRegex(post.slice(0, k + 1))), `${escapeRegex(post)}$`] : ["$"];
    const options = lefts.flatMap((l) => rights.map((r) => [l, r] as [string, string])).filter((o) => hasLetter(o.join(""))).sort((x, y) => x.join("").length - y.join("").length);
    uses = options.find(([l, r]) => {
      const re = new RegExp(`${l}\\d+${r}`, "i");
      return own.every((x) => re.test(x)) && !allLines.some((x) => re.test(x));
    });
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
  const wordsOf = (list: string) => wordList(words, list);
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
  const small = new Corpus(ownLines);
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
  const corpus = new Corpus(background, ...rareNames(words, dir));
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
  const wordsOf = (list: string) => wordList(words, list);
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
  const solve = (template: string, own: string[], isOwn: (l: string) => boolean, fallbacks: string[] = []) => {
    const foreign = lower.filter(([l]) => !isOwn(l)).map(([l]) => l);
    const fits = (frag: string) => {
      const re = new RegExp(frag, "i");
      return own.every((l) => re.test(l)) && !foreign.some((l) => re.test(l));
    };
    const solved = solveShortestFragment(template, own, foreign).fragment;
    const frag = [solved, ...fallbacks].find(fits);
    if (!frag) throw new Error(`${game} ultimatum: no fragment for ${template}: ${solved}`);
    return frag;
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
    const frag = solve(sacrificeLine(x.name, x.amounts[0]), own, (l) => own.includes(l));
    if (x.amounts.length < 2) return { id: x.id, name: x.name, frag };
    const amounts = x.amounts.map((n) => {
      const line = sacrificeLine(x.name, n);
      const ends = [...line].map((_, i) => `${escapeRegex(line.toLowerCase().slice(-(i + 1)))}$`);
      return { n, frag: solve(line, [line], (l) => l === line, ends) };
    });
    return { id: x.id, name: x.name, frag, amounts };
  });
  const outFamilies: UltimatumFamily[] = [...families.values()].map((f) => {
    const tiers = [...f.tiers].sort((a, b) => a[0] - b[0]).map(([tier, t]) => ({ id: t.id, tier, name: t.name, text: t.text, frag: solve(t.name, [t.name], (l) => l === t.name) }));
    const names = tiers.map((t) => t.name);
    const roman = `^${escapeRegex(f.name.toLowerCase())}( [ivx]|$)`;
    const frag = tiers.length > 1 ? solve(f.name, names, (l) => names.includes(l), [roman, `(${tiers.map((t) => t.frag).join("|")})`]) : tiers[0].frag;
    return { id: tiers[0].id, name: f.name, frag, tiers };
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
  const corpus = new Corpus(background, ...rareNames(words, dir));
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
  const wordsOf = (list: string) => wordList(words, list);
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
  const flavourOf = new Map(table("FlavourText").map((f) => [String(f.Id), unwrap(plain(String(f.Text ?? "")))]));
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
  const rare = rareNames(words, dir);
  const heist = new Corpus(heistLines, ...rare);
  const world = new Corpus(
    [...heistLines, ...[...classes.values()].map((c) => `${cs("ItemDisplayStringClass")}: ${c}`), ...bases.map((b) => String(b.name)), ...wordsOf("UNIQUE_ITEM"), ...wordsOf("ITEM_PREFIX"), ...wordsOf("ITEM_SUFFIX"), ...otherItems],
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
  const wordsOf = (list: string) => wordList(words, list);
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
      if (!hasLetter(name) || name.startsWith("[") || gems.some((x) => x.name === name)) continue;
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
    (readJson(join(statDir, f)) as Row[]).flatMap((entry) => (entry[statKey(dir)] ?? []).flatMap((v: Row) => splitLines(String(v.string ?? "").replace(/\{\d+(?::[^}]*)?\}/g, "1"))));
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
  const corpus = new Corpus([...gemLines, ...sharedStatLines, ...background], ...rareNames(words, dir));
  const modLines = [...new Set(rows(readJson(join(dir, "mods.min.json"))).flatMap((m) => splitLines(m.text)))];

  const gemOnly = new Corpus([...gemLines, ...sharedStatLines]);
  for (const g of gems) g.frag = solveLines(gemOnly, g.name, [g.name], (l) => l.toLowerCase() === g.name.toLowerCase());
  const notLevel = new Set([...levelLines, ...maxLines]);
  const levelFrag = labelFrag(levelWord, /: \d+/, [...gemOnly.lines, ...background].filter((l) => !notLevel.has(l)));
  const qualityFrag = labelFrag(qualityWord, /: \+\d+%/, [...gemOnly.lines, ...background].filter((l) => !qualityLines.includes(l)));
  const maxOwn = [...maxLines, ...fromGemMax];
  const isMax = (l: string) => maxOwn.includes(l) || /\(max\)$/i.test(l);
  const max = (() => {
    try {
      return solveLines(gemOnly, maxLines[19], maxOwn, isMax);
    } catch {
      return [...new Set([solveLines(gemOnly, maxLines[19], maxLines, isMax), solveLines(gemOnly, fromGemMax[0], fromGemMax, isMax)])].join("|");
    }
  })();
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

type PickSpec = { items: (Omit<PickItem, "frag"> & { shows: string[] })[]; lines: string[]; facets: string[]; labels: Record<string, Record<string, string>>; kinds: string[] };
const englishDir = (dir: string) => (existsSync(join(dir, "lang.json")) ? String(readJson(join(dir, "lang.json")).en) : dir);
const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "");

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
  const flavour = new Map(table("FlavourText").map((f) => [String(f.Id), unwrap(String(f.Text ?? ""))]));
  const words = table("Words");
  const wordsOf = (list: string) => wordList(words, list);
  const splitLines = (text: unknown) => plain(String(text ?? "")).split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
  const classLine = (id: string) => `${cs("ItemDisplayStringClass")}: ${classes.get(id)}`;
  const rarityLine = (id: string) => `${cs("ItemDisplayStringRarity")}: ${cs(id)}`;
  const stackLines = (max: number) => [...new Set([1, 2, max].filter((n) => n <= max))].map((n) => `${cs("ItemDisplayStackSize")}: ${n}/${max}`);
  const flavourOf = (base: Row | undefined) => splitLines(flavour.get(String(base?.FlavourTextKey?.Id)) ?? "");
  const common = [cs("ItemDisplayStackDescription"), `${cs("ItemDisplayStringNote")}: ~price 5 chaos`, `${cs("ItemDisplayStringNote")}: ~b/o 1 divine`];
  return { table, cs, classes, baseTypes, currency, flavourOf, words, wordsOf, splitLines, classLine, rarityLine, stackLines, common };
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
    if (!hasLetter(name) || name.startsWith("[") || items.some((x) => x.name === name)) continue;
    const c = t.currency.get(String(b.Id));
    const desc = String(c?.Description ?? "");
    const raw = desc.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
    const shown = raw.map((l) => stripMarkup(l).trim()).filter(Boolean);
    const shows = [...raw, ...shown, ...t.flavourOf(b), ...t.stackLines(Number(c?.StackSize ?? 1))];
    items.push({ id: String(b.Id).split("/").pop()!, name, kinds: [kindOf(desc)], facets: {}, note: shown.join(", "), shows });
    lines.push(name, ...shows);
  }
  if (items.length < 400) throw new Error(`cards: only ${items.length}`);
  return { items, lines, facets: [], labels: {}, kinds: ["currency", "unique", "gem", "item", "card", "other"] };
}

function beastSpec(dir: string): PickSpec {
  const t = pickTables(dir);
  const varieties = new Map(t.table("MonsterVarieties").map((m) => [String(m.Id), m]));
  const genus = new Map(t.table("BestiaryGenus").map((g) => [String(g.Id), g]));
  const groups = new Map(t.table("BestiaryGroups").map((g) => [String(g.Id), g]));
  const families = new Map(t.table("BestiaryFamilies").map((f) => [String(f.Id), f]));
  const englishNames = new Map(rows(readJson(join(englishDir(dir), "tables", "MonsterVarieties.json"))).map((m) => [String(m.Id), String(m.Name ?? "").trim()]));
  const englishLabel = new Map(["BestiaryGenus", "BestiaryGroups", "BestiaryFamilies"].flatMap((n) => rows(readJson(join(englishDir(dir), "tables", `${n}.json`))).map((r) => [`${n}/${r.Id}`, slug(String(r.Name ?? ""))] as const)));
  const label = (id: string, v: unknown) => `${t.cs(id)}: ${v}`;
  const labels: PickSpec["labels"] = { family: {}, group: {}, genus: {} };
  const items: PickSpec["items"] = [];
  for (const r of t.table("BestiaryCapturableMonsters")) {
    const id = String(r.MonsterVarietiesKey?.Id ?? "");
    const name = String(varieties.get(id)?.Name ?? "").trim();
    const english = englishNames.get(id) ?? "";
    if (!hasLetter(name) || !hasLetter(english) || name.startsWith("[")) continue;
    const ge = genus.get(String(r.BestiaryGenusKey?.Id));
    const gr = groups.get(String(r.BestiaryGroupsKey?.Id ?? ge?.BestiaryGroupsKey?.Id));
    const fa = families.get(String(gr?.BestiaryFamiliesKey?.Id));
    const kinds = [/\/LeagueBestiary\//.test(id) ? "red" : "", /\/LeagueHarvest\//.test(id) ? "harvest" : ""].filter(Boolean);
    const known = items.find((x) => x.id === slug(english) || x.name === name);
    if (known) {
      for (const k of kinds) if (!known.kinds.includes(k)) known.kinds.push(k);
      continue;
    }
    const facets: Record<string, string> = {};
    for (const [f, n, row] of [["family", "BestiaryFamilies", fa], ["group", "BestiaryGroups", gr], ["genus", "BestiaryGenus", ge]] as const) {
      const key = englishLabel.get(`${n}/${row?.Id}`);
      if (row?.Name && key) {
        facets[f] = key;
        labels[f][key] ??= String(row.Name);
      }
    }
    const shows = [ge && label("ItemDisplayMonsterGenus", ge.Name), gr && label("ItemDisplayMonsterGroup", gr.Name), fa && label("ItemDisplayMonsterFamily", fa.Name)].filter((l): l is string => !!l);
    items.push({ id: slug(english), name, kinds, facets, ...(ge?.Name ? { note: String(ge.Name) } : {}), shows });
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
  return { items, lines, facets: ["family", "group", "genus"], labels, kinds: ["red", "harvest"] };
}

function tattooSpec(dir: string, stats: StatText, runegrafts: boolean): PickSpec {
  const t = pickTables(dir);
  const overrides = t.table("PassiveSkillOverrides");
  const targets = t.table("PassiveSkillTattooTargetSets");
  const replaces = (set: Row | undefined) =>
    !set ? [] : set.Qualifier
      ? [`${set.Qualifier} (augmented)`, String(set.Qualifier)].map((q) => t.cs("TattooDisplayReplacesSpecific").replace("{0}", q).replace("{1}", String(set.Name)))
      : [t.cs("TattooDisplayReplaces").replace("{0}", String(set.Name))];
  const tribes = new Map(t.table("AncestralTrialTribes").map((r) => [String(r.Id), r]));
  const englishTargets = rows(readJson(join(englishDir(dir), "tables", "PassiveSkillTattooTargetSets.json")));
  const labels: PickSpec["labels"] = { group: {}, target: {} };
  const items: PickSpec["items"] = [];
  const lines = [t.classLine("StackableCurrency"), t.rarityLine("ItemDisplayStringCurrency"), ...t.common];
  for (const r of t.table("PassiveSkillTattoos")) {
    const base = t.baseTypes.get(String(r.Tattoo?.Id));
    const name = String(base?.Name ?? "").trim();
    if (!hasLetter(name) || name.startsWith("[") || String(r.Tattoo?.Id).includes("/Runegraft") !== runegrafts || items.some((x) => x.name === name)) continue;
    const o = overrides[r.Override?.RowIndex] ?? {};
    const set = targets[r.Set?.RowIndex];
    const ids: string[] = o.Stats?.Ids ?? [];
    const statLines = stats.lines(ids.map((id, i) => [id, Number(o.StatValues?.[i] ?? 0)]));
    const c = t.currency.get(String(r.Tattoo?.Id));
    const shows = [...replaces(set), ...statLines, ...t.splitLines(c?.Directions), ...t.stackLines(Number(c?.StackSize ?? 1)), ...t.flavourOf(base)];
    const facets: Record<string, string> = {};
    const tribe = tribes.get(String(r.Tattoo?.Id).match(/\/AncestralTattoo([A-Z][a-z]+)\d+$/)?.[1] ?? "");
    if (tribe?.Name) {
      facets.group = String(tribe.Id);
      labels.group[String(tribe.Id)] = String(tribe.Name);
    }
    const target = slug(String(englishTargets[r.Set?.RowIndex]?.Name ?? ""));
    if (set?.Name && target) {
      facets.target = target;
      labels.target[target] ??= String(set.Name);
    }
    items.push({ id: String(r.Tattoo?.Id).split("/").pop()!, name, kinds: [], facets, note: statLines.join(", "), shows });
    lines.push(name, ...shows);
  }
  if (items.length < (runegrafts ? 20 : 80)) throw new Error(`${runegrafts ? "runegrafts" : "tattoos"}: only ${items.length}`);
  const facets = ["group", "target"].filter((f) => new Set(items.map((x) => x.facets[f]).filter(Boolean)).size > 1);
  for (const x of items) for (const f of Object.keys(x.facets)) if (!facets.includes(f)) delete x.facets[f];
  return { items, lines, facets, labels: Object.fromEntries(facets.map((f) => [f, labels[f]])), kinds: [] };
}

function monsterNames(words: Row[], dir: string): [names: string[], titled: string[]] {
  const english = langOf(dir) === "en";
  const listed = (list: string) => words.filter((w) => w.Wordlist?.Id === list).map((w) => ({ forms: wordForms(w), gender: GENDER[String(w.Inflection)] ?? String(w.Inflection ?? "") }));
  const formFor = (forms: Record<string, string>, gender: string) => forms[gender] ?? forms[""] ?? Object.values(forms)[0];
  const [prefixes, suffixes, titles] = ["MONSTER_PREFIX", "MONSTER_SUFFIX", "MONSTER_TITLE"].map(listed);
  const names = new Set<string>();
  const titled = new Set<string>();
  for (const sfx of suffixes) {
    const tail = Object.values(sfx.forms)[0];
    for (const pre of prefixes) {
      const p = formFor(pre.forms, sfx.gender);
      if (p.startsWith(" ")) names.add(tail.trim() + p);
      else names.add(p + tail);
      if (!english && !/[\s-]$/.test(p) && !p.startsWith(" ")) names.add(`${p} ${tail.trim()}`);
    }
    for (const t of titles) {
      const x = formFor(t.forms, sfx.gender);
      titled.add(tail + x);
      if (!english) titled.add(x + tail);
    }
  }
  if (!english) for (const pre of prefixes) for (const t of titles) for (const p of new Set(Object.values(pre.forms))) titled.add(p + formFor(t.forms, ""));
  return [[...names], [...titled]];
}

class NameCorpus {
  private glued: string;
  private titled: string;
  private spaced: string;
  constructor(item: string[], monster: [string[], string[]]) {
    this.glued = monster[0].join("\n");
    this.titled = monster[1].join("\n");
    this.spaced = item.join("\n");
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
    ...valdoLines(dir, new Map(t.table("ClientStrings").map((r) => [String(r.Id), plain(String(r.Text ?? ""))])), t.wordsOf("UNIQUE_ITEM")),
  ];
  return { lines, bases };
}

function magicNames(dir: string): string[] {
  const named = rows(readJson(join(dir, "mods.min.json"))).filter((m) => m.name && (m.generation_type === "prefix" || m.generation_type === "suffix"));
  return [...new Set(named.map((m) => (m.generation_type === "prefix" ? `${String(m.name)} Base` : `Base ${String(m.name)}`)))];
}

function pickNames(dir: string): NameCorpus {
  const t = pickTables(dir);
  return new NameCorpus(rareNames(t.words, dir)[0], monsterNames(t.words, dir));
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

function buildPages(game: Game, dir: string, version: string, outDir: string, tag: string) {
  const page = game === "poe1" ? "maps" : "waystones";
  const out = { version, ...buildMaps(game, dir) };
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, `${page}.json`), JSON.stringify(out, null, 1) + "\n");
  const clashes = out.mods.filter((m) => m.clash).length;
  console.log(`${tag}: ${page} ${out.mods.length} mods, ${clashes} without a unique fragment`);
  const vendor = { version, ...buildVendor(game, dir) };
  writeFileSync(join(outDir, "vendor.json"), JSON.stringify(vendor, null, 1) + "\n");
  const stats = vendor.stats.flat();
  console.log(`${tag}: vendor ${stats.length} stats (${stats.filter((s) => s.min).length} with minimums), ${vendor.classes.length} classes`);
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
    console.log(`${tag}: heist ${heist.jobs.length} jobs, ${heist.values.length} values, ${heist.rogues.length} rogues, types ${heist.types.map((t) => t.frag).join(" ")}, probe ${heistProbe}`);
    const ultBuilt = buildUltimatum(game, dir, others("ultimatum"));
    const gemsBuilt = buildGems(game, dir, others("gems"));
    const gemsData = { version, ...gemsBuilt.data! };
    writeFileSync(join(outDir, "gems.json"), JSON.stringify(gemsData, null, 1) + "\n");
    const gemProbe = compileGems(gemsData, { ...emptyGems(), gems: [gemsData.gems[0].id], level: [20, null], quality: [null, 10] }).query;
    const gemLongest = Math.max(...gemsData.gems.map((g) => g.frag.length));
    console.log(`${tag}: gems ${gemsData.gems.length}, scope ${gemsData.scope}, max ${gemsData.max}, longest fragment ${gemLongest}, probe ${gemProbe}`);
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
      const picks: PickData = { version, scope: "", kinds: spec.kinds, facets: spec.facets, labels: spec.labels, items };
      writeFileSync(join(outDir, `${page}.json`), JSON.stringify(picks, null, 1) + "\n");
      const longest = items.reduce((a, b) => (b.frag.length > a.frag.length ? b : a));
      console.log(`${tag}: ${page} ${items.length}, longest ${longest.name} ${longest.frag}, ${items.filter((x) => x.also).length} find other ${page}, ${items.filter((x) => x.shared).length} share a name`);
    }
    const probe = compileUltimatum(ult, { ...emptyUltimatum(), avoid: [ult.families[0].tiers[0].id], rewards: ["currency"], sacrifices: [ult.sacrifices[0].id] }).query;
    writeFileSync(join(outDir, "ultimatum.json"), JSON.stringify(ult, null, 1) + "\n");
    const longest = Math.max(...[...ult.families.flatMap((f) => [f.frag, ...f.tiers.map((t) => t.frag)]), ...ult.sacrifices.map((x) => x.frag)].map((f) => f.length));
    console.log(`${tag}: ultimatum ${ult.families.length} modifier families, ${ult.sacrifices.length} sacrifices, base ${ult.base}, longest fragment ${longest}, probe ${probe}`);
  }
  if (game === "poe2") {
    const chaos = { version, ...buildChaos(game, dir) };
    const probe = compileChaos(chaos, { ...emptyChaos(), level: [75, null], trials: [10], fates: ["victorious"] }).query;
    writeFileSync(join(outDir, "chaos.json"), JSON.stringify(chaos, null, 1) + "\n");
    console.log(`${tag}: chaos ${chaos.lengths.map((l) => l.length).join("/")} trials, base ${chaos.base}, probe ${probe}`);
  }
  for (const spec of AFFIX_PAGES[game]) {
    const data = { version, ...buildAffix(game, dir, spec) };
    writeFileSync(join(outDir, `${spec.page}.json`), JSON.stringify(data, null, 1) + "\n");
    const frags = data.mods.map((m) => m.frag.length);
    console.log(`${tag}: ${spec.page} ${data.mods.length} mods (${data.mods.filter((m) => m.min).length} with minimums), ${data.bases.length} bases, longest fragment ${Math.max(...frags)}`);
  }
}

const only = flag("--lang");
for (const game of games) {
  const dir = exportGame(game);
  const version = dir.split(/[\\/]/).pop()!.replace(/-stripped$/, "");
  const outDir = join("src", "lib", "regex", "data", game);
  if (!only || only === "en") buildPages(game, dir, version, outDir, `${game} ${version}`);
  for (const lang of LANGS.filter((l) => !only || l.code === only)) {
    const ldir = await exportLang(game, dir, lang);
    if (ldir) buildPages(game, ldir, version, join(outDir, lang.code), `${game} ${version} ${lang.code}`);
  }
}
