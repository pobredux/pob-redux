// bun plugins/atlas/scripts/data.ts [--poe1 <export dir>] [--poe2 <export dir>] [--explorer <exe>]
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join, resolve } from "node:path";
import { artKeys } from "../src/art";
import type { ArtPiece, AtlasEdge, AtlasFile, AtlasNode, NodeKind } from "../src/types";

type Game = "poe1" | "poe2";
type Sprite = [string, number, number, number, number];

const root = resolve(import.meta.dir, "../../..");
const work = join(root, "target/plugin-data/atlas");
const store = join(work, "store");
const args = process.argv.slice(2);
const opt = (name: string) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const explorer = opt("--explorer") ?? join(root, "../ggpk-explorer/target/release/ggpk-explorer" + (process.platform === "win32" ? ".exe" : ""));

function exported(game: Game): { dir: string; patch: string } {
  const from = opt(`--${game}`);
  if (from) {
    const file = join(from, "patch.txt");
    if (!existsSync(file)) throw new Error(`${from} has no patch.txt naming the game patch`);
    return { dir: from, patch: readFileSync(file, "utf8").trim() };
  }
  const dir = join(work, "export", game);
  rmSync(dir, { recursive: true, force: true });
  console.log(`exporting the ${game} atlas from the patch CDN`);
  const run = Bun.spawnSync([explorer, "export-atlas", `--${game}`, "--cdn", "--flat", "-o", dir]);
  const log = run.stdout.toString() + run.stderr.toString();
  if (run.exitCode !== 0) throw new Error(`ggpk-explorer failed:\n${log.slice(-2000)}`);
  const patch = /Using patch CDN version (\S+)/.exec(log)?.[1];
  if (!patch) throw new Error("ggpk-explorer did not name the patch");
  writeFileSync(join(dir, "patch.txt"), patch);
  return { dir, patch };
}

const clean = (s: string) => s.replace(/\[([^\]|]+)\|([^\]]+)\]/g, "$2").replace(/\[([^\]]+)\]/g, "$1");
const lines = (v: unknown) => (Array.isArray(v) && v.length ? v.map((s) => clean(String(s))) : undefined);

function minorArc(cx: number, cy: number, a: { x: number; y: number }, b: { x: number; y: number }): AtlasEdge["arc"] {
  const a1 = Math.atan2(a.y - cy, a.x - cx);
  let d = Math.atan2(b.y - cy, b.x - cx) - a1;
  while (d > Math.PI) d -= 2 * Math.PI;
  while (d <= -Math.PI) d += 2 * Math.PI;
  const r = Math.hypot(a.x - cx, a.y - cy);
  return [round(cx), round(cy), round(r), +a1.toFixed(5), +(a1 + d).toFixed(5), d < 0 ? 1 : 0];
}

const round = (v: number) => Math.round(v * 100) / 100;

interface RawNode {
  id?: string;
  skill?: number;
  name?: string;
  icon?: string;
  stats?: string[];
  group: number;
  orbit: number;
  orbitIndex: number;
  x?: number;
  y?: number;
  out?: (string | number)[];
  in?: (string | number)[];
  isNotable?: boolean;
  isKeystone?: boolean;
  isMastery?: boolean;
  isWormhole?: boolean;
  variantEffects?: { effect: number; stats: string[] }[];
  reminderText?: string[];
  flavourText?: string[];
  connections?: { to: string; orbit: number; orbitX?: number; orbitY?: number }[];
}

interface RawGroup {
  x: number;
  y: number;
  nodes: string[];
  background?: { image: string; offsetX?: number; offsetY?: number; isHalfImage?: boolean };
}

function orbitAngle(perOrbit: number, index: number) {
  const deg16 = [0, 30, 45, 60, 90, 120, 135, 150, 180, 210, 225, 240, 270, 300, 315, 330];
  const deg40 = [0, 10, 20, 30, 40, 45, 50, 60, 70, 80, 90, 100, 110, 120, 130, 135, 140, 150, 160, 170, 180, 190, 200, 210, 220, 225, 230, 240, 250, 260, 270, 280, 290, 300, 310, 315, 320, 330, 340, 350];
  if (perOrbit === 16) return (deg16[index % 16] * Math.PI) / 180;
  if (perOrbit === 40) return (deg40[index % 40] * Math.PI) / 180;
  return perOrbit ? (index / perOrbit) * Math.PI * 2 : 0;
}

