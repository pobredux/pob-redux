import { foldSearch } from "../fold";
import type { TNode } from "./model";

type Term = (text: string) => boolean;

const CLASSES: Record<string, string> = { a: "\\p{L}", d: "\\d", l: "\\p{Ll}", p: "\\p{P}\\p{S}", s: "\\s", u: "\\p{Lu}", w: "\\p{L}\\d" };
const literal = (c: string) => c.replace(/[\\^$.*+?()[\]{}|/-]/, "\\$&");

/** Lua patterns, which PoB's search box takes, as a regular expression. */
function luaPattern(source: string): RegExp | null {
  let out = "";
  let inSet = false;
  for (let i = 0; i < source.length; i++) {
    const c = source[i];
    if (c === "%") {
      const next = source[++i];
      if (next === undefined) return null;
      out += !CLASSES[next] ? literal(next) : inSet ? CLASSES[next] : `[${CLASSES[next]}]`;
    } else if (inSet) {
      if (c === "]") inSet = false;
      out += c === "\\" || c === "[" ? `\\${c}` : c;
    } else if (c === "[") {
      inSet = true;
      out += c;
    } else if (c === "-") {
      out += i > 0 && !"(|".includes(source[i - 1]) ? "*?" : "\\-";
    } else if (c === "(") {
      out += "(?:";
    } else {
      out += ".*+?)|^$".includes(c) ? c : literal(c);
    }
  }
  try {
    return new RegExp(out, "u");
  } catch {
    return null;
  }
}

function term(word: string): Term {
  const pattern = /[%.*+?()[\]|^$-]/.test(word) ? luaPattern(word) : null;
  return (text) => text.includes(word) || (pattern?.test(text) ?? false);
}

function words(query: string): { word: string; quoted: boolean }[] {
  const phrases: string[] = [];
  const rest = query.replace(/"([^"]*)(?:"|$)/g, (_, phrase: string) => {
    if (phrase.trim()) phrases.push(phrase);
    return " ";
  });
  const loose = rest.split(/\s+/).filter(Boolean);
  return [...phrases.map((word) => ({ word, quoted: true })), ...loose.map((word) => ({ word, quoted: false }))];
}

const searchable = (q: string) => q.length >= (/[\u3040-\u9fff\uac00-\ud7af\u0e00-\u0e7f]/.test(q) ? 1 : 2);

/** The parts between commas, leaving commas inside quotes and numbers alone. */
const alternatives = (query: string) => (query.match(/(?:"[^"]*(?:"|$)|\d,\d|[^,，、"])+/g) ?? []).map((part) => part.trim()).filter(searchable);

const wordsIn = (text: string): string[] => text.match(/\p{L}+/gu) ?? [];

/** Whether `word` is at most `limit` typed, missing, extra or swapped letters away from the start of `target`. */
function typoOf(word: string, target: string, limit: number): boolean {
  let before: number[] = [];
  let row = Array.from({ length: target.length + 1 }, (_, j) => j);
  for (let i = 1; i <= word.length; i++) {
    const next = [i];
    for (let j = 1; j <= target.length; j++) {
      const same = word[i - 1] === target[j - 1];
      next[j] = Math.min(row[j] + 1, next[j - 1] + 1, row[j - 1] + (same ? 0 : 1));
      if (i > 1 && j > 1 && word[i - 1] === target[j - 2] && word[i - 2] === target[j - 1]) next[j] = Math.min(next[j], before[j - 2] + 1);
    }
    before = row;
    row = next;
  }
  return Math.min(...row) <= limit;
}

function inOrder(word: string, target: string): boolean {
  let at = -1;
  return [...word].every((c) => (at = target.indexOf(c, at + 1)) >= 0);
}

/** For a word found nowhere: a typo ("atack"), else the initials of a phrase ("aoe") or a short form ("dmg"), whichever is more common. */
function looseTerm(word: string, texts: string[]): Term | null {
  if (!/^\p{L}{3,}$/u.test(word)) return null;
  const known = [...new Set(texts.flatMap(wordsIn))].filter((w) => w[0] === word[0]);
  const oneOf = (list: string[]): Term => {
    const near = new Set(list);
    return (text) => wordsIn(text).some((w) => near.has(w));
  };
  const typos = word.length < 4 ? [] : known.filter((w) => typoOf(word, w, word.length < 8 ? 1 : 2));
  if (typos.length) return oneOf(typos);
  const initials: Term = (text) => wordsIn(text).map((w) => w[0]).join("").includes(word);
  const short = oneOf(known.filter((w) => inOrder(word, w)));
  const count = (t: Term) => texts.filter(t).length;
  const [a, b] = [count(initials), count(short)];
  return a + b === 0 ? null : a >= b ? initials : short;
}

const idPrefix = /^(?:#|id:)(\d+)$/;

/** PoB's tree search, where every word or "quoted phrase" must match, plus commas between alternatives; null when there is nothing to search for yet. */
export function findNodes(query: string, nodes: Iterable<TNode>, local: (n: TNode) => string[] = () => []): Set<number> | null {
  const q = foldSearch(query.trim());
  const oils = /^oil:(.*)$/.exec(q);
  const groups = (oils ? [oils[1].replaceAll(",", " ")] : alternatives(q)).map(words).filter((g) => g.length);
  if (!groups.length) return null;
  const rows = [...nodes].map((n) => {
    const texts = oils
      ? (n.recipe?.map((r) => r.replace(/Oil$/, "")) ?? [])
      : [n.name, ...n.stats, ...(n.masteryEffects?.flatMap((e) => e.stats) ?? []), ...(n.isVariant ? (n.options?.flatMap((o) => [o.name, ...o.stats]) ?? []) : []), ...local(n), n.kind];
    return { id: n.id, texts: texts.map(foldSearch) };
  });
  const found = new Set<number>();
  for (const group of groups) {
    const tests = group.map(({ word, quoted }) => {
      const explicitId = !quoted ? idPrefix.exec(word) : null;
      if (explicitId) {
        const wanted = Number(explicitId[1]);
        return (row: (typeof rows)[number]) => row.id === wanted;
      }
      const exact = term(word);
      const known = (row: (typeof rows)[number]) => (!quoted && word === String(row.id)) || row.texts.some(exact);
      const loose = quoted || rows.some(known) ? null : looseTerm(word, rows.flatMap((r) => r.texts));
      return loose ? (row: (typeof rows)[number]) => row.texts.some(loose) : known;
    });
    for (const row of rows) if (tests.every((t) => t(row))) found.add(row.id);
  }
  return found;
}
