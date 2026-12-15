import { expect, test } from "bun:test";
import { assignedGems, equipmentArea, PANEL_LAYOUT, panelRect, socketedGems, visibleEquipment, weaponSwapRect } from "../src/lib/equipment";
import type { GemInfo, SlotInfo, SocketGroup } from "../src/lib/engine.svelte";

test("panel slot rectangles stay inside each game's panel bounds and map swaps", () => {
  for (const game of ["poe1", "poe2"] as const) {
    const layout = PANEL_LAYOUT[game];
    for (const [slot, r] of Object.entries(layout.slots)) {
      expect(r.x, `${game} ${slot}`).toBeGreaterThanOrEqual(0);
      expect(r.y, `${game} ${slot}`).toBeGreaterThanOrEqual(0);
      expect(r.x + r.w, `${game} ${slot}`).toBeLessThanOrEqual(layout.width);
      expect(r.y + r.h, `${game} ${slot}`).toBeLessThanOrEqual(layout.height);
    }
    for (const r of layout.weaponSwaps.flatMap((rect) => [rect, weaponSwapRect(rect, 3)])) {
      expect(r.x).toBeGreaterThanOrEqual(0);
      expect(r.y).toBeGreaterThanOrEqual(0);
      expect(r.x + r.w).toBeLessThanOrEqual(layout.width);
      expect(r.y + r.h).toBeLessThanOrEqual(layout.height);
    }
    expect(panelRect(game, "Weapon 1 Swap")).toEqual(panelRect(game, "Weapon 1"));
    expect(panelRect(game, "Weapon 2 Swap")).toEqual(panelRect(game, "Weapon 2"));
    expect(panelRect(game, "Weapon 1 Set 3")).toEqual(panelRect(game, "Weapon 1"));
    expect(panelRect(game, "Weapon 2 Set 3")).toEqual(panelRect(game, "Weapon 2"));
    expect(panelRect(game, "Body Armour Jewel Socket 1")).toBeUndefined();
  }
});

test("only the visible weapon set and active equipment appear", () => {
  const slots = [
    { slot: "Weapon 1", shown: false, inactive: false, nodeId: null },
    { slot: "Weapon 1 Swap", shown: true, inactive: false, nodeId: null },
    { slot: "Ring 3", shown: false, inactive: false, nodeId: null },
    { slot: "Jewel 1", shown: true, inactive: false, nodeId: 123 },
    { slot: "Charm 3", shown: true, inactive: true, nodeId: null },
    { slot: "Body Armour", shown: true, inactive: false, nodeId: null },
  ] as SlotInfo[];
  expect(visibleEquipment(slots).map((slot) => slot.slot)).toEqual(["Weapon 1 Swap", "Body Armour"]);
  expect(equipmentArea("Weapon 1 Swap")).toBe(equipmentArea("Weapon 1"));
  expect(equipmentArea("Weapon 2 Set 3")).toBe(equipmentArea("Weapon 2"));
  expect(equipmentArea("Body Armour Jewel Socket 1")).toBeUndefined();
});

const skillGroup = (index: number, colours: string[]) => ({
  index, slot: "Body Armour", enabled: true, source: null, grantedBy: null,
  gems: colours.map((socketColour, i) => ({ index: i + 1, name: `Gem ${index}:${i}`, socketColour, enabled: true })),
}) as SocketGroup;

test("gems fit colours and white sockets without separating a skill group", () => {
  const sockets = ["W", "B", "R", "G", "B", "A"].map((colour, index) => ({ colour, group: index < 3 ? 0 : 1 }));
  const result = socketedGems("Body Armour", sockets, [skillGroup(1, ["B", "G", "R"]), skillGroup(2, ["B", "G"])]);
  expect(result.map((entry) => entry?.gem.socketColour ?? null)).toEqual(["G", "B", "R", "G", "B", null]);
  expect(result.slice(0, 3).every((entry) => entry?.groupIndex === 1)).toBe(true);
  expect(result.slice(3, 5).every((entry) => entry?.groupIndex === 2)).toBe(true);
});

test("a skill group cannot cross disconnected links or fill an abyssal socket", () => {
  const sockets = [{ colour: "B", group: 0 }, { colour: "G", group: 1 }, { colour: "A", group: 1 }];
  expect(socketedGems("Body Armour", sockets, [skillGroup(1, ["B", "G"])])).toEqual([null, null, null]);
  expect(socketedGems("Body Armour", [], [skillGroup(1, ["B"])])).toEqual([]);
});

test("allocation backtracks so a flexible gem does not consume a required colour", () => {
  const sockets = [{ colour: "B", group: 0 }, { colour: "R", group: 0 }];
  const result = socketedGems("Body Armour", sockets, [skillGroup(1, ["W"]), skillGroup(2, ["B"])]);
  expect(result.map((entry) => entry?.groupIndex)).toEqual([2, 1]);
});

test("assigned gems preserve exact weapon sets and exclude item-granted duplicates", () => {
  const gem = { index: 1, name: "Fireball", enabled: true, granted: null } as GemInfo;
  const group = { index: 1, slot: "Weapon 1", enabled: true, source: null, grantedBy: null, gems: [gem] } as SocketGroup;
  const groups = [group, { ...group, index: 2, source: "Item:1:Weapon" }, { ...group, index: 3, slot: "Weapon 1 Swap" }, { ...group, index: 4, gems: [{ ...gem, granted: "Weapon" }] }];
  expect(assignedGems("Weapon 1", groups).map((entry) => entry.groupIndex)).toEqual([1]);
  expect(assignedGems("Weapon 1 Swap", groups).map((entry) => entry.groupIndex)).toEqual([3]);
  expect(assignedGems("Weapon 1", [{ ...group, enabled: false }])[0].enabled).toBe(false);
});
