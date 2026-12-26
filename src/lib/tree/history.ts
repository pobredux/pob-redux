export type TreeChangeKind = "alloc" | "dealloc" | "move";

export interface TreeStatDelta {
  key: string;
  label: string;
  delta: number;
  suffix: string;
}

export interface TreeSnapshot {
  key: string;
  allocated: Set<number>;
  weaponSets: Map<number, number>;
  stats: Map<string, number>;
}

export interface TreeHistoryEntry {
  seq: number;
  nodeId: number;
  nodes: number[];
  kind: TreeChangeKind;
  /** Target weapon set for alloc/move, or previous weapon set for dealloc (0 = main tree). */
  weaponSet: number;
  prevWeaponSet: number | null;
  deltas: TreeStatDelta[];
  at: number;
}

export const MAX_TREE_HISTORY = 30;

const WATCHED_STATS: { key: string; label: string; suffix?: string }[] = [
  { key: "FullDPS", label: "DPS" },
  { key: "CombinedDPS", label: "DPS" },
  { key: "TotalDPS", label: "DPS" },
  { key: "TotalEHP", label: "EHP" },
  { key: "Life", label: "Life" },
  { key: "EnergyShield", label: "ES" },
  { key: "Mana", label: "Mana" },
  { key: "Spirit", label: "Spirit" },
  { key: "Armour", label: "Arm" },
  { key: "Evasion", label: "Eva" },
  { key: "FireResist", label: "Fire", suffix: "%" },
  { key: "ColdResist", label: "Cold", suffix: "%" },
  { key: "LightningResist", label: "Light", suffix: "%" },
  { key: "ChaosResist", label: "Chaos", suffix: "%" },
  { key: "Str", label: "Str" },
  { key: "Dex", label: "Dex" },
  { key: "Int", label: "Int" },
];

export function parseStatNumber(raw: string | null | undefined): number | null {
  if (!raw) return null;
  const clean = raw.replace(/\^x[0-9a-fA-F]{6}|\^[0-9a-zA-Z]/g, "").trim();
  const m = /^([+-]?\d[\d,]*(?:\.\d+)?)\s*([kmb])?\b/i.exec(clean);
  if (!m) return null;
  const base = Number(m[1].replaceAll(",", ""));
  if (!Number.isFinite(base)) return null;
  const mult = m[2] ? ({ k: 1_000, m: 1_000_000, b: 1_000_000_000 }[m[2].toLowerCase()] ?? 1) : 1;
  return base * mult;
}

export function captureSidebarStats(rows: { stat: string | null; rhs: string | null; actor?: string | null }[] | null | undefined): Map<string, number> {
  const map = new Map<string, number>();
  if (!rows) return map;
  for (const r of rows) {
    if (!r.stat || r.actor === "minion" || map.has(r.stat)) continue;
    const val = parseStatNumber(r.rhs);
    if (val !== null) map.set(r.stat, val);
  }
  return map;
}

export function diffSidebarStats(before: Map<string, number>, after: Map<string, number>, limit = 3): TreeStatDelta[] {
  const out: TreeStatDelta[] = [];
  let gotDps = false;
  for (const { key, label, suffix = "" } of WATCHED_STATS) {
    if (label === "DPS" && gotDps) continue;
    const b = before.get(key);
    const a = after.get(key);
    if (b === undefined || a === undefined) continue;
    const delta = a - b;
    if (Math.abs(delta) < 0.5) continue;
    if (label === "DPS") gotDps = true;
    out.push({ key, label, delta, suffix });
    if (out.length >= limit) break;
  }
  return out;
}

export function formatStatDelta(d: TreeStatDelta, label = d.label): string {
  const sign = d.delta > 0 ? "+" : "−";
  const abs = Math.abs(d.delta);
  const num = abs >= 1_000_000 ? `${(abs / 1_000_000).toFixed(1)}m` : abs >= 10_000 ? `${(abs / 1_000).toFixed(1)}k` : Math.round(abs).toString();
  return `${sign}${num}${d.suffix} ${label}`;
}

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
  nextSeq: () => number,
  kindOf: (id: number) => string | undefined,
  at = Date.now(),
): { reset: boolean; entries: TreeHistoryEntry[] } {
  if (!prev || prev.key !== next.key) {
    return { reset: true, entries: [] };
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

  const deltas = diffSidebarStats(prev.stats, next.stats);
  const entries: TreeHistoryEntry[] = [];

  if (removed.length > 0) {
    const nodeId = pickPrimaryNode(removed, kindOf);
    entries.push({
      seq: nextSeq(),
      nodeId,
      nodes: removed,
      kind: "dealloc",
      weaponSet: prev.weaponSets.get(nodeId) ?? 0,
      prevWeaponSet: null,
      deltas: added.length === 0 ? deltas : [],
      at,
    });
  }
  if (added.length > 0) {
    const nodeId = pickPrimaryNode(added, kindOf);
    entries.push({
      seq: nextSeq(),
      nodeId,
      nodes: added,
      kind: "alloc",
      weaponSet: next.weaponSets.get(nodeId) ?? 0,
      prevWeaponSet: null,
      deltas,
      at,
    });
  }
  if (entries.length === 0 && moved.length > 0) {
    const nodeId = pickPrimaryNode(moved, kindOf);
    entries.push({
      seq: nextSeq(),
      nodeId,
      nodes: moved,
      kind: "move",
      weaponSet: next.weaponSets.get(nodeId) ?? 0,
      prevWeaponSet: prev.weaponSets.get(nodeId) ?? 0,
      deltas,
      at,
    });
  }
  return { reset: false, entries };
}

export function pushTreeHistory(list: TreeHistoryEntry[], entry: TreeHistoryEntry, limit = MAX_TREE_HISTORY): TreeHistoryEntry[] {
  return [entry, ...list].slice(0, limit);
}
