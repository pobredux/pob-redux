import type { AtlasFile, AtlasNode } from "./types";

export interface Milestone {
  at: number;
  label: string;
}

export interface Plan {
  steps: number[];
  /** Node id -> the chosen effect's id. */
  choices: Record<number, number>;
  milestones: Milestone[];
  /** Passives an optimised route has to keep. */
  locked?: number[];
  title: string;
  notes: string;
}

export const emptyPlan = (): Plan => ({ steps: [], choices: {}, milestones: [], locked: [], title: "", notes: "" });

export type Click = { mode: "take" | "blocked" | "refund"; ids: Set<number> };

type Snapshot = Pick<Plan, "steps" | "choices" | "milestones"> & { cursor: number; locked: number[] };

const HISTORY = 200;

export class Atlas {
  readonly data: AtlasFile;
  readonly byId: Map<number, AtlasNode>;
  readonly roots: Set<number>;

  constructor(data: AtlasFile) {
    this.data = data;
    this.byId = new Map(data.nodes.map((n) => [n.id, n]));
    this.roots = new Set(data.roots);
  }

  pathable(id: number) {
    const n = this.byId.get(id);
    return !!n && n.kind !== "mastery" && n.kind !== "start";
  }

  /** The nodes to add, nearest the tree first, so that `target` connects to `taken`; null when nothing connects. */
  path(target: number, taken: ReadonlySet<number>): number[] | null {
    if (taken.has(target)) return [];
    if (!this.pathable(target)) return null;
    const prev = new Map<number, number | null>([[target, null]]);
    const queue = [target];
    for (let i = 0; i < queue.length; i++) {
      const cur = queue[i];
      for (const nb of this.byId.get(cur)!.links) {
        if (taken.has(nb)) {
          const out: number[] = [];
          for (let c: number | null = cur; c !== null; c = prev.get(c) ?? null) out.push(c);
          return out;
        }
        if (prev.has(nb) || !this.pathable(nb)) continue;
        prev.set(nb, cur);
        queue.push(nb);
      }
    }
    return null;
  }

  /** `steps` reordered as little as possible so each one links to a start or an earlier step; unreachable ones are dropped. */
  ordered(steps: readonly number[]): number[] {
    const placed = new Set(this.roots);
    const out: number[] = [];
    let waiting: number[] = [];
    const linked = (id: number) => this.byId.get(id)!.links.some((l) => placed.has(l));
    const place = (id: number) => {
      placed.add(id);
      out.push(id);
      for (let next = waiting.find(linked); next !== undefined; next = waiting.find(linked)) {
        const w = next;
        waiting = waiting.filter((x) => x !== w);
        placed.add(w);
        out.push(w);
      }
    };
    for (const id of new Set(steps)) {
      if (!this.pathable(id) || placed.has(id)) continue;
      if (linked(id)) place(id);
      else waiting.push(id);
    }
    return out;
  }

  /** The nodes from `tree` out to the nearest of `goals`, nearest the tree first, through pathable nodes and `within` when given. */
  private reach(tree: ReadonlySet<number>, goals: ReadonlySet<number>, within?: ReadonlySet<number>): number[] | null {
    const prev = new Map<number, number | null>();
    const queue: number[] = [];
    for (const t of tree) {
      prev.set(t, null);
      queue.push(t);
    }
    for (let i = 0; i < queue.length; i++) {
      const cur = queue[i];
      if (goals.has(cur) && !tree.has(cur)) {
        const out: number[] = [];
        for (let c: number | null = cur; c !== null && !tree.has(c); c = prev.get(c) ?? null) out.push(c);
        return out.reverse();
      }
      for (const nb of this.byId.get(cur)?.links ?? []) {
        if (prev.has(nb) || !this.pathable(nb) || (within && !within.has(nb))) continue;
        prev.set(nb, cur);
        queue.push(nb);
      }
    }
    return null;
  }

  private grow(tree: Set<number>, goals: ReadonlySet<number>): Set<number> | null {
    const left = new Set([...goals].filter((g) => !tree.has(g)));
    while (left.size) {
      const add = this.reach(tree, left);
      if (!add) return null;
      for (const id of add) {
        tree.add(id);
        left.delete(id);
      }
    }
    return tree;
  }

