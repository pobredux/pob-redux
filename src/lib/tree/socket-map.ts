import type { TreeModel } from "./model";

export interface SocketMapLabel {
  id: number;
  text: string;
  strong: boolean;
}

export interface SocketMapOptions {
  socket: number;
  radius: number;
  ring?: boolean;
  width: number;
  height: number;
  allocated: Set<number>;
  changed?: Set<number>;
  labels: SocketMapLabel[];
}

export interface SocketMapSpot {
  id: number;
  x: number;
  y: number;
}

const PAD = 1.12;

/** Draws the passives around a socket and returns where the notables, keystones and changed passives in range landed. */
export function drawSocketMap(canvas: HTMLCanvasElement, tree: TreeModel, o: SocketMapOptions): SocketMapSpot[] {
  const dpr = window.devicePixelRatio || 1;
  canvas.width = Math.round(o.width * dpr);
  canvas.height = Math.round(o.height * dpr);
  const g = canvas.getContext("2d");
  const centre = tree.nodes.get(o.socket);
  if (!g || !centre) return [];
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, o.width, o.height);
  const css = getComputedStyle(canvas);
  const tok = (name: string) => css.getPropertyValue(name).trim();
  const half = o.radius * PAD;
  const k = Math.min(o.width, o.height) / (2 * half);
  const halfW = o.width / 2 / k;
  const halfH = o.height / 2 / k;
  const sx = (x: number) => (x - centre.x) * k + o.width / 2;
  const sy = (y: number) => (y - centre.y) * k + o.height / 2;
  const inRange = (x: number, y: number) => o.ring === false || (x - centre.x) ** 2 + (y - centre.y) ** 2 <= o.radius * o.radius;

  for (const pass of [false, true]) {
    g.strokeStyle = pass ? tok("--fg-2") : tok("--line-2");
    g.lineWidth = pass ? 1.5 : 1;
    for (const e of tree.edges) {
      const [x0, y0, x1, y1] = e.box;
      if (e.asc || x1 < centre.x - halfW || x0 > centre.x + halfW || y1 < centre.y - halfH || y0 > centre.y + halfH) continue;
      if ((o.allocated.has(e.a) && o.allocated.has(e.b)) !== pass) continue;
      const a = tree.nodes.get(e.a);
      const b = tree.nodes.get(e.b);
      if (!a || !b || a.hidden || b.hidden) continue;
      g.beginPath();
      if (e.arc) g.arc(sx(e.arc.cx), sy(e.arc.cy), e.arc.r * k, e.arc.a1, e.arc.a2, e.arc.ccw);
      else {
        g.moveTo(sx(a.x), sy(a.y));
        g.lineTo(sx(b.x), sy(b.y));
      }
      g.stroke();
    }
  }

  const spots: SocketMapSpot[] = [];
  const scale = Math.min(o.width, o.height) / 240;
  const grow = 1 + (scale - 1) * 0.4;
  for (const n of tree.nodes.values()) {
    if (n.asc || n.hidden || n.id === o.socket || Math.abs(n.x - centre.x) > halfW || Math.abs(n.y - centre.y) > halfH) continue;
    if (n.kind === "classStart" || n.kind === "ascStart" || n.kind === "onlyImage" || n.kind === "mastery") continue;
    const big = n.kind === "keystone" || n.kind === "notable";
    const r = (n.kind === "keystone" ? 5 : big || n.kind === "socket" ? 3.5 : 2) * grow;
    const inside = inRange(n.x, n.y);
    g.fillStyle = o.allocated.has(n.id) ? tok("--fg-0") : inside ? tok("--fg-3") : tok("--line-2");
    g.beginPath();
    g.arc(sx(n.x), sy(n.y), r, 0, Math.PI * 2);
    g.fill();
    if (o.changed?.has(n.id) && o.allocated.has(n.id)) {
      g.strokeStyle = tok("--focus");
      g.lineWidth = 1.5;
      g.beginPath();
      g.arc(sx(n.x), sy(n.y), r + 3, 0, Math.PI * 2);
      g.stroke();
    }
    if ((big || (o.changed?.has(n.id) && o.allocated.has(n.id))) && inside) spots.push({ id: n.id, x: sx(n.x), y: sy(n.y) });
  }

  if (o.ring !== false) {
    g.strokeStyle = tok("--focus");
    g.lineWidth = 1.5;
    g.beginPath();
    g.arc(o.width / 2, o.height / 2, o.radius * k, 0, Math.PI * 2);
    g.stroke();
  }
  g.fillStyle = tok("--focus");
  g.beginPath();
  g.arc(o.width / 2, o.height / 2, 4.5 * grow, 0, Math.PI * 2);
  g.fill();

  const size = scale > 1.2 ? 12 : 10;
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.lineJoin = "round";
  const placed: { x0: number; x1: number; y0: number; y1: number }[] = [];
  for (const label of [...o.labels].sort((a, b) => Number(b.strong) - Number(a.strong))) {
    const n = tree.nodes.get(label.id);
    if (!n) continue;
    g.font = `${label.strong ? 600 : 400} ${size}px ${css.fontFamily}`;
    const w = g.measureText(label.text).width / 2 + 3;
    const x = Math.min(Math.max(sx(n.x), w + 2), o.width - w - 2);
    const at = [-1, 1, -2.2, 2.2].map((d) => sy(n.y) + d * (size + 3)).find((y) => {
      const b = { x0: x - w, x1: x + w, y0: y - size / 2 - 1, y1: y + size / 2 + 1 };
      return b.y0 > 0 && b.y1 < o.height && !placed.some((p) => p.x0 < b.x1 && p.x1 > b.x0 && p.y0 < b.y1 && p.y1 > b.y0);
    });
    if (at === undefined) continue;
    placed.push({ x0: x - w, x1: x + w, y0: at - size / 2 - 1, y1: at + size / 2 + 1 });
    g.strokeStyle = tok("--bg-1");
    g.lineWidth = 4;
    g.strokeText(label.text, x, at);
    g.fillStyle = label.strong ? tok("--fg-0") : tok("--fg-2");
    g.fillText(label.text, x, at);
  }
  return spots;
}
