import type { Atlas } from "./planner.svelte";
import type { AtlasNode } from "./types";

const NUM = /\d+(?:\.\d+)?/g;

const fmt = (v: number) => String(Math.round(v * 100) / 100);

/** The stat lines a passive grants: a choice passive grants only its chosen option. */
export function grants(n: AtlasNode, choice: number | undefined): string[] {
  if (n.kind === "start") return [];
  if (n.choices?.length) return n.choices.find((c) => c.id === choice)?.stats ?? [];
  return n.stats;
}

/** Every line the passives grant: lines with one number that differ only in it are added together, other repeats are counted. */
export function effectLines(atlas: Atlas, ids: Iterable<number>, choices: Record<number, number>): string[] {
  const lines = new Map<string, { text: string; sum: number | null; count: number }>();
  for (const id of ids) {
    const n = atlas.byId.get(id);
    if (!n) continue;
    for (const line of grants(n, choices[id])) {
      const nums = line.match(NUM) ?? [];
      const key = nums.length === 1 ? line.replace(NUM, "#") : line;
      const cur = lines.get(key);
      if (cur) {
        cur.count++;
        if (cur.sum !== null) cur.sum += Number(nums[0]);
      } else lines.set(key, { text: key, sum: nums.length === 1 ? Number(nums[0]) : null, count: 1 });
    }
  }
  return [...lines.values()].map((l) => (l.sum !== null ? l.text.replace("#", fmt(l.sum)) : l.count > 1 ? `${l.text} (×${l.count})` : l.text));
}

export function matches(atlas: Atlas, query: string): Set<number> {
  const q = query.trim().toLowerCase();
  const out = new Set<number>();
  if (q.length < 2) return out;
  for (const n of atlas.data.nodes) {
    if (!atlas.pathable(n.id)) continue;
    const texts = [n.name, ...n.stats, ...(n.choices?.flatMap((c) => c.stats) ?? [])];
    if (texts.some((t) => t.toLowerCase().includes(q))) out.add(n.id);
  }
  return out;
}
