import { anyOf, atLeast, between, joinTerms, span, term } from "./search";

export type GemKind = "skill" | "support" | "awakened" | "transfigured" | "vaal";
export const GEM_KINDS: GemKind[] = ["skill", "support", "awakened", "transfigured", "vaal"];
export type GemChoice = { id: string; name: string; frag: string; kinds: GemKind[] };
export type GemsData = {
  version: string;
  scope: string;
  level: [string, string];
  max: string;
  quality: [string, string];
  maxLevel: number;
  maxQuality: number;
  gems: GemChoice[];
};

export interface GemsState {
  gems: string[];
  kinds: GemKind[];
  level: [number | null, number | null];
  max: boolean;
  quality: [number | null, number | null];
  custom: string;
}

export function emptyGems(): GemsState {
  return { gems: [], kinds: [], level: [null, null], max: false, quality: [null, null], custom: "" };
}

const count = (v: unknown, floor: number) => (typeof v === "number" && Number.isInteger(v) && v >= floor ? v : null);

export function parseGems(raw: unknown): GemsState {
  const s = emptyGems();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  if (Array.isArray(r.gems)) s.gems = r.gems.filter((x): x is string => typeof x === "string");
  if (Array.isArray(r.kinds)) s.kinds = GEM_KINDS.filter((k) => (r.kinds as unknown[]).includes(k));
  if (Array.isArray(r.level)) s.level = [count(r.level[0], 1), count(r.level[1], 1)];
  s.max = r.max === true;
  if (Array.isArray(r.quality)) s.quality = [count(r.quality[0], 0), count(r.quality[1], 0)];
  if (typeof r.custom === "string") s.custom = r.custom;
  return s;
}

export const showGem = (gem: GemChoice, kinds: GemKind[]) => !kinds.length || gem.kinds.some((k) => kinds.includes(k));

function qualityTerm(data: GemsData, [lo, hi]: GemsState["quality"]): string {
  const q = span(lo, hi, 0, data.maxQuality);
  if (!q) return "";
  const [pre, post] = data.quality;
  if (q[0] > 0) return term(`${pre}${q[1] >= data.maxQuality ? atLeast(q[0]) : between(q[0], q[1])}${post}`);
  return term(`${pre}${atLeast(q[1] + 1)}${post}`, true);
}

export function compileGems(data: GemsData, s: GemsState): { query: string; terms: string[] } {
  const names = data.gems.filter((g) => s.gems.includes(g.id)).map((g) => g.frag);
  const lv = span(s.level[0], s.level[1], 1, data.maxLevel);
  const filters = [
    lv ? term(`${data.level[0]}${between(lv[0], lv[1])}${data.level[1]}`) : "",
    s.max ? term(data.max) : "",
    qualityTerm(data, s.quality),
  ].filter(Boolean);
  const picked = [term(anyOf(names)), ...filters].filter(Boolean);
  const terms = [...(picked.length ? [term(data.scope), ...picked] : []), s.custom.trim()].filter(Boolean);
  return { query: joinTerms(terms), terms };
}
