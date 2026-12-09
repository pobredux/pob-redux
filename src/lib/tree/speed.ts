export interface SpeedRig {
  size(): { w: number; h: number; dpr: number; scale: number };
  home(): void;
  panTo(dx: number, dy: number): void;
  zoomTo(sx: number, sy: number, scale: number): void;
  step(factor: number): void;
  hoverAt(sx: number, sy: number): void;
  leave(): void;
  settled(): boolean;
  drawn(): { ms: number; frames: number };
}

export interface PhaseStats {
  frames: number;
  fps: number;
  median: number;
  p95: number;
  worst: number;
  slow: number;
  draw: number;
}

export interface SpeedResult {
  display: number;
  pan: PhaseStats;
  zoom: PhaseStats;
  hover: PhaseStats;
  steps: (number | null)[];
}

export type Verdict = "ok" | "warn" | "bad";

export const SPEED_STEPS = 5;
const SLOW_MS = 1000 / 30;
const SETTLE_LIMIT = 3000;
const DISPLAY_FRAMES = 48;

const nextFrame = () => new Promise<number>((resolve) => requestAnimationFrame(resolve));

function check(signal: AbortSignal) {
  if (signal.aborted) throw new DOMException("Tree speed test stopped", "AbortError");
}

function stats(gaps: number[], drawMs: number, drawFrames: number): PhaseStats {
  const sorted = [...gaps].sort((a, b) => a - b);
  const at = (q: number) => sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0;
  const total = gaps.reduce((a, b) => a + b, 0);
  return {
    frames: gaps.length,
    fps: total ? (1000 * gaps.length) / total : 0,
    median: at(0.5),
    p95: at(0.95),
    worst: sorted[sorted.length - 1] ?? 0,
    slow: gaps.filter((g) => g > SLOW_MS).length,
    draw: drawFrames ? drawMs / drawFrames : 0,
  };
}

async function sample(rig: SpeedRig, signal: AbortSignal, ms: number, tick: (seconds: number) => void): Promise<PhaseStats> {
  const gaps: number[] = [];
  const before = rig.drawn();
  const start = await nextFrame();
  let last = start;
  while (last - start < ms) {
    check(signal);
    tick((last - start) / 1000);
    const now = await nextFrame();
    gaps.push(now - last);
    last = now;
  }
  const after = rig.drawn();
  return stats(gaps, after.ms - before.ms, after.frames - before.frames);
}

async function displayRate(signal: AbortSignal): Promise<number> {
  const gaps: number[] = [];
  let last = await nextFrame();
  while (gaps.length < DISPLAY_FRAMES) {
    check(signal);
    const now = await nextFrame();
    gaps.push(now - last);
    last = now;
  }
  const mid = [...gaps].sort((a, b) => a - b)[gaps.length >> 1];
  // WebKitGTK rounds frame times to 1 ms, so only the mean of the steady frames gives the true rate.
  const steady = gaps.filter((g) => Math.abs(g - mid) <= mid * 0.25);
  const total = steady.reduce((a, b) => a + b, 0);
  return total ? (1000 * steady.length) / total : 0;
}

async function settle(rig: SpeedRig, signal: AbortSignal): Promise<number | null> {
  const start = performance.now();
  for (;;) {
    const now = await nextFrame();
    check(signal);
    if (rig.settled()) return Math.max(0, now - start);
    if (now - start >= SETTLE_LIMIT) return null;
  }
}

export async function runSpeedTest(rig: SpeedRig, signal: AbortSignal, onStep: (step: number) => void): Promise<SpeedResult> {
  onStep(1);
  rig.leave();
  rig.home();
  await settle(rig, signal);
  const display = await displayRate(signal);
  const { w, h, scale } = rig.size();

  onStep(2);
  const radius = Math.min(w, h) * 0.35;
  const pan = await sample(rig, signal, 3000, (t) => {
    const a = t * Math.PI;
    rig.panTo(radius * (Math.cos(a) - 1), radius * Math.sin(a));
  });
  rig.home();
  await settle(rig, signal);

  onStep(3);
  const zoom = await sample(rig, signal, 3000, (t) => {
    const u = (1 - Math.cos((t * 2 * Math.PI) / 3)) / 2;
    rig.zoomTo(w * 0.6, h * 0.4, scale * Math.exp(Math.log(0.45) + u * (Math.log(3.2) - Math.log(0.45))));
  });
  rig.home();
  await settle(rig, signal);

  onStep(4);
  const steps: (number | null)[] = [];
  for (const factor of [1.3, 1.3, 1 / 1.3, 1 / 1.3]) {
    rig.step(factor);
    steps.push(await settle(rig, signal));
  }
  rig.home();
  await settle(rig, signal);

  onStep(5);
  const hover = await sample(rig, signal, 2500, (t) => {
    rig.hoverAt(w * (0.2 + 0.6 * ((t * 0.35) % 1)), h * (0.5 + 0.15 * Math.sin(t * 3)));
  });
  rig.leave();

  return { display, pan, zoom, hover, steps };
}

export function verdict(p: PhaseStats, display: number): Verdict {
  if (p.fps >= (display ? Math.min(55, display * 0.9) : 55)) return "ok";
  return p.fps >= 30 ? "warn" : "bad";
}

export function webglRenderer(): string {
  const gl = document.createElement("canvas").getContext("webgl2");
  if (!gl) return "no WebGL2";
  const ext = gl.getExtension("WEBGL_debug_renderer_info");
  const name = String(gl.getParameter(ext ? ext.UNMASKED_RENDERER_WEBGL : gl.RENDERER));
  gl.getExtension("WEBGL_lose_context")?.loseContext();
  return name;
}

/** Always English: maintainers read it in an issue. */
export function speedReport(result: SpeedResult, facts: [string, string][]): string {
  const n = (v: number, digits = 1) => v.toFixed(digits);
  const row = (name: string, p: PhaseStats) =>
    [name.padEnd(7), n(p.fps).padStart(6), n(p.median).padStart(8), n(p.p95).padStart(7), n(p.worst).padStart(7), `${p.slow} of ${p.frames}`.padStart(12), n(p.draw, 2).padStart(7)].join(" ");
  const steps = result.steps.map((s) => (s == null ? `over ${SETTLE_LIMIT}` : n(s, 0))).join(", ");
  return [
    "```",
    "PoB Redux tree speed test",
    "",
    ...facts.map(([label, value]) => `${label.padEnd(20)}${value}`),
    `${"Display".padEnd(20)}${n(result.display, 0)} Hz, measured`,
    "",
    "Test       fps   median     95%   worst   over 33 ms    draw",
    row("Pan", result.pan),
    row("Zoom", result.zoom),
    row("Hover", result.hover),
    "",
    `Sharp after a zoom step: ${steps} ms`,
    "Times are milliseconds per frame. Draw is the time the app spends drawing one frame.",
    "```",
  ].join("\n");
}
