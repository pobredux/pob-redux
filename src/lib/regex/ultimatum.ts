import { anyOf, atLeast, between, joinTerms, term } from "./search";

export type UltimatumChoice = { id: string; name: string; frag: string };
export type UltimatumSacrifice = UltimatumChoice & { amounts?: { n: number; frag: string }[] };
export type UltimatumTier = UltimatumChoice & { tier: number; text: string };
export type UltimatumFamily = { id: string; name: string; frag: string; tiers: UltimatumTier[] };
export type UltimatumData = {
  version: string;
  base: string;
  level: [string, string];
  unique: string;
  challenges: UltimatumChoice[];
  rewards: UltimatumChoice[];
  sacrifices: UltimatumSacrifice[];
  families: UltimatumFamily[];
};

export const UNIQUE_REWARD = "unique";

export interface UltimatumState {
  level: [number | null, number | null];
  challenges: string[];
  skip: string[];
  rewards: string[];
  sacrifices: string[];
  amounts: Record<string, number[]>;
  avoid: string[];
  custom: string;
}

export function emptyUltimatum(): UltimatumState {
  return { level: [null, null], challenges: [], skip: [], rewards: [], sacrifices: [], amounts: {}, avoid: [], custom: "" };
}

export function parseUltimatum(raw: unknown): UltimatumState {
  const s = emptyUltimatum();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  const level = (v: unknown) => (typeof v === "number" && Number.isInteger(v) && v > 0 ? v : null);
  const ids = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);
  if (Array.isArray(r.level)) s.level = [level(r.level[0]), level(r.level[1])];
  s.challenges = ids(r.challenges);
  s.skip = ids(r.skip).filter((id) => !s.challenges.includes(id));
  s.rewards = ids(r.rewards);
  s.sacrifices = ids(r.sacrifices);
  if (r.amounts && typeof r.amounts === "object") {
    for (const [id, list] of Object.entries(r.amounts as Record<string, unknown>)) {
      const ns = Array.isArray(list) ? list.filter((n): n is number => Number.isInteger(n) && n > 0) : [];
      if (ns.length) s.amounts[id] = ns;
    }
  }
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

export function sacrificeFrags(x: UltimatumSacrifice, picked: number[] | undefined): string[] {
  const chosen = (x.amounts ?? []).filter((a) => picked?.includes(a.n));
  return chosen.length && chosen.length < (x.amounts?.length ?? 0) ? chosen.map((a) => a.frag) : [x.frag];
}

type Compiled = { query: string; terms: string[] };

export function compileUltimatum(data: UltimatumData, s: UltimatumState): Compiled {
  const picked = data.challenges.filter((c) => s.challenges.includes(c.id));
  if (!picked.length) return compileWith(data, s, [], data.challenges.filter((c) => s.skip.includes(c.id)));
  if (picked.length === data.challenges.length) return compileWith(data, s, [], []);
  // Every item names one challenge, so skipping the others finds the same items and is often shorter.
  const want = compileWith(data, s, picked, []);
  const rest = compileWith(data, s, [], data.challenges.filter((c) => !picked.includes(c)));
  return rest.query.length < want.query.length ? rest : want;
}

function compileWith(data: UltimatumData, s: UltimatumState, want: UltimatumChoice[], skip: UltimatumChoice[]): Compiled {
  const negatives = [...skip.map((c) => c.frag), ...avoidFrags(data, s.avoid)];
  const positives: string[] = [];
  if (want.length) positives.push(term(anyOf(want.map((c) => c.frag))));
  const sacrifices = data.sacrifices.filter((x) => s.sacrifices.includes(x.id));
  const wanted = new Set(s.rewards.filter((id) => id === UNIQUE_REWARD || data.rewards.some((r) => r.id === id)));
  if (sacrifices.length) wanted.add("currency");
  if (wanted.size) {
    const rewards = data.rewards.filter((r) => wanted.has(r.id) && !(r.id === "currency" && sacrifices.length)).map((r) => r.frag);
    positives.push(term(anyOf([...rewards, ...sacrifices.flatMap((x) => sacrificeFrags(x, s.amounts[x.id])), ...(wanted.has(UNIQUE_REWARD) ? [data.unique] : [])])));
  }
  positives.push(term(levelBody(data, s.level)));
  const filters = [...(negatives.length ? [term(anyOf(negatives), true)] : []), ...positives.filter(Boolean)];
  const terms = [...(filters.length ? [term(data.base), ...filters] : []), s.custom.trim()].filter(Boolean);
  return { query: joinTerms(terms), terms };
}
