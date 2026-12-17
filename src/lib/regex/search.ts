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
