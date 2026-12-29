import type { JewelRadius, NodeOverride, SocketedJewel, TreePower, WeaponSetMode } from "$lib/engine.svelte";
import { LINE, OFF_SHADE, SET_LINE, SET_PATH_LINE, SET_TINT, jewelArt, timelessRings, type LineState } from "./art";
import type { AssetStore } from "./assets";
import { DrawList, cssColor, type CircleShape, type Layer, type RGBA, type SpriteOpts } from "./gl";
import type { TEdge, TNode, TreeModel } from "./model";
export function nodeState(n: TNode, S: Scene): "alloc" | "path" | "unalloc" {
  if (S.alloc.has(n.id) || S.granted.has(n.id) || S.coinLit.has(n.id) || S.hover?.id === n.id) return "alloc";
  if (S.path.has(n.id)) return "path";
  return "unalloc";
}

export const HEAT_OFFENCE = [255, 92, 72];
export const HEAT_DEFENCE = [84, 140, 255];
/** PoB's heat-map strength curve, with offence leaning red and defence blue. */
export function heatOf(id: number, S: Scene): { rgb: string; k: number } | null {
  const pwr = S.heat;
  const pw = pwr?.nodes[String(id)];
  if (!pwr || !pw) return null;
  const curve = (v: number, max: number) => Math.min(1, Math.sqrt((Math.max(v, 0) / (max || 1)) * 1.5));
  const o = pwr.stat ? curve(pw.s ?? 0, pwr.max.singleStat) : curve(pw.o ?? 0, pwr.max.offence);
  const d = pwr.stat ? 0 : curve(pw.d ?? 0, pwr.max.defence);
  const k = Math.max(o, d);
  if (k < 0.05) return null;
  const t = d / (o + d);
  const c = HEAT_OFFENCE.map((v, i) => Math.round(v + (HEAT_DEFENCE[i] - v) * t));
  return { rgb: c.join(","), k };
}

export function edgeState(a: TNode, b: TNode, S: Scene): LineState {
  const aa = S.alloc.has(a.id);
  const ab = S.alloc.has(b.id);
  if (S.dep.size && S.dep.has(a.id) && S.dep.has(b.id)) return "Depend";
  if (S.reveal.size && (S.reveal.has(a.id) || S.reveal.has(b.id)) && !a.asc && !b.asc) return "Reveal";
  if (S.cmp) {
    const ca = S.cmp.has(a.id);
    const cb = S.cmp.has(b.id);
    if (ca && cb && !(aa && ab)) return "CompareGain";
    if (aa && ab && !(ca && cb)) return "CompareLoss";
  }
  const sa = S.ws.get(a.id) ?? 0;
  const sb = S.ws.get(b.id) ?? 0;
  if (promoted(a, S) && promoted(b, S)) return "Intermediate";
  if (aa && ab && (sa === 0 || sb === 0 || sa === sb)) {
    return SET_LINE[a.asc ? 0 : sa || sb];
  }
  if (S.path.size) {
    const q = (n: TNode, s: number) => n.id === S.hover?.id || S.path.has(n.id) || (S.alloc.has(n.id) && (s === 0 || s === S.mode));
    if (q(a, sa) && q(b, sb)) return SET_PATH_LINE[a.asc ? 0 : S.mode];
  }
  return "Normal";
}

/** A weapon set node that the hovered main tree allocation would move into the main tree. */
export function promoted(n: TNode, S: Scene): boolean {
  return S.mode === 0 && S.hover !== null && !S.alloc.has(S.hover.id) && S.path.has(n.id) && S.alloc.has(n.id) && S.ws.has(n.id);
}

export const OTHER_SET_ALPHA = 0.3;
/** With a weapon set chosen, a node allocated in another set. */
export function otherSet(id: number, S: Scene): boolean {
  return S.mode !== 0 && (S.ws.get(id) ?? S.mode) !== S.mode;
}

export function edgeDim(e: TEdge, S: Scene): boolean {
  return (e.asc !== null && e.asc !== S.ascNodes) || otherSet(e.a, S) || otherSet(e.b, S);
}

/** The weapon set whose colour a node's frame takes (PassiveTreeView's allocModeColor), or 0. */
export function tintFor(n: TNode, S: Scene): number {
  if (S.heat || S.cmp || n.kind === "socket") return 0;
  if (S.path.has(n.id) && !S.alloc.has(n.id)) return n.asc || n.kind === "keystone" ? 0 : S.mode;
  return promoted(n, S) ? 0 : (S.ws.get(n.id) ?? 0);
}

