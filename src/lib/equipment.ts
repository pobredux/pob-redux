import type { ItemSocket, SlotInfo, SocketGroup } from "./engine.svelte";

export const EQUIPMENT_LAYOUT: Record<string, string> = {
  "Weapon 1": "1 / 1 / 5 / 3",
  "Weapon 2": "1 / 7 / 5 / 9",
  Helmet: "1 / 4 / 3 / 6",
  "Body Armour": "3 / 4 / 6 / 6",
  Amulet: "3 / 6 / 4 / 7",
  "Ring 1": "4 / 3 / 5 / 4",
  "Ring 2": "4 / 6 / 5 / 7",
  "Ring 3": "3 / 3 / 4 / 4",
  Gloves: "5 / 2 / 7 / 4",
  Boots: "5 / 6 / 7 / 8",
  Belt: "6 / 4 / 7 / 6",
};

export const WICKERMAN_AREAS = ["1 / 4 / 3 / 6", "3 / 4 / 5 / 6", "3 / 2 / 5 / 4", "5 / 4 / 7 / 6"];

export const isWickermanSlot = (slot: SlotInfo) => slot.group === "wickerman";

export const firstSetSlot = (slot: string) => slot.replace(/ (Swap|Set 3)$/, "");

export function equipmentArea(slot: string): string | undefined {
  return EQUIPMENT_LAYOUT[firstSetSlot(slot)];
}

export interface PanelRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface PanelLayout {
  width: number;
  height: number;
  ring3Frame: PanelRect;
  weaponSwaps: [PanelRect, PanelRect];
  weaponMinis: { frames: [PanelRect, PanelRect]; opening: PanelRect };
  sixCharms?: { frame: PanelRect; slots: Record<string, PanelRect> };
  tray: { top: number; bottom: number; frame: number; opening: number; pitch: number; row: number; perRow: number };
  slots: Record<string, PanelRect>;
}

export const PANEL_LAYOUT: Record<"poe1" | "poe2", PanelLayout> = {
  poe1: {
    width: 1310,
    height: 977,
    ring3Frame: { x: 384, y: 243, w: 122, h: 119 },
    weaponSwaps: [
      { x: 180, y: 12, w: 116, h: 50 },
      { x: 1006, y: 12, w: 116, h: 50 },
    ],
    weaponMinis: {
      frames: [
        { x: 22, y: 60, w: 103, h: 178 },
        { x: 1179, y: 60, w: 103, h: 178 },
      ],
      opening: { x: 13, y: 11, w: 77, h: 155 },
    },
    tray: { top: 20, bottom: 24, frame: 122, opening: 10, pitch: 132, row: 130, perRow: 8 },
    slots: {
      "Weapon 1": { x: 134, y: 67, w: 209, h: 417 },
      Helmet: { x: 547, y: 41, w: 209, h: 207 },
      "Weapon 2": { x: 960, y: 67, w: 209, h: 417 },
      "Ring 3": { x: 393, y: 252, w: 104, h: 101 },
      Amulet: { x: 806, y: 252, w: 104, h: 101 },
      "Ring 1": { x: 393, y: 382, w: 104, h: 102 },
      "Body Armour": { x: 547, y: 277, w: 209, h: 312 },
      "Ring 2": { x: 806, y: 382, w: 104, h: 102 },
      Gloves: { x: 288, y: 513, w: 209, h: 207 },
      Belt: { x: 547, y: 619, w: 209, h: 101 },
      Boots: { x: 806, y: 513, w: 209, h: 207 },
      "Flask 1": { x: 395, y: 749, w: 104, h: 206 },
      "Flask 2": { x: 503, y: 749, w: 102, h: 206 },
      "Flask 3": { x: 609, y: 749, w: 101, h: 206 },
      "Flask 4": { x: 714, y: 749, w: 101, h: 206 },
      "Flask 5": { x: 820, y: 749, w: 103, h: 206 },
    },
  },
  poe2: {
    width: 1310,
    height: 978,
    ring3Frame: { x: 387, y: 242, w: 122, h: 122 },
    weaponSwaps: [
      { x: 171, y: 20, w: 142, h: 43 },
      { x: 997, y: 20, w: 142, h: 43 },
    ],
    weaponMinis: {
      frames: [
        { x: 20, y: 60, w: 105, h: 200 },
        { x: 1185, y: 60, w: 105, h: 200 },
      ],
      opening: { x: 12, y: 14, w: 81, h: 168 },
    },
    sixCharms: {
      frame: { x: 489, y: 740, w: 332, h: 224 },
      slots: {
        "Charm 1": { x: 498, y: 747, w: 102, h: 103 },
        "Charm 2": { x: 604, y: 747, w: 102, h: 103 },
        "Charm 3": { x: 710, y: 747, w: 102, h: 103 },
        "Charm 4": { x: 498, y: 854, w: 102, h: 103 },
        "Charm 5": { x: 604, y: 854, w: 102, h: 103 },
        "Charm 6": { x: 710, y: 854, w: 102, h: 103 },
      },
    },
    tray: { top: 48, bottom: 36, frame: 122, opening: 10, pitch: 162, row: 134, perRow: 7 },
    slots: {
      "Weapon 1": { x: 138, y: 67, w: 208, h: 418 },
      Helmet: { x: 551, y: 41, w: 208, h: 208 },
      "Weapon 2": { x: 964, y: 67, w: 208, h: 418 },
      "Ring 3": { x: 397, y: 252, w: 103, h: 102 },
      Amulet: { x: 810, y: 252, w: 103, h: 102 },
      "Ring 1": { x: 397, y: 383, w: 103, h: 102 },
      "Body Armour": { x: 551, y: 278, w: 208, h: 313 },
      "Ring 2": { x: 810, y: 383, w: 103, h: 102 },
      Gloves: { x: 292, y: 514, w: 208, h: 208 },
      Belt: { x: 551, y: 619, w: 208, h: 103 },
      Boots: { x: 810, y: 514, w: 208, h: 208 },
      "Flask 1": { x: 363, y: 748, w: 110, h: 209 },
      "Charm 1": { x: 498, y: 801, w: 102, h: 104 },
      "Charm 2": { x: 604, y: 801, w: 102, h: 104 },
      "Charm 3": { x: 710, y: 801, w: 101, h: 104 },
      "Flask 2": { x: 837, y: 748, w: 110, h: 209 },
    },
  },
};

