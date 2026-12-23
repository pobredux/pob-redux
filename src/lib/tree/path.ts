import type { LevellingPath, PathStep, WeaponSet } from "$lib/engine.svelte";

export interface PathView {
  alloc: Set<number>;
  sets: Map<number, WeaponSet>;
  next: PathStep[];
  nextLevel: number | null;
  /** The tree once `next` is taken; null at the end of the path. */
  goal: Set<number> | null;
}

function replay(path: LevellingPath, level: number) {
  const alloc = new Set(path.base);
  const sets = new Map<number, WeaponSet>();
  for (const s of path.steps) {
    if (s.level > level) continue;
    sets.delete(s.id);
    if (s.remove) alloc.delete(s.id);
    else {
      alloc.add(s.id);
      if (s.set) sets.set(s.id, s.set as WeaponSet);
    }
  }
  return { alloc, sets };
}

export function pathAt(path: LevellingPath, level: number): PathView {
  const later = path.steps.filter((s) => s.level > level).map((s) => s.level);
  const nextLevel = later.length ? Math.min(...later) : null;
  return {
    ...replay(path, level),
    next: path.steps.filter((s) => s.level === nextLevel).sort((a, b) => Number(b.remove) - Number(a.remove)),
    nextLevel,
    goal: nextLevel === null ? null : replay(path, nextLevel).alloc,
  };
}

export function levelBefore(path: LevellingPath, level: number): number {
  return Math.max(1, ...path.steps.filter((s) => s.level < level).map((s) => s.level));
}