export function iconFor(n: TNode, S: Scene, isAlloc = false): string {
  return (S.ovAny ? S.ov[String(n.id)]?.icon : undefined) ?? ((isAlloc && n.activeIcon) || n.icon);
}

export function frameFor(n: TNode, S: Scene, st: "alloc" | "path" | "unalloc"): string | null {
  const ov = S.ovAny ? S.ov[String(n.id)]?.overlay : undefined;
  return ov?.[st] ?? n.overlay?.[st] ?? null;
}

// Everything a frame reads from reactive state, read once: a signal read
// per node per frame was a fifth of the frame time.
export interface Scene {
  alloc: Set<number>;
  granted: Map<number, unknown>;
  ws: Map<number, number>;
  mode: WeaponSetMode;
  ov: Record<string, NodeOverride>;
  ovAny: boolean;
  sockets: Map<number, SocketedJewel>;
  coinLit: Set<number>;
  asc: string | null;
  ascNodes: string | null;
  cls: string | null;
  hover: TNode | null;
  path: Set<number>;
  dep: Set<number>;
  reveal: Set<number>;
  match: Set<number>;
  cmp: Set<number> | null;
  heat: TreePower | null;
  radii: JewelRadius[];
  keystoneRadii: number[];
  unalloc: number;
}

export const NO_IDS: Set<number> = new Set();

export function kept(id: number, S: Scene): boolean {
  return S.alloc.has(id) || S.granted.has(id) || S.coinLit.has(id) || (S.cmp?.has(id) ?? false);
}
/** What keeps its colour while a search greys the tree: the matches and the build's own nodes. */
export function spotlit(S: Scene): { scene: Scene; ids: Set<number> } | null {
  if (S.match.size === 0) return null;
  const ids = new Set([...S.match, ...S.alloc, ...S.granted.keys(), ...S.coinLit, ...(S.cmp ?? [])]);
  return { scene: { ...baseScene(S), unalloc: 1 }, ids };
}
export function keptGroups(M: TreeModel, S: Scene): Set<number> {
  const out = new Set<number>();
  for (const ids of [S.alloc, S.granted.keys(), S.cmp ?? []]) {
    for (const id of ids) {
      const n = M.nodes.get(id);
      if (n) out.add(n.group);
    }
  }
  return out;
}
/** The scene as it looks with nothing hovered, which is what the tiles hold. */
export function baseScene(S: Scene): Scene {
  if (S.hover === null && S.path.size === 0 && S.dep.size === 0 && S.reveal.size === 0) return S;
  return { ...S, hover: null, path: NO_IDS, dep: NO_IDS, reveal: NO_IDS };
}

export const EFFECT_SCALE = 0.045;

export function glPut(A: AssetStore | null, l: Layer, name: string | null | undefined, x: number, y: number, hw: number, hh: number, o?: SpriteOpts, disabled = false) {
  const r = name ? A?.rect(name, disabled) : undefined;
  if (r) l.sprite(r.file, r, x, y, hw, hh, o);
}
export function glRound(A: AssetStore | null, l: Layer, name: string, x: number, y: number, half: number, disabled: boolean, o: SpriteOpts) {
  const r = A?.rect(name, disabled);
  if (r) l.sprite(r.file, r, x, y, half, half, { ...o, circle: !r.round });
}
export const glDot = (size: number): CircleShape => ({ r: size * 0.75, min: 0.5, w: size * 0.5, wMin: 0.7 });
export const withAlpha = (c: RGBA, a: number): RGBA => [c[0], c[1], c[2], c[3] * a];

export function glEdges(l: Layer, buckets: number[][], k = 1) {
  for (let i = 0; i < EDGE_ORDER.length; i++) {
    for (let d = 1; d >= 0; d--) {
      const style = LINE[EDGE_ORDER[i]];
      const a = (d === 1 ? 0.45 : 1) * k;
      l.edges(buckets[i * 2 + d], [
        { color: withAlpha(cssColor(style.outer), a), w: style.ow, min: 1.2 },
        { color: withAlpha(cssColor(style.inner), a), w: style.iw, min: 0.6 },
      ]);
    }
  }
}

