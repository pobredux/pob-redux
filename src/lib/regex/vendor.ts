import { anyOf, atLeast, between, joinTerms, RARITIES, rarityTerm, term, type Rarity } from "./search";

export type VendorName = { name: string; lo: number; hi: number; level: number; frag?: string };
export type VendorStat = { id: string; text: string; frag: string; min?: [string, string]; names?: VendorName[] };
export type VendorClass = { id: string; name: string; frag: string };
export type VendorLabels = { sockets: string; quality: string; className: string; itemLevel?: string; reqLevel?: string };
export type VendorData = {
  version: string;
  links: boolean;
  stats: VendorStat[][];
  classes: VendorClass[];
  labels: VendorLabels;
  fixed: Record<Rarity, string>;
};

export type LinkPick = { size: number; r: number; g: number; b: number };
export type LevelSpan = [number | null, number | null];

export interface VendorState {
  want: string[];
  mins: Record<string, number>;
  wantAll: boolean;
  links: LinkPick[];
  sockets: number | null;
  quality: number | null;
  rarity: Rarity[];
  classes: string[];
  itemLevel: LevelSpan;
  reqLevel: LevelSpan;
  names: boolean;
  custom: string;
}

export const MAX_SOCKETS = 6;
export const COLOURS = ["r", "g", "b"] as const;

export function emptyVendor(): VendorState {
  return { want: [], mins: {}, wantAll: false, links: [], sockets: null, quality: null, rarity: [], classes: [], itemLevel: [null, null], reqLevel: [null, null], names: false, custom: "" };
}

const strings = (v: unknown) => (Array.isArray(v) ? v.filter((s): s is string => typeof s === "string") : []);
const int = (v: unknown, lo: number, hi: number) => (typeof v === "number" && Number.isInteger(v) && v >= lo && v <= hi ? v : null);
const levels = (v: unknown): LevelSpan => (Array.isArray(v) ? [int(v[0], 1, 100), int(v[1], 1, 100)] : [null, null]);

export function linkPick(size: number, r = 0, g = 0, b = 0): LinkPick {
  const clamp = (n: number) => Math.max(0, Math.min(MAX_SOCKETS, Math.floor(n) || 0));
  const colours = { r: clamp(r), g: clamp(g), b: clamp(b) };
  const used = colours.r + colours.g + colours.b;
  return { size: Math.max(2, Math.min(MAX_SOCKETS, Math.max(clamp(size), used))), ...colours };
}

export const linkUsed = (p: LinkPick) => p.r + p.g + p.b;

export function linkLabel(p: LinkPick): string {
  const slots = [...COLOURS.flatMap((c) => Array<string>(p[c]).fill(c.toUpperCase())), ...Array<string>(Math.max(0, p.size - linkUsed(p))).fill("*")];
  return slots.join("-");
}

export function parseVendor(raw: unknown): VendorState {
  const s = emptyVendor();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  s.want = strings(r.want);
  s.wantAll = r.wantAll === true;
  for (const [k, v] of Object.entries((r.mins as Record<string, unknown>) ?? {})) {
    const n = int(v, 1, 9999);
    if (n !== null) s.mins[k] = n;
  }
  s.links = (Array.isArray(r.links) ? r.links : [])
    .filter((p): p is Record<string, number> => !!p && typeof p === "object")
    .map((p) => linkPick(Number(p.size), Number(p.r), Number(p.g), Number(p.b)));
  s.sockets = int(r.sockets, 1, MAX_SOCKETS);
  s.quality = int(r.quality, 1, 100);
  s.rarity = strings(r.rarity).filter((x): x is Rarity => (RARITIES as string[]).includes(x));
  s.classes = strings(r.classes);
  s.itemLevel = levels(r.itemLevel);
  s.reqLevel = levels(r.reqLevel);
  s.names = r.names === true;
  s.custom = typeof r.custom === "string" ? r.custom : "";
  return s;
}

