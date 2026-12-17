import { integerRangeRegex, minIntegerRegex, wrapIfAlternation } from "./range";

// The game drops a space at either end of a quoted term, so edge spaces become \s.
export function term(body: string, negate = false): string {
  if (!body) return "";
  if (!/\s/.test(body)) return `${negate ? "!" : ""}${body}`;
  const inner = body.replace(/^ /, "\\s").replace(/ $/, "\\s");
  return `"${negate ? "!" : ""}${inner}"`;
}

export const anyOf = (parts: string[]) => [...new Set(parts.filter(Boolean))].join("|");

export const joinTerms = (terms: string[]) => terms.filter(Boolean).join(" ");

export function tidy(pattern: string): string {
  return pattern.replace(/\[0-9\]/g, "\\d").replace(/\[(\d)-(\d)\]/g, (whole, a, b) => (Number(b) === Number(a) + 1 ? `[${a}${b}]` : whole));
}

export const atLeast = (min: number, round = false) => tidy(wrapIfAlternation(minIntegerRegex(round && min >= 10 ? Math.floor(min / 10) * 10 : min)));

export const between = (lo: number, hi: number) => tidy(wrapIfAlternation(integerRangeRegex(lo, hi)));

export type Rarity = "normal" | "magic" | "rare";
export const RARITIES: Rarity[] = ["normal", "magic", "rare"];

export function rarityTerm(fixed: Record<Rarity, string>, picked: Rarity[]): string {
  const keep = RARITIES.filter((r) => picked.includes(r));
  if (!keep.length || keep.length === RARITIES.length) return "";
  const on = term(anyOf(keep.map((r) => fixed[r])));
  const off = term(anyOf(RARITIES.filter((r) => !keep.includes(r)).map((r) => fixed[r])), true);
  return off.length < on.length ? off : on;
}

export function span(lo: number | null, hi: number | null, floor: number, ceil: number): [number, number] | null {
  const a = lo ?? floor;
  const b = hi ?? ceil;
  if ((lo === null && hi === null) || (a <= floor && b >= ceil) || a > b) return null;
  return [Math.max(floor, a), Math.min(ceil, b)];
}