export function glBelow(M: TreeModel, A: AssetStore, S: Scene): DrawList {
  const list = new DrawList();
  const back = A.rect("Background2");
  if (back) list.layer().backdrop(back.file, back, 100);
  if (M.poe1) {
    const [area, groups, starts] = [list.layer(), list.layer(), list.layer()];
    const art = (l: Layer, name: string, x: number, y: number, mirrored = false, alpha = 1) => {
      const r = name && alpha > 0 ? A.rect(name) : undefined;
      if (!r) return;
      const hw = r.ow * 1.33;
      const hh = r.oh * 1.33;
      if (!(mirrored && r.oh * 1.5 < r.ow)) return l.sprite(r.file, r, x, y, hw, hh, { alpha });
      l.sprite(r.file, r, x, y - hh, hw, hh, { alpha });
      l.sprite(r.file, r, x, y + hh, hw, hh, { flipY: true, alpha });
    };
    const cls = M.classes.find((c) => c.name === S.cls);
    if (cls?.area) art(area, cls.area.bg, cls.area.x, cls.area.y);
    const live = S.unalloc < 1 ? keptGroups(M, S) : null;
    for (const g of M.groups) art(groups, g.bg, g.x, g.y, g.mirrored, !live || g.group < 0 || live.has(g.group) ? 1 : S.unalloc);
    for (const c of M.classes) if (c.name !== S.cls && c.startNode != null) art(starts, "PSStartNodeBackgroundInactive", c.bgX, c.bgY, false, S.unalloc);
  }
  const [hub, active, ring, ascs] = [list.layer(), list.layer(), list.layer(), list.layer()];
  const cls = M.classes.find((c) => c.name === S.cls);
  if (cls && cls.bg) {
    const ascBg = S.asc && cls.hubAsc ? cls.ascendancies.find((a) => a.name === S.asc)?.bg : null;
    glPut(A, hub, ascBg ?? cls.bg, cls.bgX, cls.bgY, cls.bgHalf, cls.bgHalf);
    const start = cls.startNode != null ? M.nodes.get(cls.startNode) : null;
    if (start) glPut(A, active, "BGTreeActive", cls.bgX, cls.bgY, cls.activeHalf, cls.activeHalf, { rot: Math.PI / 2 + Math.atan2(start.y - cls.bgY, start.x - cls.bgX) });
    glPut(A, ring, "BGTree", cls.bgX, cls.bgY, cls.ringHalf, cls.ringHalf);
  }
  const curAscId = M.classes.flatMap((c) => c.ascendancies).find((a) => a.name === S.asc)?.id ?? S.asc;
  for (const c of M.ascOnHub ? [] : M.classes) {
    for (const a of c.ascendancies) {
      if (a.replaceBy && (a.replaceBy === curAscId || a.replaceBy === S.asc)) continue;
      if (a.replace && a.name !== S.asc && a.id !== curAscId) continue;
      const alpha = a.name === S.asc ? 1 : 0.45 * S.unalloc;
      if (alpha > 0) glPut(A, ascs, a.bg, a.x, a.y, a.half, a.half, { alpha });
    }
  }
  if (S.heat === null) {
    const glow = list.layer();
    for (const n of M.nodes.values()) {
      if (n.hidden || n.kind === "classStart" || n.kind === "onlyImage") continue;
      const ov = S.ovAny ? S.ov[String(n.id)] : undefined;
      const effect = ov?.effect ?? n.effect;
      if (!effect) continue;
      let reach = n.size.effect;
      if (ov?.effect) {
        const r = A.rect(ov.effect);
        if (!r) continue;
        reach = r.ow * (M.poe1 ? 1.33 : 1);
      } else if (reach <= 0) continue;
      const lit = (!!ov?.effect && ov.effect !== n.effect) || S.alloc.has(n.id) || S.granted.has(n.id) || S.path.has(n.id);
      const dimAsc = n.asc !== null && n.asc !== S.ascNodes;
      const alpha = (lit ? 1 : 0.15 * S.unalloc) * (dimAsc ? 0.6 : 1) * (otherSet(n.id, S) ? OTHER_SET_ALPHA : 1);
      if (alpha > 0) glPut(A, glow, effect, n.x, n.y, reach, reach, { alpha, lo: EFFECT_SCALE });
    }
  } else {
    const heat = list.layer();
    for (const n of M.nodes.values()) {
      if (n.hidden || S.alloc.has(n.id) || S.granted.has(n.id)) continue;
      const h = heatOf(n.id, S);
      if (!h) continue;
      const [r, g, b] = h.rgb.split(",").map((v) => Number(v) / 255);
      heat.heat(n.x, n.y, n.kind === "mastery" ? n.size.base * 0.4 : n.size.overlay || n.size.base, h.k, [r, g, b, 1]);
    }
  }
  const buckets: number[][] = Array.from({ length: EDGE_ORDER.length * 2 }, () => []);
  const faded = S.unalloc < 1 ? buckets.map(() => [] as number[]) : buckets;
  M.edges.forEach((e, i) => {
    const st = edgeState(M.nodes.get(e.a)!, M.nodes.get(e.b)!, S);
    if (st === "Normal" && S.unalloc === 0) return;
    const dim = edgeDim(e, S);
    (st === "Normal" ? faded : buckets)[EDGE_INDEX[st] * 2 + (dim ? 1 : 0)].push(i);
  });
  const lines = list.layer();
  if (faded !== buckets) glEdges(lines, faded, S.unalloc);
  glEdges(lines, buckets);
  return list;
}