export function weaponSwapRect(rect: PanelRect, sets: number): PanelRect {
  const w = (rect.w / 2) * sets;
  return { ...rect, x: rect.x + (rect.w - w) / 2, w };
}

export function panelRect(game: "poe1" | "poe2", slot: string, sixCharms = false): PanelRect | undefined {
  const layout = PANEL_LAYOUT[game];
  return (sixCharms ? layout.sixCharms?.slots[slot] : undefined) ?? layout.slots[firstSetSlot(slot)];
}

const inset = (rect: PanelRect, by: number): PanelRect => ({ x: rect.x + by, y: rect.y + by, w: rect.w - by * 2, h: rect.h - by * 2 });

export interface WeaponMini {
  slot: SlotInfo;
  frame: PanelRect;
  rect: PanelRect;
}

export function weaponMinis(game: "poe1" | "poe2", slots: SlotInfo[], weaponSet: number, weaponSetCount: number): WeaponMini[] {
  const { frames, opening } = PANEL_LAYOUT[game].weaponMinis;
  return ["Weapon 1", "Weapon 2"].flatMap((name, side) =>
    slots
      .filter((slot) => slot.weaponSet != null && slot.weaponSet !== weaponSet && slot.weaponSet <= weaponSetCount && firstSetSlot(slot.slot) === name)
      .sort((a, b) => a.weaponSet! - b.weaponSet!)
      .map((slot, index) => {
        const frame = { ...frames[side], y: frames[side].y + index * (frames[side].h + 6) };
        return { slot, frame, rect: { x: frame.x + opening.x, y: frame.y + opening.y, w: opening.w, h: opening.h } };
      }),
  );
}

export function trayLayout(game: "poe1" | "poe2", count: number) {
  const { width, tray } = PANEL_LAYOUT[game];
  const rows = Math.ceil(count / tray.perRow);
  const cells = Array.from({ length: count }, (_, index) => {
    const row = Math.floor(index / tray.perRow);
    const inRow = Math.min(tray.perRow, count - row * tray.perRow);
    const left = (width - tray.frame - (inRow - 1) * tray.pitch) / 2;
    const frame = { x: left + (index % tray.perRow) * tray.pitch, y: tray.top + row * tray.row, w: tray.frame, h: tray.frame };
    return { frame, rect: inset(frame, tray.opening) };
  });
  return { width, height: tray.top + (rows - 1) * tray.row + tray.frame + tray.bottom, cells };
}