  private prune(tree: Set<number>, goals: ReadonlySet<number>) {
    for (let changed = true; changed; ) {
      changed = false;
      for (const id of tree) {
        if (this.roots.has(id) || goals.has(id)) continue;
        if (this.byId.get(id)!.links.filter((l) => tree.has(l)).length <= 1) {
          tree.delete(id);
          changed = true;
        }
      }
    }
  }

  private reroute(tree: Set<number>, goals: ReadonlySet<number>): Set<number> {
    let best = tree;
    for (let round = 0, better = true; better && round < 8; round++) {
      better = false;
      for (const g of goals) {
        const rest = new Set(best);
        rest.delete(g);
        const others = new Set([...goals].filter((x) => x !== g));
        this.prune(rest, others);
        const linked = this.connected(rest);
        if ([...others].some((x) => !linked.has(x))) continue;
        const add = this.reach(rest, new Set([g]));
        if (add && rest.size + add.length < best.size) {
          for (const id of add) rest.add(id);
          best = rest;
          better = true;
        }
      }
    }
    return best;
  }

  /** The locked nodes, notables, keystones, wormholes and end nodes of `steps`, in order: what an optimised route has to keep. */
  goals(steps: readonly number[], locked: ReadonlySet<number>): number[] {
    const inPlan = new Set([...this.roots, ...steps]);
    return steps.filter((id) => {
      const n = this.byId.get(id)!;
      return locked.has(id) || n.kind !== "normal" || n.links.filter((l) => inPlan.has(l)).length <= 1;
    });
  }

  /** `steps` with fewer nodes that still reach every one of `goals`, the goals in their old order; null when none is shorter. */
  shorter(steps: readonly number[], goals: readonly number[]): number[] | null {
    const want = new Set(goals);
    const current = new Set([...this.roots, ...steps]);
    this.prune(current, want);
    const tries = [this.reroute(current, want), this.grow(new Set(this.roots), want)].filter((t): t is Set<number> => !!t).map((t) => this.reroute(t, want));
    const tree = tries.reduce((a, b) => (b.size < a.size ? b : a));
    const placed = new Set(this.roots);
    const out: number[] = [];
    for (const g of goals) {
      for (const id of this.reach(placed, new Set([g]), tree) ?? []) {
        placed.add(id);
        out.push(id);
      }
    }
    return out.length < steps.length && goals.every((g) => placed.has(g)) ? out : null;
  }

  /** The members of `allocated` still linked to a start through other members. */
  connected(allocated: ReadonlySet<number>): Set<number> {
    const keep = new Set<number>();
    const queue = [...this.roots];
    const seen = new Set(queue);
    for (let i = 0; i < queue.length; i++) {
      for (const nb of this.byId.get(queue[i])?.links ?? []) {
        if (seen.has(nb) || !allocated.has(nb)) continue;
        seen.add(nb);
        keep.add(nb);
        queue.push(nb);
      }
    }
    return keep;
  }
}

export class Planner {
  readonly atlas: Atlas;
  readonly points: number | null;
  steps = $state<number[]>([]);
  choices = $state<Record<number, number>>({});
  milestones = $state<Milestone[]>([]);
  locked = $state.raw<ReadonlySet<number>>(new Set());
  title = $state("");
  notes = $state("");
  /** How many steps the tree shows as taken; the rest are drawn as still to come. */
  cursor = $state(0);

  readonly index = $derived(new Map(this.steps.map((id, i) => [id, i])));
  readonly planned = $derived(new Set(this.steps));
  readonly taken: Set<number>;
  readonly inTree: Set<number>;

  private past = $state.raw<Snapshot[]>([]);
  private future = $state.raw<Snapshot[]>([]);
  readonly canUndo = $derived(this.past.length > 0);
  readonly canRedo = $derived(this.future.length > 0);

