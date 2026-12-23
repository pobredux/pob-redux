import type { LevellingPath, PathStep, WeaponSet } from "$lib/engine.svelte";

export interface PathView {
  alloc: Set<number>;
  sets: Map<number, WeaponSet>;
  next: PathStep[];
  nextLevel: number | null;
  /** The tree once `next` is taken; null at the end of the path. */
  goal: Set<number> | null;
}

function replay(path: LevellingPath, taken: (s: PathStep, index: number) => boolean) {
  const alloc = new Set(path.base);
  const sets = new Map<number, WeaponSet>();
  for (const [i, s] of path.steps.entries()) {
    if (!taken(s, i)) continue;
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
    ...replay(path, (s) => s.level <= level),
    next: path.steps.filter((s) => s.level === nextLevel).sort((a, b) => Number(b.remove) - Number(a.remove)),
    nextLevel,
    goal: nextLevel === null ? null : replay(path, (s) => s.level <= nextLevel).alloc,
  };
}

/** The tree after the first `count` steps, with the finished tree as the goal. */
export function pathAfter(path: LevellingPath, count: number): PathView {
  const left = path.steps.length - count;
  return {
    ...replay(path, (_, i) => i < count),
    next: path.steps.slice(count, count + 1),
    nextLevel: left > 0 ? path.steps[count].level : null,
    goal: left > 0 ? replay(path, () => true).alloc : null,
  };
}

/** The level reached after `count` steps; ascendancy points come from trials, so they do not count. */
export function levelAfter(path: LevellingPath, count: number): number {
  return Math.max(1, ...path.steps.slice(0, count).filter((s) => !s.ascendancy).map((s) => s.level));
}

export function levelBefore(path: LevellingPath, level: number): number {
  return Math.max(1, ...path.steps.filter((s) => s.level < level).map((s) => s.level));
}
