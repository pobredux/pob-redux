import type { SocketedJewel, TreeState, WeaponSet } from "$lib/engine.svelte";
import type { AssetStore } from "./assets";

// Connector art approximated as two-tone strokes (widths in tree units),
// sampled from PoB's Character_orbit_*.png line art.
export const LINE = {
  Normal: { outer: "#141210", inner: "#3a3122", ow: 12, iw: 3.5 },
  Intermediate: { outer: "#2e2a24", inner: "#9b917c", ow: 13, iw: 5 },
  Active: { outer: "#5d4717", inner: "#d9b256", ow: 14, iw: 7 },
  Set1Path: { outer: "#270004", inner: "#860010", ow: 13, iw: 5 },
  Set2Path: { outer: "#092a11", inner: "#1f913a", ow: 13, iw: 5 },
  Set3Path: { outer: "#0b1b2b", inner: "#245b91", ow: 13, iw: 5 },
  Set1: { outer: "#500003", inner: "#bc000b", ow: 14, iw: 7 },
  Set2: { outer: "#12470a", inner: "#2bb228", ow: 14, iw: 7 },
  Set3: { outer: "#13304d", inner: "#3078c0", ow: 14, iw: 7 },
  CompareGain: { outer: "#173d24", inner: "#67d38a", ow: 13, iw: 6 },
  CompareLoss: { outer: "#4a1616", inner: "#f06a6a", ow: 13, iw: 6 },
  Depend: { outer: "#4a1616", inner: "#f06a6a", ow: 14, iw: 7 },
  Reveal: { outer: "#173d24", inner: "#67d38a", ow: 14, iw: 7 },
} as const;
export type LineState = keyof typeof LINE;

// PoB's WEAPONSET1-3 colour codes, which it multiplies into weapon set art.
export const SET_TINT = ["", "#dd0022", "#33ff77", "#40a0ff"];

export const SET_LINE = ["Active", "Set1", "Set2", "Set3"] as const satisfies readonly LineState[];
export const SET_PATH_LINE = ["Intermediate", "Set1Path", "Set2Path", "Set3Path"] as const satisfies readonly LineState[];

export function weaponSetMap(t: Pick<TreeState, "weaponSet1Nodes" | "weaponSet2Nodes" | "weaponSet3Nodes"> | null | undefined): Map<number, WeaponSet> {
  const map = new Map<number, WeaponSet>();
  if (!t) return map;
  for (const id of t.weaponSet1Nodes) map.set(id, 1);
  for (const id of t.weaponSet2Nodes) map.set(id, 2);
  for (const id of t.weaponSet3Nodes) map.set(id, 3);
  return map;
}

// PoE2 ships no greyed icons, so PoB halves an unallocated one's colour; PoE1's are already grey.
export const OFF_SHADE = { poe1: "rgba(0, 0, 0, 0.3)", poe2: "rgba(0, 0, 0, 0.5)" };

/** PoB's GetJewelSocketOverlay: the art a socketed jewel puts in its socket, by base. */
export function socketArt(base: string | null, expansion: boolean): string | null {
  if (!base) return null;
  const alt = expansion ? "Alt" : "";
  switch (base) {
    case "Crimson Jewel":
      return `JewelSocketActiveRed${alt}`;
    case "Viridian Jewel":
      return `JewelSocketActiveGreen${alt}`;
    case "Cobalt Jewel":
      return `JewelSocketActiveBlue${alt}`;
    case "Prismatic Jewel":
      return `JewelSocketActivePrismatic${alt}`;
    case "Timeless Jewel":
      return `JewelSocketActiveLegion${alt}`;
    case "Large Cluster Jewel":
      return "JewelSocketActiveAltPurple";
    case "Medium Cluster Jewel":
      return "JewelSocketActiveAltBlue";
    case "Small Cluster Jewel":
      return "JewelSocketActiveAltRed";
    case "Ursine Charm":
      return "CharmSocketActiveStr";
    case "Corvine Charm":
      return "CharmSocketActiveInt";
    case "Lupine Charm":
      return "CharmSocketActiveDex";
  }
  if (base.endsWith("Eye Jewel")) return `JewelSocketActiveAbyss${alt}`;
  return null;
}

export function jewelArt(store: AssetStore | null, jewel: SocketedJewel, expansion: boolean): string | null {
  return socketArt(jewel.baseName, expansion) ?? (jewel.title && store?.has(jewel.title) ? jewel.title : jewel.baseName);
}

/** A timeless jewel's legion when PoB did not say: PoE1's titles are fixed per legion. */
function conquerorOf(title: string | null): string | null {
  if (!title) return null;
  if (title.startsWith("Glorious Vanity")) return "vaal";
  if (title.startsWith("Lethal Pride")) return "karui";
  if (title.startsWith("Brutal Restraint")) return "maraketh";
  if (title.startsWith("Militant Faith")) return "templar";
  if (title.startsWith("Elegant Hubris")) return "eternal";
  if (title.startsWith("Heroic Tragedy")) return "kalguur";
  return null;
}

/** The ring pair a timeless-style jewel draws instead of the shaded rings, in either game's asset naming. */
export function timelessRings(j: SocketedJewel, A: AssetStore | null): [string, string] | null {
  const c = j.conqueror ?? conquerorOf(j.title);
  if (!c || !A) return null;
  const poe1: Record<string, string> = { vaal: "Vaal", karui: "Karui", maraketh: "Maraketh", templar: "Templar", eternal: "EternalEmpire", kalguur: "Kalguuran" };
  const p1 = poe1[c];
  if (p1 && A.has(`${p1}JewelCircle1`)) return [`${p1}JewelCircle1`, `${p1}JewelCircle2`];
  const dir = "art/textures/interface/2d/2dart/uiimages/ingame/";
  if (c.startsWith("abyss")) {
    const one = `${dir}abyss/abysspassiveskillscreenjewelcircle1.dds`;
    return A.has(one) ? [one, one] : null;
  }
  for (const p2 of [c, c === "kalguur" ? "kalguuran" : c === "eternal" ? "eternalempire" : c]) {
    const one = `${dir}passiveskillscreen${p2}jewelcircle1.dds`;
    if (A.has(one)) return [one, `${dir}passiveskillscreen${p2}jewelcircle2.dds`];
  }
  return null;
}

export function pobColor(code: string, fallback: string): string {
  const hit = /\^x([0-9a-fA-F]{6})/.exec(code);
  return hit ? `#${hit[1]}` : fallback;
}

/** Keep square sprite sheets inside the circular node frame. */
export function drawCircularAsset(ctx: CanvasRenderingContext2D, store: AssetStore, name: string, cx: number, cy: number, radius: number, disabled = false) {
  if (store.rect(name, disabled)?.round) {
    store.draw(ctx, name, cx, cy, radius, radius, disabled);
    return;
  }
  ctx.save();
  ctx.beginPath();
  ctx.arc(cx, cy, radius, 0, Math.PI * 2);
  ctx.clip();
  store.draw(ctx, name, cx, cy, radius, radius, disabled);
  ctx.restore();
}
