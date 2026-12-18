import { stripPobText } from "$lib/pobtext";

export const setName = (title: string | null | undefined) =>
  stripPobText(title)
    .replace(/\s*\{[A-Za-z0-9,]+\}/g, "")
    .trim() || "Default";

/** The plain names of a list, with the tag kept where two would read the same. */
export function setNames(titles: (string | null | undefined)[]): string[] {
  const names = titles.map(setName);
  const count = new Map<string, number>();
  for (const n of names) count.set(n, (count.get(n) ?? 0) + 1);
  return names.map((n, i) => (count.get(n)! > 1 ? stripPobText(titles[i]).trim() || n : n));
}
