import { DrawList, LINE, cssColor, type EdgePass, type RGBA, type SpriteOpts, type TreeGraph } from "$lib/plugin-api";
import { frameKey, iconKey, type NodeState } from "./art";
import type { Atlas, Planner } from "./planner.svelte";
import type { ArtPiece, AtlasFile, AtlasNode } from "./types";

type Layer = ReturnType<DrawList["layer"]>;
type LineStyle = keyof typeof LINE;

export type PreviewMode = "take" | "blocked" | "refund";

function draw(data: AtlasFile, l: Layer, key: string, x: number, y: number, o: SpriteOpts & { w?: number; h?: number } = {}) {
  const s = data.sprites[key];
  if (!s) return;
  const [sheet, sx, sy, sw, sh] = s;
  const scale = data.sheets[sheet].scale;
  const w = o.w ?? sw * scale;
  const h = o.h ?? sh * scale;
  l.sprite(sheet, { x: sx, y: sy, w: sw, h: sh }, x, y, w / 2, h / 2, o);
}

function frameSize(data: AtlasFile, n: AtlasNode): number {
  const key = frameKey(n, 0) ?? iconKey(n, false);
  const s = key ? data.sprites[key] : null;
  return s ? Math.max(s[3], s[4]) * data.sheets[s[0]].scale : 100;
}

export type Unplanned = { alpha: number; keep: ReadonlySet<number> };

export function clusterOf(atlas: Atlas, name: string): Set<number> {
  const groups = new Set(atlas.data.nodes.filter((n) => n.kind === "mastery" && n.name === name).map((n) => n.group));
  return new Set(atlas.data.nodes.filter((n) => n.kind !== "start" && groups.has(n.group)).map((n) => n.id));
}

export function graphOf(atlas: Atlas): TreeGraph {
  const data = atlas.data;
  const nodes = new Map<number, { x: number; y: number; r: number }>();
  for (const n of data.nodes) {
    const r = n.kind === "start" ? 0 : frameSize(data, n) * 0.42;
    nodes.set(n.id, { x: n.x, y: n.y, r });
  }
  const edges = data.edges.map((e) => ({
    a: e.a,
    b: e.b,
    arc: e.arc ? { cx: e.arc[0], cy: e.arc[1], r: e.arc[2], a1: e.arc[3], a2: e.arc[4], ccw: e.arc[5] === 1 } : null,
  }));
  return { nodes, edges, bounds: data.bounds };
}

function art(data: AtlasFile, l: Layer, a: ArtPiece) {
  if (!a.half) return draw(data, l, a.s, a.x, a.y, { w: a.w, h: a.h, rot: a.rot });
  draw(data, l, a.s, a.x, a.y - a.h / 2, { w: a.w, h: a.h });
  draw(data, l, a.s, a.x, a.y + a.h / 2, { w: a.w, h: a.h, flipY: true });
}

const withAlpha = (c: RGBA, a: number): RGBA => [c[0], c[1], c[2], c[3] * a];

function passes(style: LineStyle, alpha = 1): EdgePass[] {
  const s = LINE[style];
  return [
    { color: withAlpha(cssColor(s.outer), alpha), w: s.ow, min: 1.2 },
    { color: withAlpha(cssColor(s.inner), alpha), w: s.iw, min: 0.6 },
  ];
}

export function below(planner: Planner, rest: Unplanned): DrawList {
  const data = planner.atlas.data;
  const list = new DrawList();
  const back = list.layer();
  const tile = data.tile ? data.sprites[data.tile] : null;
  if (tile) back.backdrop(tile[0], { x: tile[1] + 1, y: tile[2] + 1, w: tile[3] - 2, h: tile[4] - 2 }, tile[3] - 2);
  for (const a of data.under) art(data, back, a);
  const normal: number[] = [];
  const faded: number[] = [];
  const future: number[] = [];
  const taken: number[] = [];
  const kept = (id: number) => planner.inTree.has(id) || rest.keep.has(id);
  data.edges.forEach((e, i) => {
    if (planner.taken.has(e.a) && planner.taken.has(e.b)) taken.push(i);
    else if (planner.inTree.has(e.a) && planner.inTree.has(e.b)) future.push(i);
    else if (rest.alpha === 1 || (kept(e.a) && kept(e.b))) normal.push(i);
    else faded.push(i);
  });
  const lines = list.layer();
  lines.edges(normal, passes("Normal"));
  if (rest.alpha > 0) lines.edges(faded, passes("Normal", rest.alpha));
  lines.edges(future, passes("Intermediate", 0.6));
  lines.edges(taken, passes("Active"));
  return list;
}

