import type { Game } from "$lib/plugin-api";
import type { Plan } from "./planner.svelte";

const VERSION = 1;
const PREFIX: Record<Game, string> = { poe1: "A1", poe2: "A2" };
export const MAX_TEXT = 255;
export const MAX_NOTES = 4000;

export type Decoded = { game: Game; patch: string; plan: Plan };
export type DecodeError = "bad" | "version";

const encoder = new TextEncoder();
const decoder = new TextDecoder();

export function encodePlan(game: Game, patch: string, plan: Plan): string {
  const bytes: number[] = [];
  const u8 = (v: number) => bytes.push(v & 0xff);
  const u16 = (v: number) => bytes.push((v >> 8) & 0xff, v & 0xff);
  const str = (s: string, max = MAX_TEXT) => {
    const b = encoder.encode(s).slice(0, max);
    if (max > 255) u16(b.length);
    else u8(b.length);
    for (const x of b) u8(x);
  };
  u8(VERSION);
  str(patch);
  u16(plan.steps.length);
  for (const id of plan.steps) u16(id);
  const choices = Object.entries(plan.choices);
  u16(choices.length);
  for (const [id, effect] of choices) {
    u16(Number(id));
    u16(effect);
  }
  const milestones = plan.milestones.slice(0, 255);
  u8(milestones.length);
  for (const m of milestones) {
    u16(m.at);
    str(m.label);
  }
  str(plan.title);
  str(plan.notes, MAX_NOTES);
  let bin = "";
  for (const b of bytes) bin += String.fromCharCode(b);
  return PREFIX[game] + btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** The game a code belongs to, from its prefix, or null when it is no atlas code. */
export function codeGame(code: string): Game | null {
  const c = code.trim();
  return c.startsWith(PREFIX.poe1) ? "poe1" : c.startsWith(PREFIX.poe2) ? "poe2" : null;
}

export function decodePlan(code: string): Decoded | DecodeError {
  const c = code.trim().replace(/^.*[#?&]code=/, "");
  const game = codeGame(c);
  if (!game) return "bad";
  let bytes: Uint8Array;
  try {
    const bin = atob(c.slice(2).replace(/-/g, "+").replace(/_/g, "/"));
    bytes = Uint8Array.from(bin, (ch) => ch.charCodeAt(0));
  } catch {
    return "bad";
  }
  let p = 0;
  const need = (n: number) => {
    if (p + n > bytes.length) throw new RangeError("short");
  };
  const u8 = () => (need(1), bytes[p++]);
  const u16 = () => (need(2), (bytes[p++] << 8) | bytes[p++]);
  const str = (wide = false) => {
    const len = wide ? u16() : u8();
    need(len);
    const s = decoder.decode(bytes.slice(p, p + len));
    p += len;
    return s;
  };
  try {
    const version = u8();
    if (version !== VERSION) return version > VERSION && version <= VERSION + 8 ? "version" : "bad";
    const patch = str();
    const steps = Array.from({ length: u16() }, () => u16());
    const choices: Record<number, number> = {};
    const nc = u16();
    for (let i = 0; i < nc; i++) choices[u16()] = u16();
    const milestones = Array.from({ length: u8() }, () => ({ at: u16(), label: str() }));
    const title = str();
    const notes = str(true);
    if (p !== bytes.length) return "bad";
    return { game, patch, plan: { steps, choices, milestones, title, notes } };
  } catch {
    return "bad";
  }
}
