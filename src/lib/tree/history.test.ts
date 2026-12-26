import assert from "node:assert/strict";
import { test } from "node:test";
import { captureSidebarStats, diffTreeChange, formatStatDelta, pushTreeHistory, type TreeSnapshot } from "./history";

const snap = (key: string, alloc: number[], ws: Record<number, number> = {}, stats: Record<string, number> = {}): TreeSnapshot => ({
  key,
  allocated: new Set(alloc),
  weaponSets: new Map(Object.entries(ws).map(([k, v]) => [Number(k), v])),
  stats: new Map(Object.entries(stats)),
});

const kinds: Record<number, string> = { 1: "normal", 2: "normal", 3: "notable", 4: "keystone" };
const kindOf = (id: number) => kinds[id];

test("first snapshot or different build/spec resets without recording an entry", () => {
  assert.deepEqual(diffTreeChange(null, snap("a|1", [1]), 1, kindOf, 10), { reset: true, entry: null });
  assert.deepEqual(diffTreeChange(snap("a|1", [1]), snap("b|1", [1, 2]), 2, kindOf, 10), { reset: true, entry: null });
  assert.deepEqual(diffTreeChange(snap("a|1", [1]), snap("a|2", [1, 2]), 3, kindOf, 10), { reset: true, entry: null });
});

test("detects single and multi-node allocations and picks notable/keystone as primary", () => {
  const res = diffTreeChange(
    snap("a|1", [1], {}, { TotalDPS: 1000, Life: 1000 }),
    snap("a|1", [1, 2, 3], { 2: 1, 3: 1 }, { TotalDPS: 1420, Life: 1035 }),
    1,
    kindOf,
    100,
  );
  assert.equal(res.reset, false);
  assert.deepEqual(res.entry, {
    seq: 1,
    nodeId: 3,
    nodes: [2, 3],
    kind: "alloc",
    weaponSet: 1,
    prevWeaponSet: null,
    deltas: [
      { key: "TotalDPS", label: "DPS", delta: 420, suffix: "" },
      { key: "Life", label: "Life", delta: 35, suffix: "" },
    ],
    at: 100,
  });

  const ks = diffTreeChange(snap("a|1", [1]), snap("a|1", [1, 3, 4]), 2, kindOf, 200);
  assert.equal(ks.entry?.nodeId, 4);
  assert.equal(ks.entry?.weaponSet, 0);
});

test("detects deallocations and preserves previous weapon set", () => {
  const res = diffTreeChange(snap("a|1", [1, 2, 3], { 3: 2 }), snap("a|1", [1]), 2, kindOf, 300);
  assert.deepEqual(res.entry, { seq: 2, nodeId: 3, nodes: [2, 3], kind: "dealloc", weaponSet: 2, prevWeaponSet: null, deltas: [], at: 300 });
});

test("detects weapon set moves on already-allocated nodes", () => {
  const res = diffTreeChange(snap("a|1", [1, 3], { 3: 1 }), snap("a|1", [1, 3], { 3: 2 }), 3, kindOf, 400);
  assert.deepEqual(res.entry, { seq: 3, nodeId: 3, nodes: [3], kind: "move", weaponSet: 2, prevWeaponSet: 1, deltas: [], at: 400 });
});

test("parses sidebar stats and formats compact deltas", () => {
  const stats = captureSidebarStats([
    { stat: "TotalDPS", rhs: "^x70FF7012,345.6" },
    { stat: "FireResist", rhs: "75% (+10%)" },
    { stat: "Life", rhs: "100", actor: "minion" },
    { stat: "Life", rhs: "2,100" },
  ]);
  assert.equal(stats.get("TotalDPS"), 12345.6);
  assert.equal(stats.get("FireResist"), 75);
  assert.equal(stats.get("Life"), 2100);
  assert.equal(formatStatDelta({ key: "TotalDPS", label: "DPS", delta: 12500, suffix: "" }), "+12.5k DPS");
  assert.equal(formatStatDelta({ key: "Life", label: "Life", delta: -45, suffix: "" }), "−45 Life");
  assert.equal(formatStatDelta({ key: "FireResist", label: "Fire", delta: 12, suffix: "%" }), "+12% Fire");
});

test("no-op updates return null and pushTreeHistory caps length newest-first", () => {
  assert.deepEqual(diffTreeChange(snap("a|1", [1, 2]), snap("a|1", [1, 2]), 4, kindOf, 500), { reset: false, entry: null });
  let list = [] as ReturnType<typeof pushTreeHistory>;
  for (let i = 1; i <= 5; i++) {
    list = pushTreeHistory(list, { seq: i, nodeId: i, nodes: [i], kind: "alloc", weaponSet: 0, prevWeaponSet: null, deltas: [], at: i }, 3);
  }
  assert.deepEqual(list.map((e) => e.seq), [5, 4, 3]);
});