// Plain bases with art in poe-art's maps for each game, drawn faintly in empty slots.
const SLOT_ART: Record<"poe1" | "poe2", Record<string, string>> = {
  poe1: {
    "Weapon 1": "Copper Sword",
    "Weapon 2": "Plank Kite Shield",
    Helmet: "Iron Hat",
    "Body Armour": "Plate Vest",
    Gloves: "Iron Gauntlets",
    Boots: "Iron Greaves",
    Belt: "Leather Belt",
    Amulet: "Jade Amulet",
    Ring: "Iron Ring",
    "Flask 1": "Small Life Flask",
    "Flask 2": "Small Mana Flask",
    Flask: "Quicksilver Flask",
    "Abyssal Socket": "Murderous Eye Jewel",
    Graft: "Battering Uulgraft",
  },
  poe2: {
    "Weapon 1": "Broadsword",
    "Weapon 2": "Splintered Tower Shield",
    Helmet: "Rusted Greathelm",
    "Body Armour": "Rusted Cuirass",
    Gloves: "Stocky Mitts",
    Boots: "Iron Greaves",
    Belt: "Heavy Belt",
    Amulet: "Jade Amulet",
    Ring: "Iron Ring",
    "Flask 1": "Lesser Life Flask",
    "Flask 2": "Lesser Mana Flask",
    Charm: "Thawing Charm",
    "Prospero's Coin": "Prospero's Coin",
    "Jewel Socket": "Ruby",
  },
};

export function slotArtBase(game: "poe1" | "poe2", slot: string): string | null {
  const table = SLOT_ART[game];
  const key = firstSetSlot(slot);
  const kind = key.replace(/ \d+$/, "");
  const socket = /(Abyssal|Jewel) Socket$/.exec(kind)?.[0];
  return table[key] ?? table[kind] ?? (socket ? table[socket] : undefined) ?? null;
}

export function visibleEquipment(slots: SlotInfo[]): SlotInfo[] {
  return slots.filter((slot) => slot.shown && !slot.inactive && slot.nodeId == null);
}

export function assignedGems(slot: string, groups: SocketGroup[]) {
  return groups.filter((group) => group.slot === slot && !group.source && !group.grantedBy)
    .flatMap((group) => group.gems.filter((gem) => !gem.granted && (gem.name || gem.nameSpec))
      .map((gem) => ({ gem, groupIndex: group.index, enabled: group.enabled && gem.enabled })));
}

type AssignedGem = ReturnType<typeof assignedGems>[number];

export function socketedGems(slot: string, sockets: ItemSocket[], groups: SocketGroup[]): (AssignedGem | null)[] {
  const entries = assignedGems(slot, groups);
  const linkedGroups = [...new Set(entries.map((entry) => entry.groupIndex))]
    .map((id) => entries.filter((entry) => entry.groupIndex === id))
    .sort((a, b) => Number(b[0].enabled) - Number(a[0].enabled) || b.length - a.length);
  const components = [...new Set(sockets.map((socket) => socket.group))]
    .map((group) => sockets.flatMap((socket, index) => socket.group === group && socket.colour !== "A" ? [index] : []));
  const fits = (entry: AssignedGem, index: number) => {
    const colour = entry.gem.socketColour;
    return !colour || colour === "W" || sockets[index].colour === "W" || sockets[index].colour === colour;
  };
  type Placement = { index: number; entry: AssignedGem };
  const memo = new Map<string, Placement[]>();
  function place(groupIndex: number, used: Set<number>): Placement[] {
    if (groupIndex >= linkedGroups.length || used.size >= sockets.length) return [];
    const key = `${groupIndex}:${[...used].sort((a, b) => a - b).join(",")}`;
    const cached = memo.get(key);
    if (cached) return cached;
    const group = linkedGroups[groupIndex];
    let best: Placement[] = [];
    for (const component of components) {
      const free = component.filter((index) => !used.has(index));
      if (free.length < group.length) continue;
      function match(gemIndex: number, remaining: number[], placements: Placement[]) {
        if (gemIndex === group.length) {
          const nextUsed = new Set([...used, ...placements.map((p) => p.index)]);
          const candidate = [...placements, ...place(groupIndex + 1, nextUsed)];
          if (candidate.length > best.length) best = candidate;
          return;
        }
        for (const index of remaining) {
          if (fits(group[gemIndex], index)) {
            match(gemIndex + 1, remaining.filter((i) => i !== index), [...placements, { index, entry: group[gemIndex] }]);
          }
        }
      }
      match(0, free, []);
    }
    const skipped = place(groupIndex + 1, used);
    if (skipped.length > best.length) best = skipped;
    memo.set(key, best);
    return best;
  }
  const result: (AssignedGem | null)[] = sockets.map(() => null);
  for (const { index, entry } of place(0, new Set())) result[index] = entry;
  return result;
}

// Socket order snakes down each pair of rows, as in the game inventory.
export function socketPosition(index: number, count = 6) {
  const row = Math.floor(index / 2);
  return { x: count === 1 ? 24 : 12 + (row % 2 ? 1 - index % 2 : index % 2) * 24, y: 12 + row * 24 };
}