const repeat = (body: string, n: number) => (n === 1 ? body : `(${body}){${n}}`);
const chain = (n: number) => (n === 2 ? "\\w-\\w" : `(\\w-){${n - 1}}\\w`);

// Sockets in one linked group are joined by "-" and groups by spaces, so \S* never leaves a group.
export function linkBody(label: string, p: LinkPick): string {
  const need = COLOURS.filter((c) => p[c] > 0);
  const count = (c: (typeof COLOURS)[number]) => repeat(`\\S*${c}`, p[c]);
  if (!need.length) return `${label}.*${chain(p.size)}`;
  if (p.size > linkUsed(p)) return `${label}.*\\s${need.map((c) => `(?=${count(c)})`).join("")}${chain(p.size)}`;
  const last = need[need.length - 1];
  return `${label}.*\\s${need.slice(0, -1).map((c) => `(?=${count(c)})`).join("")}${count(last)}`;
}

export function socketsBody(data: VendorData, n: number): string {
  if (data.links) return n === 1 ? `${data.labels.sockets}.*\\w` : `${data.labels.sockets}.*${repeat("\\w[\\s-]", n - 1)}\\w`;
  return `${data.labels.sockets}${repeat("\\s\\S", n)}`;
}

function levelBody(label: string | undefined, [lo, hi]: LevelSpan, end: string): string {
  if (!label || (lo === null && hi === null)) return "";
  const from = lo ?? 1;
  if (hi !== null && hi < from) return "";
  return `${label}${hi === null ? atLeast(from) : between(from, hi)}${end}`;
}

function classTerm(data: VendorData, ids: string[]): string {
  const alts = data.classes.filter((c) => ids.includes(c.id)).map((c) => c.frag);
  if (!alts.length) return "";
  return term(`${data.labels.className}${alts.length === 1 ? alts[0] : `(${alts.join("|")})`}`);
}

export function statBody(stat: VendorStat, min: number | undefined): string {
  return min && stat.min ? `${stat.min[0]}${atLeast(min)}${stat.min[1]}` : stat.frag;
}

export function nameBody(stat: VendorStat, min: number | undefined, level: number | null): string | null {
  const tiers = (stat.names ?? []).filter((t) => (!min || !stat.min || t.hi >= min) && (level === null || t.level <= level));
  if (!tiers.length || tiers.some((t) => !t.frag)) return null;
  return anyOf(tiers.map((t) => t.frag!));
}

// Only magic items show their affixes in the name line, so a rare-only search keeps the stat text.
export function wantBody(stat: VendorStat, s: VendorState): string {
  const text = statBody(stat, s.mins[stat.id]);
  if (!s.names || (s.rarity.length && !s.rarity.includes("magic"))) return text;
  const names = nameBody(stat, s.mins[stat.id], s.itemLevel[1]);
  return names !== null && term(names).length < term(text).length ? names : text;
}

export function compileVendor(data: VendorData, s: VendorState): { query: string; terms: string[] } {
  const stats = new Map(data.stats.flat().map((x) => [x.id, x]));
  const wants = [
    ...s.want.map((id) => stats.get(id)).filter((x): x is VendorStat => !!x).map((x) => wantBody(x, s)),
    ...(data.links ? s.links.map((p) => linkBody(data.labels.sockets, p)) : []),
    s.sockets ? socketsBody(data, s.sockets) : "",
    s.quality ? `${data.labels.quality}${atLeast(s.quality)}%` : "",
  ].filter(Boolean);

  const terms = [
    ...(s.wantAll ? wants.map((w) => term(w)) : [term(anyOf(wants))]),
    classTerm(data, s.classes),
    rarityTerm(data.fixed, s.rarity),
    term(levelBody(data.labels.itemLevel, s.itemLevel, "$")),
    term(levelBody(data.labels.reqLevel, s.reqLevel, "\\b")),
    s.custom.trim(),
  ].filter(Boolean);
  return { query: joinTerms(terms), terms };
}
