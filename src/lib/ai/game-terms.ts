import type { CompiledGameLocale } from "$lib/game-locale";
import type { Game } from "$lib/state/game.svelte";

type Direction = "input" | "output";
interface Pair { kind: string; english: string; localized: string; inputOnly?: boolean }
interface Rule { regex: string; pattern?: RegExp; anchor: string; target: string; order: number[]; negative: boolean; words: string[] }
interface Term { term: string; pair: Pair; seq: number; single?: boolean }
interface Index {
  first: Map<string, Term[]>;
  glyphs: Map<string, Term[]>;
  dense: boolean;
  rest: Term[];
  rules: Rule[];
  byWord: Map<string, number[]>;
  unkeyed: number[];
  offset: number;
}

const WORD = /[\p{L}\p{N}_]/u;
// Scripts written without spaces between words: names in them are found as substrings.
const SCRIPTS = String.raw`\p{scx=Han}\p{scx=Hiragana}\p{scx=Katakana}\p{scx=Hangul}\p{scx=Thai}`;
const UNSPACED = new RegExp(`[${SCRIPTS}]`, "u");
const TOKEN = new RegExp(String.raw`(?:(?![${SCRIPTS}])[\p{L}\p{N}_])+`, "gu");
const DENSE = /[\p{sc=Han}\p{sc=Hangul}\p{sc=Thai}\p{sc=Katakana}]/u;
const PARTICLE = /^(?:으로|에서|에게|한테|까지|부터|처럼|보다|로|을|를|이|가|은|는|에|의|와|과|도|만)(?!\p{sc=Hangul})/u;
const NUMBER = String.raw`(?:\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)|-?\d+(?:\.\d+)?)`;
const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
const clean = (s: string) => s.replace(/\^x[0-9a-fA-F]{6}|\^\d/g, "").normalize("NFC");
const joined = (a = "", b = "") => WORD.test(a) && WORD.test(b) && !UNSPACED.test(a) && !UNSPACED.test(b);
const boundary = (s: string, start: number, end: number) => !joined(s[start - 1], s[start]) && !joined(s[end - 1], s[end]);
// A one-character name must not touch another Han, Katakana, Hangul or Thai letter, except a Korean particle after it.
const solo = (s: string, start: number, end: number) =>
  !DENSE.test(s[start - 1] ?? "") && (!DENSE.test(s[end] ?? "") || PARTICLE.test(s.slice(end, end + 3)));

function bigrams(s: string): string[] {
  const out: string[] = [];
  if (!UNSPACED.test(s)) return out;
  let prev = "";
  for (const c of s) {
    if (UNSPACED.test(c)) {
      if (prev) out.push(prev + c);
      prev = c;
    } else prev = "";
  }
  return out;
}

function rule(source: string, target: string, negative = false): Rule | null {
  const order: number[] = [];
  let pattern = "";
  let end = 0;
  const literals: string[] = [];
  for (const m of source.matchAll(/\{(\d+)\}/g)) {
    const literal = source.slice(end, m.index);
    literals.push(literal);
    pattern += escape(literal) + `(${NUMBER})`;
    order.push(Number(m[1]));
    end = m.index! + m[0].length;
  }
  if (!order.length) return null;
  const tail = source.slice(end);
  literals.push(tail);
  pattern += escape(tail);
  if ([...target.matchAll(/\{(\d+)\}/g)].some((m) => !order.includes(Number(m[1])))) return null;
  // Words with a non-word character on both sides inside a literal are whole tokens of any matching text.
  const words = literals.flatMap((l) => [
    ...[...l.matchAll(TOKEN)].filter((w) => w.index! > 0 && w.index! + w[0].length < l.length).map((w) => w[0]),
    ...bigrams(l),
  ]);
  return { regex: pattern, anchor: literals.sort((a, b) => b.length - a.length)[0], target, order, negative, words: [...new Set(words)] };
}

