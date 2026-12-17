import { anyOf, atLeast, joinTerms, RARITIES, rarityTerm, term, type Rarity } from "./search";

export type AffixMod = { id: string; affix: "prefix" | "suffix"; text: string[]; alt?: string[]; frag: string; min?: [string, string]; on?: string[] };
export type AffixBase = { id: string; name: string; frag: string };
export type AffixData = { version: string; className: string; bases: AffixBase[]; mods: AffixMod[]; fixed?: Record<Rarity, string>; uses?: [string, string] };

export interface AffixState {
  bases: string[];
  rarity: Rarity[];
  uses: number | null;
  want: string[];
  avoid: string[];
  mins: Record<string, number>;
  wantAll: boolean;
  round: boolean;
  custom: string;
}

export function emptyAffix(): AffixState {
  return { bases: [], rarity: [], uses: null, want: [], avoid: [], mins: {}, wantAll: false, round: false, custom: "" };
}

const strings = (v: unknown) => (Array.isArray(v) ? v.filter((s): s is string => typeof s === "string") : []);
const positive = (v: unknown) => (typeof v === "number" && Number.isInteger(v) && v > 0 ? v : null);

export function parseAffix(raw: unknown): AffixState {
  const s = emptyAffix();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  s.bases = strings(r.bases);
  s.rarity = strings(r.rarity).filter((x): x is Rarity => (RARITIES as string[]).includes(x));
  s.uses = positive(r.uses);
  s.avoid = strings(r.avoid);
  s.want = strings(r.want).filter((id) => !s.avoid.includes(id));
  for (const [k, v] of Object.entries((r.mins as Record<string, unknown>) ?? {})) {
    const n = positive(v);
    if (n) s.mins[k] = n;
  }
  s.wantAll = r.wantAll === true;
  s.round = r.round === true;
  s.custom = typeof r.custom === "string" ? r.custom : "";
  return s;
}

export function modBody(mod: AffixMod, min: number | undefined, round = false): string {
  return mod.min && min && min > 1 ? `${mod.min[0]}${atLeast(min, round)}${mod.min[1]}` : mod.frag;
}

export function compileAffix(data: AffixData, s: AffixState): { query: string; terms: string[] } {
  const byId = new Map(data.mods.map((x) => [x.id, x]));
  const bodies = (ids: string[], mins: boolean) =>
    ids.flatMap((id) => {
      const mod = byId.get(id);
      return mod ? [mins ? modBody(mod, s.mins[id], s.round) : mod.frag] : [];
    });
  const terms: string[] = [];

  const want = bodies(s.want, true);
  if (s.wantAll) terms.push(...want.map((b) => term(b)));
  else terms.push(term(anyOf(want)));

  terms.push(term(anyOf(bodies(s.avoid, false)), true));

  const bases = data.bases.filter((b) => s.bases.includes(b.id));
  if (bases.length && bases.length < data.bases.length) terms.push(term(anyOf(bases.map((b) => b.frag))));

  if (data.fixed) terms.push(rarityTerm(data.fixed, s.rarity));
  if (data.uses && s.uses && s.uses > 1) terms.push(term(`${data.uses[0]}${atLeast(s.uses)}${data.uses[1]}`));
  if (s.custom.trim()) terms.push(s.custom.trim());

  const kept = terms.filter(Boolean);
  return { query: joinTerms(kept), terms: kept };
}
