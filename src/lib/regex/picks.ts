import { anyOf, joinTerms, term } from "./search";

export const QUERY_LIMIT = 250;

export type PickItem = { id: string; name: string; frag: string; kinds: string[]; facets: Record<string, string>; note?: string; also?: string[]; shared?: true };
export type PickData = { version: string; scope: string; kinds: string[]; facets: string[]; labels: Record<string, Record<string, string>>; items: PickItem[] };

export interface PickState {
  picks: string[];
  kinds: string[];
  facets: Record<string, string>;
  part: number;
  custom: string;
}

export function emptyPicks(): PickState {
  return { picks: [], kinds: [], facets: {}, part: 0, custom: "" };
}

const strings = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

export function parsePicks(raw: unknown): PickState {
  const s = emptyPicks();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  s.picks = strings(r.picks);
  s.kinds = strings(r.kinds);
  if (r.facets && typeof r.facets === "object" && !Array.isArray(r.facets))
    s.facets = Object.fromEntries(Object.entries(r.facets).filter((e): e is [string, string] => typeof e[1] === "string" && !!e[1]));
  if (typeof r.part === "number" && Number.isInteger(r.part) && r.part > 0) s.part = r.part;
  if (typeof r.custom === "string") s.custom = r.custom;
  return s;
}

export const showPick = (data: PickData, item: PickItem, s: PickState) =>
  (!s.kinds.length || item.kinds.some((k) => s.kinds.includes(k))) && Object.entries(s.facets).every(([f, v]) => !data.labels[f]?.[v] || item.facets[f] === v);

function build(data: PickData, frags: string[], custom: string): string[] {
  return [...(frags.length ? [term(data.scope), term(anyOf(frags))] : []), custom].filter(Boolean);
}

export function compilePicks(data: PickData, s: PickState, limit = QUERY_LIMIT): { query: string; terms: string[]; parts: number; part: number } {
  const frags = data.items.filter((x) => s.picks.includes(x.id)).map((x) => x.frag);
  const custom = s.custom.trim();
  const groups: string[][] = [];
  for (const f of frags) {
    const last = groups[groups.length - 1];
    if (last && joinTerms(build(data, [...last, f], custom)).length <= limit) last.push(f);
    else groups.push([f]);
  }
  const part = Math.min(s.part, Math.max(0, groups.length - 1));
  const terms = build(data, groups[part] ?? [], custom);
  return { query: joinTerms(terms), terms, parts: Math.max(1, groups.length), part };
}