export function glNodes(M: TreeModel, A: AssetStore, S: Scene, only?: Set<number>): DrawList {
  const list = new DrawList();
  const [effects, ascs, icons, shades, frames, jewels, dotLayer] = Array.from({ length: 7 }, () => list.layer());
  const shade = cssColor(M.poe1 ? OFF_SHADE.poe1 : OFF_SHADE.poe2);
  for (const n of M.nodes.values()) {
    if (n.hidden || n.kind === "classStart" || (only && !only.has(n.id))) continue;
    if (n.kind === "onlyImage") {
      if (n.effect && S.unalloc > 0) glPut(A, effects, n.effect, n.x, n.y, n.size.base, n.size.base, { alpha: 0.15 * S.unalloc, lo: EFFECT_SCALE });
      continue;
    }
    if (n.kind === "ascStart") {
      const alpha = n.asc === S.ascNodes ? 1 : 0.5 * S.unalloc;
      if (alpha > 0) glPut(A, ascs, n.overlay?.unalloc ?? "AscendancyMiddle", n.x, n.y, n.size.overlay, n.size.overlay, { alpha });
      continue;
    }
    const keep = kept(n.id, S);
    if (!keep && S.unalloc === 0) continue;
    const fade = keep ? 1 : S.unalloc;
    const lit = S.alloc.has(n.id) || S.granted.has(n.id) || S.coinLit.has(n.id);
    const st = nodeState(n, S);
    const alpha = (n.asc !== null && n.asc !== S.ascNodes ? 0.6 : 1) * (otherSet(n.id, S) ? OTHER_SET_ALPHA : 1) * fade;
    if (n.kind === "socket") {
      const size = n.size.base;
      const cut = DOT_PX / size;
      dotLayer.circle(n.x, n.y, glDot(size), withAlpha(cssColor(DOT_FILL[dotBucket(n, st)]), fade), 0, cut);
      glPut(A, frames, frameFor(n, S, st), n.x, n.y, size, size, { alpha, lo: cut });
      const jewel = S.sockets.get(n.id);
      if (jewel && lit) {
        const art = jewelArt(A, jewel, n.overlay?.alloc === "JewelSocketAltActive");
        if (art) glRound(A, jewels, art, n.x, n.y, n.size.overlay, false, { alpha, lo: cut });
      }
      continue;
    }
    if (n.size.base > 0) {
      const off = !lit && !only && !(S.heat && heatOf(n.id, S));
      const lo = ICON_PX / n.size.base;
      glRound(A, icons, iconFor(n, S, lit), n.x, n.y, n.size.base, off, { alpha, lo });
      if (off) shades.circle(n.x, n.y, { r: n.size.base, fill: true }, withAlpha(shade, alpha), lo);
    }
    const size = n.size.overlay;
    if (size > 0) {
      const cut = DOT_PX / size;
      const tint = tintFor(n, S);
      dotLayer.circle(n.x, n.y, glDot(size), withAlpha(cssColor(DOT_FILL[dotBucket(n, st, tint)]), fade), 0, cut);
      glPut(A, frames, frameFor(n, S, st), n.x, n.y, size, size, { alpha, tint: tint ? cssColor(SET_TINT[tint]) : undefined, lo: cut });
    }
  }
  return list;
}

export function glSpot(M: TreeModel, A: AssetStore, spot: { scene: Scene; ids: Set<number> }): DrawList {
  const S = spot.scene;
  const list = new DrawList();
  const buckets: number[][] = Array.from({ length: EDGE_ORDER.length * 2 }, () => []);
  M.edges.forEach((e, i) => {
    const st = edgeState(M.nodes.get(e.a)!, M.nodes.get(e.b)!, S);
    if (st !== "Normal") buckets[EDGE_INDEX[st] * 2 + (edgeDim(e, S) ? 1 : 0)].push(i);
  });
  glEdges(list.layer(), buckets);
  list.layers.push(...glNodes(M, A, S, spot.ids).layers);
  return list;
}

