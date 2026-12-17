import { anyOf, atLeast, between, joinTerms, term } from "./search";

export type UltimatumChoice = { id: string; name: string; frag: string };
export type UltimatumTier = UltimatumChoice & { tier: number; text: string };
export type UltimatumFamily = { id: string; name: string; frag: string; tiers: UltimatumTier[] };
export type UltimatumData = {
  version: string;
  base: string;
  level: [string, string];
  unique: string;
  challenges: UltimatumChoice[];
  rewards: UltimatumChoice[];
  sacrifices: UltimatumChoice[];
  families: UltimatumFamily[];
};

export const UNIQUE_REWARD = "unique";

export interface UltimatumState {
  level: [number | null, number | null];
  challenges: string[];
  rewards: string[];
  sacrifices: string[];
  avoid: string[];
  custom: string;
}

export function emptyUltimatum(): UltimatumState {
  return { level: [null, null], challenges: [], rewards: [], sacrifices: [], avoid: [], custom: "" };
}

export function parseUltimatum(raw: unknown): UltimatumState {
  const s = emptyUltimatum();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  const level = (v: unknown) => (typeof v === "number" && Number.isInteger(v) && v > 0 ? v : null);
  const ids = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  if (Array.isArray(r.level)) s.level = [level(r.level[0]), level(r.level[1])];
  s.challenges = ids(r.challenges);
  s.rewards = ids(r.rewards);
  s.sacrifices = ids(r.sacrifices);
  s.avoid = ids(r.avoid);
  if (typeof r.custom === "string") s.custom = r.custom;
  return s;
}

export function avoidFrags(data: UltimatumData, avoid: string[]): string[] {
  return data.families.flatMap((f) => {
    const picked = f.tiers.filter((t) => avoid.includes(t.id));
    return picked.length > 1 && picked.length === f.tiers.length ? [f.frag] : picked.map((t) => t.frag);
  });
}

function levelBody(data: UltimatumData, [lo, hi]: UltimatumState["level"]): string {
  if (lo === null && hi === null) return "";
  const from = lo ?? 1;
  if (hi !== null && hi < from) return "";
  return `${data.level[0]}${hi === null ? atLeast(from) : between(from, hi)}${data.level[1]}`;
}

export function compileUltimatum(data: UltimatumData, s: UltimatumState): { query: string; terms: string[] } {
  const negatives = avoidFrags(data, s.avoid);
  const positives: string[] = [];
  const challenges = data.challenges.filter((c) => s.challenges.includes(c.id));
  if (challenges.length && challenges.length < data.challenges.length) positives.push(term(anyOf(challenges.map((c) => c.frag))));
  const sacrifices = data.sacrifices.filter((x) => s.sacrifices.includes(x.id));
  const wanted = new Set(s.rewards.filter((id) => id === UNIQUE_REWARD || data.rewards.some((r) => r.id === id)));
  if (sacrifices.length) wanted.add("currency");
  if (wanted.size) {
    const rewards = data.rewards.filter((r) => wanted.has(r.id) && !(r.id === "currency" && sacrifices.length)).map((r) => r.frag);
    positives.push(term(anyOf([...rewards, ...sacrifices.map((x) => x.frag), ...(wanted.has(UNIQUE_REWARD) ? [data.unique] : [])])));
  }
  positives.push(term(levelBody(data, s.level)));
  const filters = [...(negatives.length ? [term(anyOf(negatives), true)] : []), ...positives.filter(Boolean)];
  const terms = [...(filters.length ? [term(data.base), ...filters] : []), s.custom.trim()].filter(Boolean);
  return { query: joinTerms(terms), terms };
}
