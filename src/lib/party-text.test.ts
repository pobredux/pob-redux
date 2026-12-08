import assert from "node:assert/strict";
import { describe, test } from "node:test";
import type { PartyMod } from "$lib/engine.svelte";
import { modLines } from "./party-text";

function mod(name: string, value: number, flags: string[] = []): PartyMod {
  return { name, type: "BASE", value, flags, keywordFlags: [], tags: [], source: null };
}

describe("modLines", () => {
  test("pairs added damage when a Max comes before its Min", () => {
    const lines = modLines([mod("FireMin", 154, ["Attack"]), mod("FireMax", 219, ["Spell"]), mod("FireMin", 154, ["Spell"]), mod("FireMax", 219, ["Attack"])], 298);
    assert.deepEqual(lines, ["Adds 458 to 652 Fire Damage (Attack)", "Adds 458 to 652 Fire Damage (Spell)"]);
  });

  test("keeps an unpaired Max as its own line", () => {
    assert.deepEqual(modLines([mod("ColdMax", 10)]), ["+10 Cold Max"]);
  });
});
