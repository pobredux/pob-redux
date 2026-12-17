import { anyOf, atLeast, between, joinTerms, RARITIES, rarityTerm, span, term, type Rarity } from "./search";

export type MapsMod = { id: string; affix: "prefix" | "suffix"; text: string[]; frag: string; clash?: true; shares?: string[]; tags: string[] };
export type MapsProp = { id: string; label: string; frag: string };
export type MapsFixed = Record<"corrupted" | "unidentified" | "normal" | "magic" | "rare" | "unique", string>;
export type MapsData = { version: string; className: string; mods: MapsMod[]; props: MapsProp[]; counts?: MapsProp[]; fixed: MapsFixed; tier: [string, string] };

export type Tri = "any" | "yes" | "no";
export type MapRarity = Rarity;
export const MAP_RARITIES = RARITIES;

export interface MapsState {
  avoid: string[];
  want: string[];
  wantAll: boolean;
  mins: Record<string, number>;
  minsAll: boolean;
  round: boolean;
  rarity: MapRarity[];
  corrupted: Tri;
  unidentified: Tri;
  tier: [number | null, number | null];
  counts: Record<string, [number | null, number | null]>;
  custom: string;
}

export function emptyMaps(): MapsState {
  return { avoid: [], want: [], wantAll: false, mins: {}, minsAll: true, round: false, rarity: [], corrupted: "any", unidentified: "any", tier: [null, null], counts: {}, custom: "" };
}

const strings = (v: unknown) => (Array.isArray(v) ? v.filter((s): s is string => typeof s === "string") : []);
const num = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : null);
const tri = (v: unknown): Tri => (v === "yes" || v === "no" ? v : "any");
const pair = (v: unknown): [number | null, number | null] => (Array.isArray(v) ? [num(v[0]), num(v[1])] : [null, null]);

export function parseMaps(raw: unknown): MapsState {
  const s = emptyMaps();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  s.avoid = strings(r.avoid);
  s.want = strings(r.want).filter((id) => !s.avoid.includes(id));
  s.wantAll = r.wantAll === true;
  s.minsAll = r.minsAll !== false;
  s.round = r.round === true;
  for (const [k, v] of Object.entries((r.mins as Record<string, unknown>) ?? {})) if (num(v) !== null && (v as number) > 0) s.mins[k] = v as number;
  for (const [k, v] of Object.entries((r.counts as Record<string, unknown>) ?? {})) s.counts[k] = pair(v);
  s.rarity = strings(r.rarity).filter((x): x is MapRarity => (MAP_RARITIES as string[]).includes(x));
  s.corrupted = tri(r.corrupted);
  s.unidentified = tri(r.unidentified);
  s.tier = pair(r.tier);
  s.custom = typeof r.custom === "string" ? r.custom : "";
  return s;
}

export const MAX_TIER = 16;

export function compileMaps(data: MapsData, s: MapsState): { query: string; terms: string[] } {
  const frag = new Map(data.mods.map((m) => [m.id, m.frag]));
  const frags = (ids: string[]) => ids.map((id) => frag.get(id)).filter((f): f is string => !!f);
  const terms: string[] = [];

  const want = frags(s.want);
  if (s.wantAll) terms.push(...want.map((f) => term(f)));
  else terms.push(term(anyOf(want)));

  const mins = data.props.filter((p) => (s.mins[p.id] ?? 0) > 0).map((p) => `${p.frag}${atLeast(s.mins[p.id], s.round)}%`);
  if (s.minsAll) terms.push(...mins.map((f) => term(f)));
  else terms.push(term(anyOf(mins)));

  for (const c of data.counts ?? []) {
    const r = span(...(s.counts[c.id] ?? [null, null]), 0, 9);
    if (r) terms.push(term(`${c.frag}${between(...r)}$`));
  }

  terms.push(rarityTerm(data.fixed, s.rarity));

  const tier = span(s.tier[0], s.tier[1], 1, MAX_TIER);
  if (tier) terms.push(term(`${data.tier[0]}${between(...tier)}${data.tier[1]}`));

  if (s.corrupted !== "any") terms.push(term(data.fixed.corrupted, s.corrupted === "no"));
  if (s.unidentified !== "any") terms.push(term(data.fixed.unidentified, s.unidentified === "no"));

  terms.push(term(anyOf(frags(s.avoid)), true));
  if (s.custom.trim()) terms.push(s.custom.trim());

  const kept = terms.filter(Boolean);
  return { query: joinTerms(kept), terms: kept };
}
