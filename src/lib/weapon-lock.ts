import type { SlotsResponse } from "./engine.svelte";

/** Matches PoE 2 weapon slots that participate in weapon set locking (main, Swap, Set 3). */
export const isWeaponSetSlot = (slot: string): boolean => /^(Weapon [12])( Swap| Set 3)?$/.test(slot);

/** Canonical weapon family ("Weapon 1" or "Weapon 2"). */
export const weaponSetFamily = (slot: string): string => slot.replace(/ (Swap|Set 3)$/, "");

/**
 * Computes the optimistic SlotsResponse update when toggling a weapon set lock.
 * - Locking copies item metadata from the clicked slot (or a non-empty sibling) to all peers in the family.
 * - Unlocking keeps the clicked slot's item and clears peers that share that exact itemId.
 */
export function applyOptimisticWeaponLock(resp: SlotsResponse, slot: string, locked: boolean): SlotsResponse {
  const canon = weaponSetFamily(slot);
  const clicked = resp.slots.find((s) => s.slot === slot);
  const source =
    (clicked && clicked.itemId !== 0
      ? clicked
      : resp.slots.find((s) => weaponSetFamily(s.slot) === canon && s.itemId !== 0)) ?? null;
  const keptId = clicked?.itemId ?? 0;

  return {
    ...resp,
    slots: resp.slots.map((s) => {
      if (weaponSetFamily(s.slot) !== canon) return s;
      if (locked) {
        return {
          ...s,
          lockedToAllSets: true,
          ...(source ? { itemId: source.itemId, itemName: source.itemName, itemRarity: source.itemRarity } : {}),
        };
      }
      const clearPeer = keptId !== 0 && s.slot !== slot && s.itemId === keptId;
      return {
        ...s,
        lockedToAllSets: false,
        ...(clearPeer ? { itemId: 0, itemName: null, itemRarity: null } : {}),
      };
    }),
  };
}