function convert(game: Game, dir: string, patch: string) {
  const raw = JSON.parse(readFileSync(join(dir, "data.json"), "utf8"));
  const nodes = raw.nodes as Record<string, RawNode>;
  const groups = raw.groups as Record<string, RawGroup>;
  const sheets: AtlasFile["sheets"] = {};
  const sprites: Record<string, Sprite> = {};
  const sources = new Map<string, string>();

  if (game === "poe1") {
    for (const [category, zooms] of Object.entries(raw.sprites as Record<string, Record<string, { filename: string; coords: Record<string, { x: number; y: number; w: number; h: number }> }>>)) {
      if (category === "line" || category === "masteryOverlay") continue;
      const zoom = category === "atlasBackground" ? "0.2972" : "0.5";
      const entry = zooms[zoom];
      if (!entry) throw new Error(`poe1 ${category} has no ${zoom} sheet`);
      const name = basename(entry.filename).replace(/\.\w+$/, "");
      sheets[name] = { file: `poe1/${basename(entry.filename)}`, scale: 1 / Number(zoom) };
      sources.set(name, join(dir, entry.filename));
      for (const [key, r] of Object.entries(entry.coords)) sprites[`${category}:${key}`] = [name, r.x, r.y, r.w, r.h];
    }
  } else {
    const window: { TREE_ASSETS?: { sheets: Record<string, { meta: { image: string }; frames: Record<string, { frame: { x: number; y: number; w: number; h: number } }> }>; extras: Record<string, unknown> } } = {};
    new Function("window", readFileSync(join(dir, "assets.js"), "utf8"))(window);
    for (const [name, sheet] of Object.entries(window.TREE_ASSETS!.sheets)) {
      sheets[name] = { file: `poe2/${sheet.meta.image}`, scale: 2 };
      sources.set(name, join(dir, "assets", sheet.meta.image));
      for (const [key, f] of Object.entries(sheet.frames)) sprites[key] = [name, f.frame.x, f.frame.y, f.frame.w, f.frame.h];
    }
    raw.extras = window.TREE_ASSETS!.extras;
  }

  const size = (key: string, factor = 1): [number, number] => {
    const s = sprites[key];
    if (!s) throw new Error(`${game}: no sprite ${key}`);
    const scale = sheets[s[0]].scale * factor;
    return [round(s[3] * scale), round(s[4] * scale)];
  };

  const starts = new Set<number>((nodes.root?.out ?? []).map(Number));
  const { skillsPerOrbit, orbitRadii } = (raw.constants ?? {}) as { skillsPerOrbit?: number[]; orbitRadii?: number[] };
  const out: AtlasNode[] = [];
  const byId = new Map<number, AtlasNode>();
  for (const [key, n] of Object.entries(nodes)) {
    if (key === "root") continue;
    const id = Number(key);
    let { x, y } = n;
    if (x === undefined || y === undefined) {
      const g = groups[String(n.group)];
      const a = orbitAngle(skillsPerOrbit![n.orbit] ?? 0, n.orbitIndex);
      const r = orbitRadii![n.orbit] ?? 0;
      x = g.x + Math.sin(a) * r;
      y = g.y - Math.cos(a) * r;
    }
    const kind: NodeKind = starts.has(id) ? "start" : n.isKeystone ? "keystone" : n.isNotable ? "notable" : n.isMastery ? "mastery" : n.isWormhole ? "wormhole" : "normal";
    const links = [...new Set([...(n.out ?? []), ...(n.in ?? [])].filter((l) => l !== "root").map(Number))];
    const node: AtlasNode = { id, name: clean(n.name ?? ""), stats: (n.stats ?? []).map(clean), x: round(x), y: round(y), kind, icon: n.icon || null, group: n.group, links };
    if (n.variantEffects?.length) node.choices = n.variantEffects.map((v) => ({ id: v.effect, stats: v.stats.map(clean) }));
    const reminder = lines(n.reminderText);
    if (reminder) node.reminder = reminder;
    const flavour = lines(n.flavourText);
    if (flavour) node.flavour = flavour;
    out.push(node);
    byId.set(id, node);
  }

  const edges: AtlasEdge[] = [];
  const seen = new Set<string>();
  const addEdge = (a: AtlasNode, b: AtlasNode, centre: { x: number; y: number } | null) => {
    const key = a.id < b.id ? `${a.id}:${b.id}` : `${b.id}:${a.id}`;
    if (seen.has(key)) return;
    seen.add(key);
    if (a.kind === "mastery" || b.kind === "mastery" || (a.kind === "wormhole" && b.kind === "wormhole")) return;
    const e: AtlasEdge = { a: a.id, b: b.id };
    if (centre) e.arc = minorArc(centre.x, centre.y, a, b);
    edges.push(e);
  };
  const sameRing = (a: AtlasNode, b: AtlasNode, ra: RawNode, rb: RawNode) => a.group === b.group && ra.orbit === rb.orbit && ra.orbit > 0;
  if (game === "poe1") {
    for (const [key, n] of Object.entries(nodes)) {
      const a = byId.get(Number(key));
      if (!a) continue;
      for (const to of n.out ?? []) {
        const b = byId.get(Number(to));
        if (!b) continue;
        const rb = nodes[String(to)];
        const link = n.connections?.find((c) => c.to === String(to)) ?? rb.connections?.find((c) => c.to === key);
        if (link) addEdge(a, b, link.orbit !== 0 && link.orbitX !== undefined ? { x: link.orbitX, y: link.orbitY! } : null);
        else addEdge(a, b, sameRing(a, b, n, rb) ? groups[String(a.group)] : null);
      }
    }
  } else {
    for (const e of raw.edges as { from: string | number; to: string | number; orbit?: number; orbitX?: number; orbitY?: number }[]) {
      if (e.from === "root" || e.to === "root") continue;
      const a = byId.get(Number(e.from));
      const b = byId.get(Number(e.to));
      if (!a || !b) continue;
      if (e.orbitX !== undefined) addEdge(a, b, { x: e.orbitX, y: e.orbitY! });
      else addEdge(a, b, (e.orbit ?? 0) === 0 && sameRing(a, b, nodes[String(e.from)], nodes[String(e.to)]) ? groups[String(a.group)] : null);
    }
  }

  const under: ArtPiece[] = [];
  const over: ArtPiece[] = [];
  const emblems: Record<number, string> = {};
  let tile: string | null = null;
  if (game === "poe1") {
    tile = "background:Background2";
    const start = out.find((n) => n.kind === "start")!;
    const centre = groups[String(start.group)];
    const [bw, bh] = size("atlasBackground:AtlasPassiveBackground");
    under.push({ s: "atlasBackground:AtlasPassiveBackground", x: round(centre.x), y: round(centre.y), w: bw, h: bh });
    for (const g of Object.values(groups)) {
      if (!g.background) continue;
      const s = `groupBackground:${g.background.image}`;
      const [w, h] = size(s);
      under.push({ s, x: round(g.x + (g.background.offsetX ?? 0)), y: round(g.y + (g.background.offsetY ?? 0)), w, h, ...(g.background.isHalfImage ? { half: true } : {}) });
    }
    const [sw, sh] = size("startNode:AtlasPassiveSkillScreenStart");
    over.push({ s: "startNode:AtlasPassiveSkillScreenStart", x: start.x, y: start.y, w: sw, h: sh });
  } else {
    const X = raw.extras as {
      atlasBackdrops?: { sprite: string; x: number; y: number; w: number; h: number }[];
      atlasDecorators?: { sprite: string; x: number; y: number; angle?: number; scale?: number }[];
      startEmblems?: { sprite: string; x: number; y: number; size: number }[];
      atlasSubtreeIcons?: Record<string, string>;
    };
    tile = sprites["background:Background2"] ? "background:Background2" : (Object.keys(sprites).find((k) => k.startsWith("background:")) ?? null);
    for (const b of X.atlasBackdrops ?? []) under.push({ s: b.sprite, x: round(b.x), y: round(b.y), w: b.w, h: b.h });
    for (const d of X.atlasDecorators ?? []) {
      const [w, h] = size(d.sprite, d.scale ?? 1);
      over.push({ s: d.sprite, x: round(d.x), y: round(d.y), w, h, ...(d.angle ? { rot: +((d.angle * Math.PI) / 180).toFixed(5) } : {}) });
    }
    for (const s of X.startEmblems ?? []) {
      const [w, h] = size(s.sprite);
      over.push({ s: s.sprite, x: round(s.x), y: round(s.y), w: s.size, h: round((s.size * h) / w) });
    }
    for (const [id, s] of Object.entries(X.atlasSubtreeIcons ?? {})) emblems[Number(id)] = s;
    for (const start of out.filter((n) => n.kind === "start")) {
      const id = String((nodes[String(start.id)] as RawNode).id ?? "");
      const subtree = /^Atlas(.+?)_?Start_?$/.exec(id)?.[1] ?? id;
      const queue = [start];
      start.subtree = subtree;
      while (queue.length) {
        const cur = queue.shift()!;
        for (const l of cur.links) {
          const nb = byId.get(l);
          if (!nb || nb.subtree || nb.kind === "start") continue;
          nb.subtree = subtree;
          queue.push(nb);
        }
      }
    }
  }

  const used = new Set<string>([...(tile ? [tile] : []), ...under.map((a) => a.s), ...over.map((a) => a.s), ...Object.values(emblems)]);
  for (const n of out) for (const k of artKeys(n)) if (sprites[k]) used.add(k);
  const keptSprites: AtlasFile["sprites"] = {};
  for (const k of [...used].sort()) {
    if (!sprites[k]) throw new Error(`${game}: no sprite ${k}`);
    keptSprites[k] = sprites[k];
  }
  const keptSheets: AtlasFile["sheets"] = {};
  for (const s of new Set(Object.values(keptSprites).map((s) => s[0]))) keptSheets[s] = sheets[s];

  const pad = 600;
  const file: AtlasFile = {
    game,
    patch,
    points: (raw.points?.totalPoints as number | undefined) ?? null,
    bounds: [raw.min_x - pad, raw.min_y - pad, raw.max_x + pad, raw.max_y + pad],
    sheets: keptSheets,
    sprites: keptSprites,
    tile,
    under,
    over,
    emblems,
    nodes: out,
    edges,
    roots: [...starts],
  };
  return { file, files: Object.entries(keptSheets).map(([name, s]) => [s.file, sources.get(name)!] as const) };
}

