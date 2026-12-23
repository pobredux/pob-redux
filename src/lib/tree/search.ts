import type { TNode } from "./model";

type Term = (text: string) => boolean;
export type NodeSearch = (node: TNode, local?: string[]) => boolean;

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

function words(query: string): string[] {
  const phrases: string[] = [];
  const rest = query.replace(/"([^"]*)(?:"|$)/g, (_, phrase: string) => {
    if (phrase.trim()) phrases.push(phrase);
    return " ";
  });
  return [...phrases, ...rest.split(/\s+/).filter(Boolean)];
}

/** PoB's tree search: each word or "quoted phrase" must match the name, a stat line, the node type or the id. */
export function nodeSearch(query: string): NodeSearch | null {
  const q = query.trim().toLowerCase();
  if (q.length < (/[\u3040-\u9fff\uac00-\ud7af\u0e00-\u0e7f]/.test(q) ? 1 : 2)) return null;
  const oils = /^oil:(.*)$/.exec(q);
  const list = words(oils ? oils[1] : q);
  if (!list.length) return null;
  const terms = list.map(term);
  if (oils) {
    return (n) => {
      const recipe = n.recipe?.map((r) => r.replace(/Oil$/, "").toLowerCase());
      return !!recipe && terms.every((t) => recipe.some(t));
    };
  }
  return (n, local = []) => {
    const texts = [n.name, ...n.stats, ...(n.masteryEffects?.flatMap((e) => e.stats) ?? []), ...(n.isVariant ? (n.options?.flatMap((o) => [o.name, ...o.stats]) ?? []) : []), ...local, n.kind].map((t) => t.toLowerCase());
    return terms.every((t, i) => list[i] === String(n.id) || texts.some(t));
  };
}
