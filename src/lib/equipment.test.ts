import assert from "node:assert/strict";
import { test } from "node:test";
import type { SlotInfo } from "./engine.svelte";
import { PANEL_LAYOUT, panelRect, slotArtBase, trayLayout, weaponMinis } from "./equipment.ts";

const slot = (name: string, weaponSet: number | null = null) => ({ slot: name, weaponSet, itemId: 0, nodeId: null }) as SlotInfo;
const weapons = [slot("Weapon 1", 1), slot("Weapon 1 Swap", 2), slot("Weapon 1 Set 3", 3), slot("Weapon 1 Swap Jewel Socket 1", 2), slot("Weapon 2", 1), slot("Weapon 2 Swap", 2), slot("Weapon 2 Set 3", 3), slot("Helmet")];

test("the small windows show the weapon sets that are not in use", () => {
  const names = (set: number, count: number) => weaponMinis("poe2", weapons, set, count).map((mini) => mini.slot.slot);
  assert.deepEqual(names(1, 2), ["Weapon 1 Swap", "Weapon 2 Swap"]);
  assert.deepEqual(names(2, 2), ["Weapon 1", "Weapon 2"]);
  assert.deepEqual(names(2, 3), ["Weapon 1", "Weapon 1 Set 3", "Weapon 2", "Weapon 2 Set 3"]);
});

test("the small windows stay clear of each other and of the weapon slots", () => {
  for (const game of ["poe1", "poe2"] as const) {
    const [first, second] = weaponMinis(game, weapons, 1, 3).map((mini) => mini.frame);
    assert.ok(first.y + first.h <= second.y);
    assert.ok(first.x + first.w <= PANEL_LAYOUT[game].slots["Weapon 1"].x);
    const right = PANEL_LAYOUT[game].slots["Weapon 2"];
    assert.ok(PANEL_LAYOUT[game].weaponMinis.frames[1].x >= right.x + right.w);
  }
});

test("charms 4 to 6 have a place only on the six charm panel", () => {
  assert.equal(panelRect("poe2", "Charm 4"), undefined);
  assert.ok(panelRect("poe2", "Charm 4", true));
  assert.notDeepEqual(panelRect("poe2", "Charm 1", true), panelRect("poe2", "Charm 1"));
  assert.deepEqual(panelRect("poe2", "Helmet", true), panelRect("poe2", "Helmet"));
});

test("the lower section centres its slots and adds rows as needed", () => {
  for (const game of ["poe1", "poe2"] as const) {
    const { perRow } = PANEL_LAYOUT[game].tray;
    const two = trayLayout(game, 2);
    const [a, b] = two.cells.map((cell) => cell.frame);
    assert.equal(a.x, two.width - (b.x + b.w));
    const wrapped = trayLayout(game, perRow + 1);
    assert.ok(wrapped.height > two.height);
    for (const { frame } of wrapped.cells) assert.ok(frame.x >= 0 && frame.x + frame.w <= wrapped.width && frame.y + frame.h <= wrapped.height);
  }
});

test("coins and item sockets have placeholder art", () => {
  assert.equal(slotArtBase("poe2", "Prospero's Coin 2"), "Prospero's Coin");
  assert.equal(slotArtBase("poe1", "Belt Abyssal Socket 1"), "Murderous Eye Jewel");
  assert.equal(slotArtBase("poe2", "Body Armour Jewel Socket 1"), "Ruby");
  assert.equal(slotArtBase("poe1", "Unknown 1"), null);
});