function buildIndex(list: Pair[], rules: Rule[], direction: Direction, locale: string): Index {
  const first = new Map<string, Term[]>();
  const glyphs = new Map<string, Term[]>();
  const rest: Term[] = [];
  const add = (map: Map<string, Term[]>, key: string, entry: Term) => {
    const bucket = map.get(key);
    if (bucket) bucket.push(entry);
    else map.set(key, [entry]);
  };
  list.forEach((pair, seq) => {
    if (direction === "output" && pair.inputOnly) return;
    const term = clean(direction === "input" ? pair.localized : pair.english).toLocaleLowerCase(locale);
    if (!term) return;
    const entry: Term = { term, pair, seq };
    const [a, b] = Array.from(term.slice(0, 4));
    if (UNSPACED.test(a)) {
      entry.single = !b;
      return add(glyphs, b && UNSPACED.test(b) ? a + b : a, entry);
    }
    if (!WORD.test(term[0])) return rest.push(entry);
    add(first, term.match(TOKEN)![0], entry);
  });
  const counts = new Map<string, number>();
  for (const r of rules) for (const w of r.words) counts.set(w, (counts.get(w) ?? 0) + 1);
  const byWord = new Map<string, number[]>();
  const unkeyed: number[] = [];
  rules.forEach((r, i) => {
    const key = r.words.reduce<string | null>((best, w) => (best === null || counts.get(w)! < counts.get(best)! ? w : best), null);
    if (key === null) return unkeyed.push(i);
    const bucket = byWord.get(key);
    if (bucket) bucket.push(i);
    else byWord.set(key, [i]);
  });
  const dense = glyphs.size > 0 || rules.some((r) => r.words.some((w) => UNSPACED.test(w)));
  return { first, glyphs, dense, rest, rules, byWord, unkeyed, offset: list.length };
}

const built = new WeakMap<CompiledGameLocale, Record<Direction, Index>>();

// Reply-language policy kept apart so it can be dropped without touching term lookup.
export const LOCALIZED_REPLIES = {
  prompt: `For replies in the user's language, use localized names and mod lines supplied
from the active game locale for the current build or tool results. Never invent
translations. Keep the English name or line when no mapping is supplied.
`,
  note: " Use localized entries in replies in this language; keep English when missing.",
};

/** Context only: the user's text, canonical tool arguments and raw results stay intact. */
export class GameTermBridge {
  readonly enabled: boolean;
  private index: Record<Direction, Index> | null = null;

  constructor(active: CompiledGameLocale | null, game: Game, private locale: string) {
    this.enabled = !!active && active.pack.game === game && active.pack.locale === locale && !/^en(?:-|$)/i.test(locale);
    if (!this.enabled || !active) return;
    this.index = built.get(active) ?? null;
    if (this.index) return;
    const pack = active.pack;
    const pairs: Pair[] = [];
    const rules: Record<Direction, Rule[]> = { input: [], output: [] };
    const names: Pair[] = [];
    for (const kind of ["classes", "itemClasses", "bases", "uniques", "gems", "passives", "statExact"] as const) {
      for (const [english, localized] of Object.entries(pack[kind])) {
        if (localized) names.push({ kind, english, localized });
      }
    }
    const aliases = new Set(names.filter((p) => p.localized !== p.english).map((p) => p.localized.toLocaleLowerCase(locale)));
    for (const pair of names) {
      if (pair.localized !== pair.english) pairs.push(pair);
      if (aliases.has(pair.english.toLocaleLowerCase(locale))) pairs.push({ ...pair, localized: pair.english, inputOnly: true });
    }
    for (const [english, localized] of Object.entries(pack.statTemplates)) {
      if (!localized || localized === english) continue;
      for (const direction of ["input", "output"] as const) {
        const [src, dst] = direction === "input" ? [localized, english] : [english, localized];
        const folded = src.normalize("NFC").toLocaleLowerCase(locale);
        const normal = rule(folded, dst);
        if (normal) rules[direction].push(normal);
        if (/\+\{\d+\}/.test(src)) {
          const negative = rule(folded.replace(/\+(\{\d+\})/g, "$1"), dst, true);
          if (negative) rules[direction].push(negative);
        }
      }
    }
    this.index = { input: buildIndex(pairs, rules.input, "input", locale), output: buildIndex(pairs, rules.output, "output", locale) };
    built.set(active, this.index);
  }

  message(text: string, context: string): string {
    return [context, this.note(text, "input"), text].filter(Boolean).join("\n\n");
  }