function put(rel: string, bytes: Uint8Array, manifest: Record<string, { hash: string; size: number }>) {
  const hash = createHash("sha256").update(bytes).digest("hex");
  const ext = rel.slice(rel.lastIndexOf(".") + 1);
  writeFileSync(join(store, `${hash}.${ext}`), bytes);
  manifest[rel] = { hash, size: bytes.length };
}

mkdirSync(store, { recursive: true });
const data: Record<string, Record<string, { hash: string; size: number }>> = {};
for (const game of ["poe1", "poe2"] as const) {
  const { dir, patch } = exported(game);
  const { file, files } = convert(game, dir, patch);
  const manifest: Record<string, { hash: string; size: number }> = {};
  put(`${game}/atlas.json`, new TextEncoder().encode(JSON.stringify(file)), manifest);
  for (const [rel, source] of files) put(rel, readFileSync(source), manifest);
  data[game] = Object.fromEntries(Object.entries(manifest).sort(([a], [b]) => a.localeCompare(b)));
  const total = Object.values(manifest).reduce((s, f) => s + f.size, 0);
  console.log(`${game} ${patch}: ${file.nodes.length} nodes, ${file.edges.length} connectors, ${Object.keys(manifest).length} files, ${(total / 1048576).toFixed(1)} MB`);
}
writeFileSync(join(root, "plugins/atlas/data.json"), JSON.stringify(data, null, 2) + "\n");
