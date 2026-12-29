import assert from "node:assert/strict";
import { test } from "node:test";
import type { SlotInfo, SlotsResponse } from "./engine.svelte";
import { applyOptimisticWeaponLock, isWeaponSetSlot, weaponSetFamily } from "./weapon-lock.ts";

function makeSlot(overrides: Partial<SlotInfo> & { slot: string }): SlotInfo {
  return {
    label: null,
    itemId: 0,
    itemName: null,
    itemRarity: null,
    nodeId: null,
    weaponSet: null,
    shown: true,
    inactive: false,
    active: null,
    ...overrides,
  };
}

function makeResp(slots: SlotInfo[]): SlotsResponse {
  return { slots, activeItemSet: 1, weaponSet: 1, weaponSetCount: 2 };
}

test("isWeaponSetSlot matches only PoE 2 weapon slots", () => {
  for (const name of ["Weapon 1", "Weapon 1 Swap", "Weapon 1 Set 3", "Weapon 2", "Weapon 2 Swap", "Weapon 2 Set 3"]) {
    assert.equal(isWeaponSetSlot(name), true, name);
  }
  for (const name of ["Helmet", "Ring 1", "Weapon 1 Swap Jewel Socket 1", "Weapon 3", "Flask 1"]) {
    assert.equal(isWeaponSetSlot(name), false, name);
  }
  assert.equal(weaponSetFamily("Weapon 1 Swap"), "Weapon 1");
  assert.equal(weaponSetFamily("Weapon 2 Set 3"), "Weapon 2");
  assert.equal(weaponSetFamily("Helmet"), "Helmet");
});

test("locking copies clicked item metadata to all peers without touching other families", () => {
  const resp = makeResp([
    makeSlot({ slot: "Weapon 1", itemId: 10, itemName: "First Bow", itemRarity: "RARE", weaponSet: 1, lockedToAllSets: false }),
    makeSlot({ slot: "Weapon 1 Swap", itemId: 0, weaponSet: 2, lockedToAllSets: false }),
    makeSlot({ slot: "Weapon 2", itemId: 20, itemName: "Quiver", itemRarity: "MAGIC", weaponSet: 1, lockedToAllSets: false }),
    makeSlot({ slot: "Helmet", itemId: 30, itemName: "Cap", itemRarity: "NORMAL" }),
  ]);
  const next = applyOptimisticWeaponLock(resp, "Weapon 1", true);
  assert.equal(next.slots[0].lockedToAllSets, true);
  assert.deepEqual(
    { id: next.slots[1].itemId, name: next.slots[1].itemName, rarity: next.slots[1].itemRarity, locked: next.slots[1].lockedToAllSets },
    { id: 10, name: "First Bow", rarity: "RARE", locked: true },
  );
  assert.equal(next.slots[2].itemId, 20);
  assert.equal(next.slots[2].lockedToAllSets, false);
  assert.equal(next.slots[3].itemId, 30);
});

test("locking from an empty slot falls back to the non-empty sibling item", () => {
  const resp = makeResp([
    makeSlot({ slot: "Weapon 1", itemId: 0, weaponSet: 1, lockedToAllSets: false }),
    makeSlot({ slot: "Weapon 1 Swap", itemId: 12, itemName: "Swap Bow", itemRarity: "UNIQUE", weaponSet: 2, lockedToAllSets: false }),
  ]);
  const next = applyOptimisticWeaponLock(resp, "Weapon 1", true);
  assert.equal(next.slots[0].itemId, 12);
  assert.equal(next.slots[0].itemName, "Swap Bow");
  assert.equal(next.slots[0].itemRarity, "UNIQUE");
  assert.equal(next.slots[0].lockedToAllSets, true);
  assert.equal(next.slots[1].itemId, 12);
});

test("unlocking keeps the clicked slot and clears only peers sharing the same itemId", () => {
  const shared = makeResp([
    makeSlot({ slot: "Weapon 1", itemId: 15, itemName: "Shared Bow", itemRarity: "RARE", weaponSet: 1, lockedToAllSets: true }),
    makeSlot({ slot: "Weapon 1 Swap", itemId: 15, itemName: "Shared Bow", itemRarity: "RARE", weaponSet: 2, lockedToAllSets: true }),
    makeSlot({ slot: "Weapon 2", itemId: 25, itemName: "Quiver", itemRarity: "RARE", weaponSet: 1, lockedToAllSets: true }),
  ]);

  const fromMain = applyOptimisticWeaponLock(shared, "Weapon 1", false);
  assert.equal(fromMain.slots[0].itemId, 15);
  assert.equal(fromMain.slots[0].lockedToAllSets, false);
  assert.deepEqual(
    { id: fromMain.slots[1].itemId, name: fromMain.slots[1].itemName, rarity: fromMain.slots[1].itemRarity, locked: fromMain.slots[1].lockedToAllSets },
    { id: 0, name: null, rarity: null, locked: false },
  );
  assert.equal(fromMain.slots[2].itemId, 25);
  assert.equal(fromMain.slots[2].lockedToAllSets, true);

  const fromSwap = applyOptimisticWeaponLock(shared, "Weapon 1 Swap", false);
  assert.equal(fromSwap.slots[0].itemId, 0);
  assert.equal(fromSwap.slots[1].itemId, 15);
  assert.equal(fromSwap.slots[1].lockedToAllSets, false);
});

test("unlocking when peers hold different items does not clear either item", () => {
  const split = makeResp([
    makeSlot({ slot: "Weapon 1", itemId: 1, itemName: "Bow A", itemRarity: "RARE", weaponSet: 1, lockedToAllSets: false }),
    makeSlot({ slot: "Weapon 1 Swap", itemId: 2, itemName: "Bow B", itemRarity: "RARE", weaponSet: 2, lockedToAllSets: false }),
  ]);
  const next = applyOptimisticWeaponLock(split, "Weapon 1", false);
  assert.equal(next.slots[0].itemId, 1);
  assert.equal(next.slots[1].itemId, 2);
});