  constructor(atlas: Atlas) {
    this.atlas = atlas;
    this.points = atlas.data.points;
    this.taken = $derived(new Set([...atlas.roots, ...this.steps.slice(0, this.cursor)]));
    this.inTree = $derived(new Set([...atlas.roots, ...this.steps]));
  }

  open(id: number) {
    if (this.taken.has(id) || !this.atlas.pathable(id)) return false;
    return this.atlas.byId.get(id)!.links.some((l) => this.taken.has(l));
  }

  click(id: number): Click | null {
    if (!this.atlas.pathable(id)) return null;
    if (this.taken.has(id)) return { mode: "refund", ids: this.refunds(id) };
    const path = this.atlas.path(id, this.taken);
    if (!path?.length) return null;
    const fresh = path.filter((p) => !this.planned.has(p)).length;
    const blocked = this.points !== null && this.steps.length + fresh > this.points;
    return { mode: blocked ? "blocked" : "take", ids: new Set(path) };
  }

  refunds(id: number): Set<number> {
    const rest = new Set(this.steps);
    rest.delete(id);
    const keep = this.atlas.connected(rest);
    return new Set(this.steps.filter((s) => !keep.has(s)));
  }

  /** Takes the path to `id` at the cursor, or refunds `id` and everything that only it connected. */
  toggle(id: number) {
    const c = this.click(id);
    if (!c || c.mode === "blocked") return;
    this.record();
    if (c.mode === "refund") this.remove(c.ids);
    else this.insert([...c.ids]);
  }

  private insert(path: number[]) {
    const add = new Set(path);
    const head = this.steps.slice(0, this.cursor);
    const tail = this.steps.slice(this.cursor);
    const shift = (at: number) => (at <= this.cursor ? at : at + add.size - tail.slice(0, at - this.cursor).filter((s) => add.has(s)).length);
    this.milestones = this.milestones.map((m) => ({ ...m, at: shift(m.at) }));
    this.steps = [...head, ...path, ...tail.filter((s) => !add.has(s))];
    this.cursor = head.length + path.length;
  }

  private remove(ids: ReadonlySet<number>) {
    const before = (at: number) => this.steps.slice(0, at).filter((s) => ids.has(s)).length;
    this.milestones = this.milestones.map((m) => ({ ...m, at: m.at - before(m.at) }));
    this.cursor -= before(this.cursor);
    this.steps = this.atlas.ordered(this.steps.filter((s) => !ids.has(s)));
    this.choices = Object.fromEntries(Object.entries(this.choices).filter(([k]) => !ids.has(Number(k))));
    this.locked = new Set([...this.locked].filter((id) => !ids.has(id)));
  }

  choose(id: number, effect: number | null) {
    if ((this.choices[id] ?? null) === effect) return;
    this.record();
    const next = { ...this.choices };
    if (effect === null) delete next[id];
    else next[id] = effect;
    this.choices = next;
  }

  canPick(id: number) {
    return this.planned.has(id) || this.click(id)?.mode === "take";
  }

  pick(id: number, effect: number) {
    if (this.planned.has(id)) return this.choose(id, this.choices[id] === effect ? null : effect);
    const c = this.click(id);
    if (c?.mode !== "take") return;
    this.record();
    this.insert([...c.ids]);
    this.choices = { ...this.choices, [id]: effect };
  }

  /** Locks or unlocks a planned passive; one outside the plan is taken with its path first. */
  toggleLock(id: number) {
    if (this.planned.has(id)) return this.lockAll([id]);
    const c = this.click(id);
    if (c?.mode !== "take") return;
    this.record();
    this.insert([...c.ids]);
    this.locked = new Set([...this.locked, id]);
  }

  allLocked(ids: Iterable<number>) {
    const mine = [...ids].filter((id) => this.planned.has(id));
    return mine.length > 0 && mine.every((id) => this.locked.has(id));
  }

  /** Locks the planned passives among `ids`, or unlocks them when all are locked. */
  lockAll(ids: Iterable<number>) {
    const mine = new Set([...ids].filter((id) => this.planned.has(id)));
    if (!mine.size) return;
    this.record();
    this.locked = this.allLocked(mine) ? new Set([...this.locked].filter((id) => !mine.has(id))) : new Set([...this.locked, ...mine]);
  }

