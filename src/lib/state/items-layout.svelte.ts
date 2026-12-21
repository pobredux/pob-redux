import type { CardSpecs } from "$lib/card-columns";
import { CardLayout } from "$lib/state/card-layout.svelte";

export type ItemCard = "equipment" | "slots" | "list" | "jewels" | "copied" | "database";

const specs: CardSpecs<ItemCard> = {
  equipment: { size: "content", width: 380, min: 260 },
  slots: { size: "content", width: 380, min: 260 },
  list: { size: "list", width: 400, min: 210 },
  jewels: { size: "content", width: 340, min: 210 },
  copied: { size: "list", width: 400, min: 210 },
  database: { size: "fill", width: 400, min: 210 },
};

const defaults: ItemCard[][] = [["equipment", "slots"], ["list", "jewels", "copied"], ["database"]];

/** The old three-column tab saved the equipment width in pixels and the list's share of the rest. */
function readColumnWidths(saved: unknown) {
  const { slots, list } = (saved ?? {}) as { slots?: unknown; list?: unknown };
  if (typeof slots !== "number" && typeof list !== "number") return null;
  const share = typeof list === "number" ? Math.min(0.9, Math.max(0.1, list)) : 0.5;
  const widths = [typeof slots === "number" ? slots : specs.equipment.width, share * 800, (1 - share) * 800];
  return defaults.map((cards, i) => ({ cards, width: widths[i] }));
}

export const itemsLayout = new CardLayout<ItemCard>({
  key: "pob-redux:items-layout",
  specs,
  defaults,
  legacy: { key: "pob-redux:items-columns", read: readColumnWidths },
});
