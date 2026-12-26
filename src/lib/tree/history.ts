export type TreeChangeKind = "alloc" | "dealloc" | "move";

export interface TreeSnapshot {
  key: string;
  allocated: Set<number>;
  weaponSets: Map<number, number>;
}

export interface TreeHistoryEntry {
  seq: number;
  nodeId: number;
  nodes: number[];
  kind: TreeChangeKind;
  /** Target weapon set for alloc/move, or previous weapon set for dealloc (0 = main tree). */
  weaponSet: number;
  prevWeaponSet: number | null;
  at: number;
}

export const MAX_TREE_HISTORY = 30;

const KIND_RANK: Record<string, number> = {
  keystone: 4,
  notable: 3,
  socket: 2,
  mastery: 2,
  normal: 1,
};

export function pickPrimaryNode(ids: number[], kindOf: (id: number) => string | undefined): number {
  let best = ids[0];
  let bestRank = KIND_RANK[kindOf(best) ?? ""] ?? 0;
  for (let i = 1; i < ids.length; i++) {
    const id = ids[i];
    const rank = KIND_RANK[kindOf(id) ?? ""] ?? 0;
    if (rank >= bestRank) {
      best = id;
      bestRank = rank;
    }
  }
  return best;
}

/**
 * Diff two consecutive tree snapshots from the same build/spec.
 * Returns `{ reset: true }` when the snapshot key changed (build, spec, or tree version).
 */
export function diffTreeChange(
  prev: TreeSnapshot | null,
  next: TreeSnapshot,
  seq: number,
  kindOf: (id: number) => string | undefined,
  at = Date.now(),
): { reset: boolean; entry: TreeHistoryEntry | null } {
  if (!prev || prev.key !== next.key) {
    return { reset: true, entry: null };
  }
  const added: number[] = [];
  const removed: number[] = [];
  const moved: number[] = [];

  for (const id of next.allocated) {
    if (!prev.allocated.has(id)) {
      added.push(id);
    } else if ((prev.weaponSets.get(id) ?? 0) !== (next.weaponSets.get(id) ?? 0)) {
      moved.push(id);
    }
  }
  for (const id of prev.allocated) {
    if (!next.allocated.has(id)) removed.push(id);
  }

  if (added.length > 0) {
    const nodeId = pickPrimaryNode(added, kindOf);
    return {
      reset: false,
      entry: { seq, nodeId, nodes: added, kind: "alloc", weaponSet: next.weaponSets.get(nodeId) ?? 0, prevWeaponSet: null, at },
    };
  }
  if (removed.length > 0) {
    const nodeId = pickPrimaryNode(removed, kindOf);
    return {
      reset: false,
      entry: { seq, nodeId, nodes: removed, kind: "dealloc", weaponSet: prev.weaponSets.get(nodeId) ?? 0, prevWeaponSet: null, at },
    };
  }
  if (moved.length > 0) {
    const nodeId = pickPrimaryNode(moved, kindOf);
    return {
      reset: false,
      entry: {
        seq,
        nodeId,
        nodes: moved,
        kind: "move",
        weaponSet: next.weaponSets.get(nodeId) ?? 0,
        prevWeaponSet: prev.weaponSets.get(nodeId) ?? 0,
        at,
      },
    };
  }
  return { reset: false, entry: null };
}

export function pushTreeHistory(list: TreeHistoryEntry[], entry: TreeHistoryEntry, limit = MAX_TREE_HISTORY): TreeHistoryEntry[] {
  return [entry, ...list].slice(0, limit);
}