// Until a sheet loads, or if it fails, the ring falls back to a plain stroke as on the canvas.
export const glRingArt = (A: AssetStore | null, r: RingDraw) => {
  if (!r.art) return false;
  let ready = true;
  for (const [name, half] of r.art.parts) {
    if (half <= 0) continue;
    const rect = A?.rect(name);
    if (!rect || !A!.sheet(rect.file, 4)) ready = false;
  }
  return ready;
};
export function glRings(A: AssetStore | null, rings: RingDraw[], t: number): DrawList {
  const list = new DrawList();
  const [art, lines] = [list.layer(), list.layer()];
  for (const r of rings) {
    if (glRingArt(A, r)) {
      for (const [name, half, speed] of r.art!.parts) if (half > 0) glPut(A, art, name, r.x, r.y, half, half, { rot: speed * t });
      continue;
    }
    const color = withAlpha(cssColor(r.color), r.alpha);
    lines.circle(r.x, r.y, { r: r.rad.outer, wMin: r.width }, color);
    if (r.rad.inner) lines.circle(r.x, r.y, { r: r.rad.inner, wMin: r.width }, color);
  }
  return list;
}
export function glMarks(sets: MarkSet[]): DrawList {
  const list = new DrawList();
  const l = list.layer();
  for (const m of sets) {
    const color = cssColor(m.color);
    for (const n of m.nodes) l.circle(n.x, n.y, { r: Math.max(n.r, 30), pad: m.pad, wMin: m.width, dash: m.dash }, color);
  }
  return list;
}

export const EDGE_ORDER = ["Normal", "Intermediate", "Set1Path", "Set2Path", "Set3Path", "Active", "Set1", "Set2", "Set3", "CompareGain", "CompareLoss", "Depend", "Reveal"] as const;
export const EDGE_INDEX = Object.fromEntries(EDGE_ORDER.map((s, i) => [s, i])) as Record<LineState, number>;

// Below this many pixels the frame art is a smudge, so the nodes are drawn
// as rings in one batched stroke per state instead of an image apiece.
export const DOT_PX = 3;
// Below this radius an icon is too small to make out.
export const ICON_PX = 2;
// The average colour of PoB's frame art at a couple of pixels across, by
// state and by node size, so a dot reads the same as the art it replaces.
export const DOT_FILL = ["#caa371", "#806650", "#454139", "#bc9b64", "#a0754d", "#716248", "#af000f", "#28a335"];

export function dotBucket(n: TNode, st: "alloc" | "path" | "unalloc", tint = 0): number {
  if (tint) return 5 + tint;
  const big = n.kind === "notable" || n.kind === "keystone" || n.kind === "socket";
  return (big ? 3 : 0) + (st === "alloc" ? 0 : st === "path" ? 1 : 2);
}

export interface MarkSet {
  nodes: TNode[];
  pad: number;
  width: number;
  color: string;
  dash: boolean;
}

export function markPlan(M: TreeModel | null, S: Scene, colors: { edgeAlloc: string; match: string }): MarkSet[] {
  const sets: MarkSet[] = [];
  if (!M) return sets;
  const add = (ids: Iterable<number>, pad: number, width: number, color: string, skip?: Set<number>, dash = false) => {
    const nodes: TNode[] = [];
    for (const id of ids) {
      if (skip?.has(id)) continue;
      const n = M.nodes.get(id);
      if (!n || n.hidden || n.kind === "classStart" || n.kind === "onlyImage" || n.kind === "ascStart") continue;
      nodes.push(n);
    }
    if (nodes.length) sets.push({ nodes, pad, width, color, dash });
  };
  add(S.granted.keys(), 3, 1.25, colors.edgeAlloc, undefined, true);
  add(S.match, 6, 2, colors.match);
  if (S.cmp) {
    add(S.cmp, 4, 2, "#67d38a", S.alloc);
    add(S.alloc, 4, 2, "#f06a6a", S.cmp);
  }
  return sets;
}

export type RingPart = [name: string, half: number, speed: number];
export interface RingDraw {
  x: number;
  y: number;
  rad: JewelRadius;
  art: { id: string; parts: RingPart[] } | null;
  color: string;
  alpha: number;
  width: number;
}