function node(data: AtlasFile, icons: Layer, frames: Layer, n: AtlasNode, state: NodeState, alpha = 1) {
  const icon = iconKey(n, state === 2);
  if (icon) draw(data, icons, icon, n.x, n.y, { circle: n.kind !== "wormhole", alpha });
  const frame = frameKey(n, state);
  if (frame) draw(data, frames, frame, n.x, n.y, { alpha });
}

export function nodes(planner: Planner, rest: Unplanned): DrawList {
  const data = planner.atlas.data;
  const list = new DrawList();
  const over = list.layer();
  for (const a of data.over) art(data, over, a);
  const icons = list.layer();
  const frames = list.layer();
  const litGroups = new Set<number>();
  for (const id of planner.taken) {
    const n = planner.atlas.byId.get(id);
    if (n) litGroups.add(n.group);
  }
  for (const n of data.nodes) {
    if (n.kind === "start") {
      const emblem = data.emblems[n.id];
      if (emblem) draw(data, frames, emblem, n.x, n.y);
      continue;
    }
    if (n.kind === "mastery") {
      const key = iconKey(n, false);
      const alpha = litGroups.has(n.group) || rest.keep.has(n.id) ? 1 : Math.min(0.45, rest.alpha);
      if (key && alpha > 0) draw(data, icons, key, n.x, n.y, { alpha });
      continue;
    }
    if (planner.taken.has(n.id)) node(data, icons, frames, n, 2);
    else if (planner.inTree.has(n.id)) node(data, icons, frames, n, 2, 0.5);
    else {
      const alpha = rest.keep.has(n.id) ? 1 : rest.alpha;
      if (alpha > 0) node(data, icons, frames, n, planner.open(n.id) ? 1 : 0, alpha);
    }
  }
  return list;
}

const PREVIEW_LINE: Record<PreviewMode, LineStyle> = { take: "Intermediate", blocked: "CompareLoss", refund: "Depend" };

export function preview(planner: Planner, ids: ReadonlySet<number>, mode: PreviewMode): { edges: DrawList | null; nodes: DrawList | null } {
  if (!ids.size) return { edges: null, nodes: null };
  const data = planner.atlas.data;
  const edgeIds: number[] = [];
  data.edges.forEach((e, i) => {
    const touches = ids.has(e.a) || ids.has(e.b);
    const joined =
      mode === "refund"
        ? planner.inTree.has(e.a) && planner.inTree.has(e.b)
        : (ids.has(e.a) || planner.taken.has(e.a)) && (ids.has(e.b) || planner.taken.has(e.b));
    if (touches && joined) edgeIds.push(i);
  });
  const edges = new DrawList();
  edges.layer().edges(edgeIds, passes(PREVIEW_LINE[mode]));
  if (mode === "refund") return { edges, nodes: null };
  const list = new DrawList();
  const icons = list.layer();
  const frames = list.layer();
  for (const id of ids) {
    const n = planner.atlas.byId.get(id);
    if (n) node(data, icons, frames, n, 1);
  }
  return { edges, nodes: list };
}

export function marks(
  atlas: Atlas,
  o: { matches: ReadonlySet<number>; locked: ReadonlySet<number>; hovered: number | null; warn: ReadonlySet<number>; accent: string; bad: string; lock: string },
): DrawList | null {
  if (!o.matches.size && !o.locked.size && o.hovered === null && !o.warn.size) return null;
  const list = new DrawList();
  const l = list.layer();
  const ring = (id: number, c: RGBA, w: number, size = 0.55) => {
    const n = atlas.byId.get(id);
    if (n && n.kind !== "start") l.circle(n.x, n.y, { r: frameSize(atlas.data, n) * size, w, wMin: 1.5 }, c);
  };
  const accent = cssColor(o.accent);
  const bad = cssColor(o.bad);
  const lock = cssColor(o.lock);
  for (const id of o.locked) ring(id, lock, 8, 0.68);
  for (const id of o.matches) ring(id, accent, 8);
  for (const id of o.warn) ring(id, bad, 6);
  if (o.hovered !== null && !o.warn.has(o.hovered)) ring(o.hovered, withAlpha(accent, 0.6), 4);
  return list;
}
