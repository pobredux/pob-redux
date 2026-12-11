import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { columnKeys, formatSpec, moveStat, type ColumnLists } from "./stats";

const num = (v: number, digits: number) => v.toFixed(digits);
const values = (stats: Record<string, number | null>) => (key: string) => stats[key] ?? null;
const empty = { offence: null, resources: null, resists: null, defences: null };

describe("columnKeys", () => {
  test("defaults hide empty rows and show Rage while it has a maximum", () => {
    const keys = columnKeys("resources", empty, { minion: false, poe2: true }, values({ Life: 3898, Mana: 1017, Spirit: 115, MaximumRage: 30, Rage: 0 }));
    assert.deepEqual(keys, ["Life", "Mana", "Spirit", "Rage"]);
  });

  test("a minion main skill reads offence from the minion", () => {
    const keys = columnKeys("offence", empty, { minion: true, poe2: true }, values({ "Minion.CritChance": 12.85, "Minion.CritMultiplier": 2.4, CritChance: 0 }));
    assert.deepEqual(keys, ["Minion.CritChance", "Minion.CritMultiplier"]);
  });

  test("a user's list shows as it is, zeros and empty lists included", () => {
    const columns = { ...empty, offence: ["Armour", "Rage"], defences: [] };
    assert.deepEqual(columnKeys("offence", columns, { minion: false, poe2: true }, values({})), ["Armour", "Rage"]);
    assert.deepEqual(columnKeys("defences", columns, { minion: false, poe2: true }, values({ Armour: 500 })), []);
  });
});

describe("formatSpec", () => {
  test("follows PoB's format and scaling", () => {
    assert.equal(formatSpec(12.345, { fmt: ".2f%%", pc: false, mod: false }, num), "12.35%");
    assert.equal(formatSpec(0.25, { fmt: "+d%%", pc: true, mod: false }, num), "+25%");
    assert.equal(formatSpec(1.3, { fmt: "+d%%", pc: false, mod: true }, num), "+30%");
    assert.equal(formatSpec(-5, { fmt: "+d%%", pc: false, mod: false }, num), "-5%");
    assert.equal(formatSpec(42.6, { fmt: "d", pc: false, mod: false }, num), "43");
  });
});

describe("moveStat", () => {
  const lists: ColumnLists = { offence: ["Speed", "CritChance"], resources: ["Life"], resists: [], defences: ["A", "B", "C", "D", "E", "F"] };

  test("reorders within a column and moves across columns", () => {
    assert.deepEqual(moveStat(lists, "CritChance", "offence", 0)?.offence, ["CritChance", "Speed"]);
    const moved = moveStat(lists, "Speed", "resources", 1);
    assert.deepEqual([moved?.offence, moved?.resources], [["CritChance"], ["Life", "Speed"]]);
  });

  test("refuses a move into a full column", () => {
    assert.equal(moveStat(lists, "Speed", "defences", 0), null);
    assert.deepEqual(moveStat(lists, "A", "defences", 5)?.defences, ["B", "C", "D", "E", "F", "A"]);
  });
});
