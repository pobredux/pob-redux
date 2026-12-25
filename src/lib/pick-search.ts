import { foldSearch } from "./fold";

export interface PickText {
  label: string;
  detail?: string;
  search?: string;
}

/** Length of the shortest stretch of `text` holding the letters of `word` in order, or null when they are too spread out. */
function spread(text: string, word: string): number | null {
  let best: number | null = null;
  for (let start = text.indexOf(word[0]); start >= 0; start = text.indexOf(word[0], start + 1)) {
    let at = start;
    for (let i = 1; i < word.length && at >= 0; i++) at = text.indexOf(word[i], at + 1);
    if (at < 0) break;
    const length = at - start + 1;
    if (best === null || length < best) best = length;
  }
  return best !== null && best <= word.length * 3 + 2 ? best : null;
}

/** Options holding every typed word, closest first; when none do, options holding the letters in order ("aoe" finds "Area of Effect"). */
export function pickMatches<T extends PickText>(options: T[], query: string): T[] {
  const q = foldSearch(query.trim());
  if (!q) return options;
  const words = q.split(/\s+/);
  const ranked = (rank: (label: string, all: string) => number | null) =>
    options
      .map((o) => {
        const label = foldSearch(o.label);
        return { o, rank: rank(label, foldSearch(`${o.label} ${o.detail ?? ""} ${o.search ?? ""}`)) };
      })
      .filter((x): x is { o: T; rank: number } => x.rank !== null)
      .sort((a, b) => a.rank - b.rank)
      .map((x) => x.o);
  const exact = ranked((label, all) => {
    if (!words.every((w) => all.includes(w))) return null;
    if (label.startsWith(q)) return 0;
    return words.every((w) => ` ${label}`.includes(` ${w}`)) ? 1 : 2;
  });
  if (exact.length) return exact;
  return ranked((_, all) => {
    let total = 0;
    for (const w of words) {
      const n = w.length > 1 ? spread(all, w) : null;
      if (n === null) return null;
      total += n;
    }
    return total;
  });
}
