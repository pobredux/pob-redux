import type { LoadoutKind, LoadoutOp, LoadoutSet, LoadoutTable, LoadoutTree } from "$lib/engine.svelte";

export const SET_KINDS: LoadoutKind[] = ["items", "skills", "config"];

type Uses = Record<LoadoutKind, string | null>;

export interface DraftSet {
  key: string;
  /** Null until Apply creates it. */
  id: number | null;
  from: string | null;
  name: string;
  was: string;
  size: number;
  active: boolean;
  wornBy: string | null;
  /** Made from a loadout's cell, so it goes away once no loadout uses it. */
  auto: boolean;
  dropped: boolean;
  kept: boolean;
}

export interface DraftTree {
  key: string;
  index: number | null;
  from: string | null;
  name: string;
  was: string;
  uses: Uses;
  had: Uses;
  gone: boolean;
  active: boolean;
  version: string | null;
  label: string;
  points: number;
}

export interface Draft {
  trees: DraftTree[];
  sets: Record<LoadoutKind, DraftSet[]>;
  next: number;
}

const usesOf = (t: LoadoutTree): Uses => ({
  items: t.items == null ? null : `${t.items}`,
  skills: t.skills == null ? null : `${t.skills}`,
  config: t.config == null ? null : `${t.config}`,
});

const draftSet = (s: LoadoutSet): DraftSet => ({
  key: `${s.id}`,
  id: s.id,
  from: null,
  name: s.name || "Default",
  was: s.name || "Default",
  size: s.size,
  active: s.active,
  wornBy: s.wornBy,
  auto: false,
  dropped: false,
  kept: false,
});

export function draftOf(table: LoadoutTable): Draft {
  return {
    trees: table.trees.map((t) => ({
      key: `${t.index}`,
      index: t.index,
      from: null,
      name: t.name || "Default",
      was: t.name || "Default",
      uses: usesOf(t),
      had: usesOf(t),
      gone: false,
      active: t.active,
      version: t.version,
      label: t.ascendancy ?? t.className ?? "",
      points: t.points,
    })),
    sets: { items: table.items.map(draftSet), skills: table.skills.map(draftSet), config: table.config.map(draftSet) },
    next: 1,
  };
}

export const liveTrees = (d: Draft) => d.trees.filter((t) => !t.gone);
export const usersOf = (d: Draft, kind: LoadoutKind, s: DraftSet) => liveTrees(d).filter((t) => t.uses[kind] === s.key);
export const setByKey = (d: Draft, kind: LoadoutKind, key: string | null) => d.sets[kind].find((s) => s.key === key);

export const shownSets = (d: Draft, kind: LoadoutKind) => d.sets[kind].filter((s) => !s.auto || d.trees.some((t) => t.uses[kind] === s.key));

/** Sets that Apply deletes, each with the name of the deleted loadout it goes with, or "" when deleted on its own. */
export function goneSets(d: Draft, kind: LoadoutKind): Map<string, string> {
  const out = new Map<string, string>();
  const shown = shownSets(d, kind);
  for (const s of shown) if (s.dropped) out.set(s.key, "");
  for (const t of d.trees) {
    const s = t.gone ? setByKey(d, kind, t.uses[kind]) : undefined;
    if (!s || out.has(s.key) || s.kept || s.wornBy || usersOf(d, kind, s).length || shown.length - out.size < 2) continue;
    out.set(s.key, t.name);
  }
  return out;
}

export const liveSets = (d: Draft, kind: LoadoutKind) => {
  const gone = goneSets(d, kind);
  return shownSets(d, kind).filter((s) => !gone.has(s.key));
};

export function freeName(names: string[], base: string) {
  if (!names.includes(base)) return base;
  for (let i = 2; ; i++) if (!names.includes(`${base} ${i}`)) return `${base} ${i}`;
}

export function addSet(d: Draft, kind: LoadoutKind, base: string, source?: DraftSet, auto = false): DraftSet {
  const name = freeName(liveSets(d, kind).map((s) => s.name), base);
  const from = source ? (source.id === null ? source.from : source.key) : null;
  const key = `new${d.next++}`;
  d.sets[kind].push({ key, id: null, from, name, was: name, size: source?.size ?? 0, active: false, wornBy: null, auto, dropped: false, kept: false });
  return setByKey(d, kind, key)!;
}