export function ringPlan(M: TreeModel | null, A: AssetStore | null, S: Scene, pobColor: (code: string) => string): RingDraw[] {
  const rings: RingDraw[] = [];
  if (!M || !S.radii.length) return rings;
  // --- jewel radius rings ---
  // From Nothing and Impossible Escape put their ring on the keystones they
  // name, not on their socket (PassiveTreeView.drawJewelRadius). Null means
  // an ordinary jewel, or one whose keystones this tree does not carry, and
  // either way the ring falls back to the socket.
  const keystoneCenters = (j: SocketedJewel): { x: number; y: number }[] | null => {
    if (!j.radiusKeystones?.length) return null;
    const out: { x: number; y: number }[] = [];
    for (const kid of j.radiusKeystones) {
      const k = M.nodes.get(kid);
      if (k) out.push({ x: k.x, y: k.y });
    }
    return out.length ? out : null;
  };
  // Their inner edge is a fixed 150 tree units, without the 1.06 stretch
  // every other jewel's inner ring gets.
  const KEYSTONE_INNER = 150;
  // Allocated S.sockets with a jewel show their radius persistently: PoB's
  // shaded rings, or a timeless jewel's own pair, turning slowly against
  // each other.
  for (const [nodeId, j] of S.sockets) {
    if (!j.radiusIndex || !S.alloc.has(nodeId) || S.hover?.id === nodeId) continue;
    const rad = S.radii[j.radiusIndex - 1];
    if (!rad) continue;
    let centers = keystoneCenters(j);
    const onKeystone = centers !== null;
    if (!centers) {
      const n = M.nodes.get(nodeId);
      if (!n) continue;
      centers = [n];
    }
    const inner = onKeystone ? KEYSTONE_INNER : rad.inner * 1.06;
    const radius = onKeystone ? { ...rad, inner: KEYSTONE_INNER } : rad;
    const art = timelessRings(j, A);
    const outer = rad.outer;
    const parts: RingPart[] | null = art
      ? [
          [art[0], outer, -0.7],
          [art[1], outer, 0.7],
        ]
      : A?.has("ShadedOuterRing")
        ? [
            ["ShadedOuterRing", outer, -0.7],
            ["ShadedOuterRingFlipped", outer, 0.7],
            ["ShadedInnerRing", inner, -0.7],
            ["ShadedInnerRingFlipped", inner, 0.7],
          ]
        : null;
    for (const c of centers) rings.push({ x: c.x, y: c.y, rad: radius, art: parts && { id: `${nodeId}:${c.x}:${c.y}`, parts }, color: "#e6e6ea", alpha: 0.25, width: 1 });
  }
  for (const index of S.keystoneRadii) {
    const rad = S.radii[index - 1];
    if (!rad) continue;
    const parts: RingPart[] | null = A?.has("ShadedOuterRing")
      ? [
          ["ShadedOuterRing", rad.outer, -0.7],
          ["ShadedOuterRingFlipped", rad.outer, 0.7],
        ]
      : null;
    for (const id of S.alloc) {
      const n = M.nodes.get(id);
      if (n?.kind !== "keystone") continue;
      rings.push({ x: n.x, y: n.y, rad: { ...rad, inner: 0 }, art: parts && { id: `keystone:${id}`, parts }, color: "#e6e6ea", alpha: 0.25, width: 1 });
    }
  }
  // Hovered socket: the socketed jewel's radius, or every radius when empty.
  if (S.hover?.kind === "socket" && !S.hover.coin) {
    const socketed = S.sockets.get(S.hover.id);
    const own = socketed?.radiusIndex ? S.radii[socketed.radiusIndex - 1] : null;
    if (own) {
      const keystones = keystoneCenters(socketed!);
      const centers = keystones ?? [{ x: S.hover.x, y: S.hover.y }];
      const rad = keystones ? { ...own, inner: KEYSTONE_INNER } : own;
      for (const c of centers) rings.push({ x: c.x, y: c.y, rad, art: null, color: pobColor(own.color), alpha: 0.9, width: 1.5 });
    } else {
      const variable = socketed?.radiusLabel === "Variable";
      for (const r of S.radii) {
        if (variable ? r.inner === 0 : r.inner !== 0) continue;
        rings.push({ x: S.hover.x, y: S.hover.y, rad: r, art: null, color: pobColor(r.color), alpha: 0.8, width: 1.25 });
      }
    }
  }
  return rings;
}