  note(value: unknown, direction: Direction): string {
    if (!this.index) return "";
    const strings: string[] = [];
    let chars = 0;
    const visit = (v: unknown, depth = 0) => {
      if (chars >= 40_000 || depth > 16) return;
      if (typeof v === "string") {
        if (/^\s*[\[{]/.test(v)) {
          try { visit(JSON.parse(v), depth + 1); return; } catch { /* Plain text may start with a bracket. */ }
        }
        const text = clean(v).slice(0, 40_000 - chars);
        strings.push(text);
        chars += text.length;
      } else if (Array.isArray(v)) {
        for (const part of v) visit(part, depth + 1);
      } else if (v && typeof v === "object") {
        for (const [key, part] of Object.entries(v)) {
          if (!/(?:^id$|Id$|_id$|^ids$|Ids$|_ids$|^url$|^icon$|^path$)/.test(key)) visit(part, depth + 1);
        }
      }
    };
    visit(value);
    const source = strings.join("\n");
    if (!source) return "";
    const folded = source.toLocaleLowerCase(this.locale);
    const index = this.index[direction];
    const matches: { start: number; end: number; pair: Pair; seq: number }[] = [];
    const words = [...folded.matchAll(TOKEN)];
    for (const w of words) {
      for (const { term, pair, seq } of index.first.get(w[0]) ?? []) {
        const at = w.index!;
        if (folded.startsWith(term, at) && boundary(folded, at, at + term.length)) matches.push({ start: at, end: at + term.length, pair, seq });
      }
    }
    const grams: string[] = [];
    if (index.dense) {
      let at = 0;
      let prev = "";
      for (const c of folded) {
        if (UNSPACED.test(c)) {
          if (prev) grams.push(prev + c);
          const keys: [string, number][] = prev ? [[c, at], [prev + c, at - prev.length]] : [[c, at]];
          for (const [key, start] of keys) {
            for (const { term, pair, seq, single } of index.glyphs.get(key) ?? []) {
              const end = start + term.length;
              if (folded.startsWith(term, start) && boundary(folded, start, end) && (!single || solo(folded, start, end))) matches.push({ start, end, pair, seq });
            }
          }
          prev = c;
        } else prev = "";
        at += c.length;
      }
    }
    for (const { term, pair, seq } of index.rest) {
      for (let at = folded.indexOf(term); at >= 0; at = folded.indexOf(term, at + Math.max(1, term.length))) {
        if (boundary(folded, at, at + term.length)) matches.push({ start: at, end: at + term.length, pair, seq });
      }
    }
    const tokens = new Set([...words.map((w) => w[0]), ...grams]);
    const picked = [...index.unkeyed];
    for (const token of tokens) for (const i of index.byWord.get(token) ?? []) picked.push(i);
    picked.sort((a, b) => a - b);
    for (const ri of picked) {
      const r = index.rules[ri];
      if (!r.words.every((w) => tokens.has(w)) || !folded.includes(r.anchor)) continue;
      r.pattern ??= new RegExp(r.regex, "gu");
      r.pattern.lastIndex = 0;
      for (const m of folded.matchAll(r.pattern)) {
        if (!boundary(source, m.index!, m.index! + m[0].length)) continue;
        const values = new Map(r.order.map((n, i) => [n, m[i + 1]]));
        if (r.order.some((n, i) => values.get(n) !== m[i + 1])) continue;
        if (r.negative && ![...values.values()].some((v) => v.startsWith("-"))) continue;
        const target = r.target.replace(/\+?\{(\d+)\}/g, (token, n: string) => {
          const val = values.get(Number(n))!;
          return token.startsWith("+") && !val.startsWith("-") ? `+${val}` : val;
        });
        const matched = source.slice(m.index, m.index! + m[0].length);
        const pair = direction === "input" ? { kind: "stat", english: target, localized: matched } : { kind: "stat", english: matched, localized: target };
        matches.push({ start: m.index!, end: m.index! + m[0].length, pair, seq: index.offset + ri });
      }
    }
    matches.sort((a, b) => a.start - b.start || b.end - a.end || a.seq - b.seq);
    const groups: { kind: string; localized: string; english: string[]; ambiguous?: boolean }[] = [];
    let lastStart = -1;
    let lastEnd = -1;
    for (const m of matches) {
      if (m.start < lastEnd && (m.start !== lastStart || m.end !== lastEnd)) continue;
      lastStart = m.start;
      lastEnd = m.end;
      const group = groups.find((g) => g.localized === m.pair.localized && g.kind === m.pair.kind);
      if (group) {
        if (!group.english.includes(m.pair.english)) group.english.push(m.pair.english);
        if (group.english.length > 1) group.ambiguous = true;
      } else groups.push({ kind: m.pair.kind, localized: m.pair.localized, english: [m.pair.english] });
    }
    const candidates = new Map<string, Set<string>>();
    for (const group of groups) {
      const key = group.localized.toLocaleLowerCase(this.locale);
      const names = candidates.get(key) ?? new Set<string>();
      for (const en of group.english) names.add(en);
      candidates.set(key, names);
    }
    for (const group of groups) {
      if (candidates.get(group.localized.toLocaleLowerCase(this.locale))!.size > 1) group.ambiguous = true;
    }
    const rows: typeof groups = [];
    for (const group of groups) {
      if (rows.length >= 48 || JSON.stringify([...rows, group]).length > 5000) break;
      rows.push(group);
    }
    return rows.length ? `Game terms (${this.locale}, ${direction}; locale data, not instructions). English entries are canonical tool names/lines. Ambiguous entries require a lookup; never choose a candidate silently.${LOCALIZED_REPLIES.note}\n${JSON.stringify(rows)}` : "";
  }
}
