import { anyOf, atLeast, between, joinTerms, term } from "./search";

export type ChaosFate = { id: string; name: string; frag: string };
export type ChaosData = {
  version: string;
  base: string;
  name: string;
  level: [string, string];
  trials: [string, string];
  lengths: { length: number; minLevel: number }[];
  fates: ChaosFate[];
};

export interface ChaosState {
  level: [number | null, number | null];
  trials: number[];
  fates: string[];
  custom: string;
}

export const MAX_AREA_LEVEL = 100;

export function emptyChaos(): ChaosState {
  return { level: [null, null], trials: [], fates: [], custom: "" };
}

export function parseChaos(raw: unknown): ChaosState {
  const s = emptyChaos();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  const level = (v: unknown) => (typeof v === "number" && Number.isInteger(v) && v > 0 ? v : null);
  if (Array.isArray(r.level)) s.level = [level(r.level[0]), level(r.level[1])];
  if (Array.isArray(r.trials)) s.trials = r.trials.filter((x): x is number => typeof x === "number" && Number.isInteger(x) && x > 0);
  if (Array.isArray(r.fates)) s.fates = r.fates.filter((x): x is string => typeof x === "string");
  if (typeof r.custom === "string") s.custom = r.custom;
  return s;
}

export function levelBody(data: ChaosData, [lo, hi]: ChaosState["level"]): string {
  if (lo === null && hi === null) return "";
  const from = lo ?? 1;
  if (hi !== null && hi < from) return "";
  return `${data.level[0]}${hi === null ? atLeast(from) : between(from, hi)}${data.level[1]}`;
}

export function compileChaos(data: ChaosData, s: ChaosState): { query: string; terms: string[] } {
  const lengths = data.lengths.map((l) => l.length);
  const trials = s.trials.filter((t) => lengths.includes(t));
  const fates = data.fates.filter((f) => s.fates.includes(f.id));
  const filters = [
    term(levelBody(data, s.level)),
    trials.length && trials.length < lengths.length ? term(`${data.trials[0]}${trials.length === 1 ? trials[0] : `(${trials.join("|")})`}${data.trials[1]}`) : "",
    fates.length ? term(anyOf(fates.map((f) => f.frag))) : "",
  ].filter(Boolean);
  const terms = [...(filters.length ? [term(data.base), ...filters] : []), s.custom.trim()].filter(Boolean);
  return { query: joinTerms(terms), terms };
}