  /** Swaps the plan for a shorter route to the same goals and returns the points saved. */
  optimise(): number {
    const goals = this.atlas.goals(this.steps, this.locked);
    const next = this.atlas.shorter(this.steps, goals);
    if (!next) return 0;
    const saved = this.steps.length - next.length;
    const want = new Set(goals);
    const reached = (list: readonly number[], at: number) => list.slice(0, at).filter((id) => want.has(id)).length;
    const after = (count: number) => {
      if (count === 0) return 0;
      let seen = 0;
      for (let i = 0; i < next.length; i++) if (want.has(next[i]) && ++seen === count) return i + 1;
      return next.length;
    };
    this.record();
    this.milestones = this.milestones.map((m) => ({ ...m, at: after(reached(this.steps, m.at)) }));
    this.cursor = this.cursor >= this.steps.length ? next.length : after(reached(this.steps, this.cursor));
    const kept = new Set(next);
    this.choices = Object.fromEntries(Object.entries(this.choices).filter(([k]) => kept.has(Number(k))));
    this.steps = next;
    return saved;
  }

  setCursor(k: number) {
    this.cursor = Math.max(0, Math.min(this.steps.length, Math.round(k)));
  }

  addMilestone(label: string) {
    this.record();
    this.milestones = [...this.milestones, { at: this.cursor, label }].sort((a, b) => a.at - b.at);
  }

  renameMilestone(i: number, label: string) {
    this.milestones = this.milestones.map((m, j) => (j === i ? { ...m, label } : m));
  }

  removeMilestone(i: number) {
    this.record();
    this.milestones = this.milestones.filter((_, j) => j !== i);
  }

  reset() {
    if (!this.steps.length && !this.milestones.length) return;
    this.record();
    this.steps = [];
    this.choices = {};
    this.milestones = [];
    this.locked = new Set();
    this.cursor = 0;
  }

  undo() {
    const prev = this.past.at(-1);
    if (!prev) return;
    this.future = [...this.future, this.snapshot()];
    this.past = this.past.slice(0, -1);
    this.restore(prev);
  }

  redo() {
    const next = this.future.at(-1);
    if (!next) return;
    this.past = [...this.past, this.snapshot()];
    this.future = this.future.slice(0, -1);
    this.restore(next);
  }

  private snapshot(): Snapshot {
    return { steps: [...this.steps], choices: { ...this.choices }, milestones: this.milestones.map((m) => ({ ...m })), cursor: this.cursor, locked: [...this.locked] };
  }

  private restore(s: Snapshot) {
    this.steps = s.steps;
    this.choices = s.choices;
    this.milestones = s.milestones;
    this.locked = new Set(s.locked);
    this.cursor = s.cursor;
  }

  private record() {
    this.past = [...this.past.slice(1 - HISTORY), this.snapshot()];
    this.future = [];
  }

  plan(): Plan {
    return {
      steps: [...this.steps],
      choices: { ...this.choices },
      milestones: this.milestones.map((m) => ({ ...m })),
      locked: [...this.locked],
      title: this.title,
      notes: this.notes,
    };
  }

  /** Loads a plan, keeping only nodes this tree still has and that still connect, in their order. */
  load(p: Plan) {
    this.steps = this.atlas.ordered(p.steps);
    const n = this.steps.length;
    const kept = new Set(this.steps);
    this.choices = Object.fromEntries(
      Object.entries(p.choices).filter(([k, v]) => kept.has(Number(k)) && this.atlas.byId.get(Number(k))?.choices?.some((c) => c.id === v)),
    );
    this.milestones = p.milestones.map((m) => ({ label: m.label, at: Math.max(0, Math.min(m.at, n)) })).sort((a, b) => a.at - b.at);
    this.locked = new Set((p.locked ?? []).filter((id) => kept.has(id)));
    this.title = p.title;
    this.notes = p.notes;
    this.cursor = n;
    this.past = [];
    this.future = [];
  }
}