export function addTree(d: Draft, base: string, source?: DraftTree): DraftTree {
  const name = freeName(liveTrees(d).map((t) => t.name), base);
  const uses: Uses = { items: null, skills: null, config: null };
  for (const kind of SET_KINDS) {
    const own = source && setByKey(d, kind, source.uses[kind]);
    if (!source || own) uses[kind] = addSet(d, kind, name, own, true).key;
  }
  const from = source ? (source.index === null ? source.from : source.key) : null;
  const key = `new${d.next++}`;
  d.trees.push({ key, index: null, from, name, was: name, uses, had: { ...uses }, gone: false, active: false, version: source?.version ?? null, label: source?.label ?? "", points: source?.points ?? 0 });
  return d.trees.find((t) => t.key === key)!;
}

/** `value` is "use:<key>", "copy:<key>" or "empty", as the cell's list holds them. */
export function chooseSet(d: Draft, t: DraftTree, kind: LoadoutKind, value: string) {
  const [how, key] = value.split(":");
  t.uses[kind] = how === "use" ? key : addSet(d, kind, t.name, how === "copy" ? setByKey(d, kind, key) : undefined, true).key;
}

export function renameTree(d: Draft, t: DraftTree, name: string) {
  for (const kind of SET_KINDS) {
    const s = setByKey(d, kind, t.uses[kind]);
    if (s && s.name === t.name && liveSets(d, kind).length > 1 && usersOf(d, kind, s).length === 1) s.name = name;
  }
  t.name = name;
}

export function dropTree(d: Draft, t: DraftTree) {
  if (t.index === null) d.trees = d.trees.filter((x) => x.key !== t.key);
  else t.gone = true;
}

export const canDrop = (d: Draft, kind: LoadoutKind, s: DraftSet) => !usersOf(d, kind, s).length && liveSets(d, kind).length > 1;

export function dropSet(d: Draft, kind: LoadoutKind, s: DraftSet) {
  if (!canDrop(d, kind, s)) return;
  if (s.id === null) d.sets[kind] = d.sets[kind].filter((x) => x.key !== s.key);
  else s.dropped = true;
}

export function restoreSet(s: DraftSet) {
  if (!s.dropped) s.kept = true;
  s.dropped = false;
}

export function clashes(d: Draft): Set<string> {
  const live = liveTrees(d);
  return new Set(live.filter((t) => (t.index === null || t.name !== t.was) && live.some((x) => x !== t && x.name === t.name)).map((t) => t.name));
}

export function changeCount(d: Draft): number {
  let n = 0;
  for (const t of d.trees) {
    if (t.index === null || t.gone) n++;
    else n += (t.name !== t.was ? 1 : 0) + SET_KINDS.filter((k) => t.uses[k] !== t.had[k]).length;
  }
  for (const kind of SET_KINDS) {
    const gone = goneSets(d, kind);
    for (const s of shownSets(d, kind)) {
      if (s.id === null) n += s.auto ? 0 : 1;
      else if (gone.has(s.key)) n += s.dropped ? 1 : 0;
      else if (s.name !== s.was && !usersOf(d, kind, s).some((t) => t.name === s.name && t.name !== t.was)) n++;
    }
  }
  return n;
}

export function draftOps(d: Draft): LoadoutOp[] {
  const out: LoadoutOp[] = [];
  const ref = (kind: LoadoutKind, key: string) => setByKey(d, kind, key)?.id ?? key;
  const live = liveTrees(d);
  for (const kind of SET_KINDS) {
    for (const s of liveSets(d, kind)) {
      if (s.id === null) out.push({ op: "add", kind, key: s.key, name: s.name, ...(s.from ? { from: ref(kind, s.from) } : {}) });
    }
  }
  for (const t of live) {
    if (t.index === null) continue;
    for (const kind of SET_KINDS) {
      const key = t.uses[kind];
      if (key && key !== t.had[kind]) out.push({ op: "link", tree: t.index, kind, set: ref(kind, key) });
    }
    if (t.name !== t.was) out.push({ op: "rename", tree: t.index, name: t.name, only: true });
  }
  for (const kind of SET_KINDS) {
    for (const s of liveSets(d, kind)) if (s.id !== null && s.name !== s.was) out.push({ op: "renameSet", kind, set: s.id, name: s.name });
  }
  for (const t of live) {
    if (t.index !== null) continue;
    const sets = Object.fromEntries(SET_KINDS.flatMap((kind) => (t.uses[kind] ? [[kind, { set: ref(kind, t.uses[kind]!) }]] : [])));
    out.push(t.from ? { op: "copy", tree: Number(t.from), name: t.name, ...sets } : { op: "new", name: t.name, ...sets });
  }
  for (const t of d.trees) if (t.gone && t.index !== null) out.push({ op: "drop", kind: "tree", tree: t.index });
  for (const kind of SET_KINDS) {
    const gone = goneSets(d, kind);
    for (const s of d.sets[kind]) if (s.id !== null && gone.has(s.key)) out.push({ op: "drop", kind, set: s.id });
  }
  return out;
}
