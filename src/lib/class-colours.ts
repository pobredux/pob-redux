import type { ClassInfo } from "./engine.svelte";

// As PoB colours classes: by their strongest base attributes.
const ATTR_COLOUR: Record<string, string> = {
  "100": "var(--c-life)",
  "010": "var(--ok)",
  "001": "var(--c-mana)",
  "110": "var(--c-rare)",
  "101": "var(--c-chaos)",
  "011": "var(--c-es)",
  "111": "color-mix(in oklab, var(--c-normal) 45%, var(--c-life))",
};
// A wider hue step would cross into a neighbouring class's hue, so siblings also step in lightness.
const ASCENDANCY_HUE_STEP = 12;
const ASCENDANCY_LIGHTNESS_STEP = 0.07;

export function classColours(classes: ClassInfo[]): Map<string, string> {
  const map = new Map<string, string>();
  for (const c of classes) {
    const attrs = [c.str ?? 0, c.dex ?? 0, c.int ?? 0];
    const top = Math.max(...attrs);
    const colour = ATTR_COLOUR[attrs.map((v) => (v === top ? 1 : 0)).join("")];
    if (!top || !colour) continue;
    map.set(c.name, colour);
    c.ascendancies.forEach((a, i, all) => {
      const t = all.length > 1 ? (2 * i) / (all.length - 1) - 1 : 0;
      const shade = `oklch(from ${colour} calc(l - ${ASCENDANCY_LIGHTNESS_STEP * t}) c calc(h + ${ASCENDANCY_HUE_STEP * t}))`;
      map.set(a.name, shade);
      if (a.internalId) map.set(a.internalId, shade);
    });
  }
  return map;
}
