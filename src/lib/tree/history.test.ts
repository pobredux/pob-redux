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
const seq = () => {
  let n = 0;
  return () => ++n;
};

test("first snapshot or different build/spec resets without recording entries", () => {
  assert.deepEqual(diffTreeChange(null, snap("1|1|v", [1]), seq(), kindOf, 10), { reset: true, entries: [] });
  assert.deepEqual(diffTreeChange(snap("1|1|v", [1]), snap("2|1|v", [1, 2]), seq(), kindOf, 10), { reset: true, entries: [] });
  assert.deepEqual(diffTreeChange(snap("1|1|v", [1]), snap("1|2|v", [1, 2]), seq(), kindOf, 10), { reset: true, entries: [] });
});

test("detects single and multi-node allocations and picks notable/keystone as primary", () => {
  const res = diffTreeChange(
    snap("1|1|v", [1], {}, { TotalDPS: 1000, Life: 1000 }),
    snap("1|1|v", [1, 2, 3], { 2: 1, 3: 1 }, { TotalDPS: 1420, Life: 1035 }),
    seq(),
    kindOf,
    100,
  );
  assert.equal(res.reset, false);
  assert.deepEqual(res.entries, [
    {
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
    },
  ]);

  const ks = diffTreeChange(snap("1|1|v", [1]), snap("1|1|v", [1, 3, 4]), seq(), kindOf, 200);
  assert.equal(ks.entries[0]?.nodeId, 4);
  assert.equal(ks.entries[0]?.weaponSet, 0);
});

test("records both removals and additions when a tree swap changes both", () => {
  const res = diffTreeChange(
    snap("1|1|v", [1, 2], {}, { Life: 1000 }),
    snap("1|1|v", [1, 3], {}, { Life: 1080 }),
    seq(),
    kindOf,
    300,
  );
  assert.equal(res.reset, false);
  assert.equal(res.entries.length, 2);
  assert.equal(res.entries[0]?.kind, "dealloc");
  assert.deepEqual(res.entries[0]?.nodes, [2]);
  assert.deepEqual(res.entries[0]?.deltas, []);
  assert.equal(res.entries[1]?.kind, "alloc");
  assert.deepEqual(res.entries[1]?.nodes, [3]);
  assert.deepEqual(res.entries[1]?.deltas, [{ key: "Life", label: "Life", delta: 80, suffix: "" }]);
});

test("detects deallocations and preserves previous weapon set", () => {
  const res = diffTreeChange(snap("1|1|v", [1, 2, 3], { 2: 2, 3: 2 }), snap("1|1|v", [1]), seq(), kindOf, 50);
  assert.equal(res.entries[0]?.kind, "dealloc");
  assert.equal(res.entries[0]?.nodeId, 3);
  assert.equal(res.entries[0]?.weaponSet, 2);
});

test("detects weapon set moves on already-allocated nodes", () => {
  const res = diffTreeChange(snap("1|1|v", [1, 2], { 2: 1 }), snap("1|1|v", [1, 2], { 2: 2 }), seq(), kindOf, 75);
  assert.equal(res.entries[0]?.kind, "move");
  assert.equal(res.entries[0]?.nodeId, 2);
  assert.equal(res.entries[0]?.prevWeaponSet, 1);
  assert.equal(res.entries[0]?.weaponSet, 2);
});

test("captures raw numeric sidebar values independent of locale separators and formats deltas", () => {
  const before = captureSidebarStats([
    { stat: "TotalDPS", value: 12345.6 },
    { stat: "Life", value: 1500 },
    { stat: "Life", value: 9999, actor: "minion" },
    { stat: "FireResist", value: 72 },
    { stat: "Mana", value: Number.NaN },
  ]);
  const after = captureSidebarStats([
    { stat: "TotalDPS", value: 14345.6 },
    { stat: "Life", value: 1450 },
    { stat: "FireResist", value: 75 },
    { stat: "Mana", value: null },
  ]);
  assert.equal(before.get("TotalDPS"), 12345.6);
  assert.equal(before.get("Life"), 1500);
  assert.equal(before.has("Mana"), false);

  const res = diffTreeChange(
    { key: "1|1|v", allocated: new Set([1]), weaponSets: new Map(), stats: before },
    { key: "1|1|v", allocated: new Set([1, 2]), weaponSets: new Map(), stats: after },
    seq(),
    kindOf,
    100,
  );
  assert.deepEqual(res.entries[0]?.deltas.map((d) => formatStatDelta(d)), ["+2000 DPS", "−50 Life", "+3% Fire"]);
  assert.equal(formatStatDelta(res.entries[0]!.deltas[1], "Vida"), "−50 Vida");
  assert.equal(formatStatDelta({ key: "TotalDPS", label: "DPS", delta: 12500, suffix: "" }), "+12.5k DPS");
  assert.equal(formatStatDelta({ key: "TotalDPS", label: "DPS", delta: 2_300_000, suffix: "" }), "+2.3m DPS");
});

test("no-op updates return empty and pushTreeHistory caps length newest-first", () => {
  const noop = diffTreeChange(snap("1|1|v", [1, 2], { 2: 1 }), snap("1|1|v", [1, 2], { 2: 1 }), seq(), kindOf, 1);
  assert.deepEqual(noop, { reset: false, entries: [] });

  let list = [] as ReturnType<typeof pushTreeHistory>;
  for (let i = 1; i <= 5; i++) {
    list = pushTreeHistory(list, { seq: i, nodeId: i, nodes: [i], kind: "alloc", weaponSet: 0, prevWeaponSet: null, deltas: [], at: i }, 3);
  }
  assert.deepEqual(list.map((e) => e.seq), [5, 4, 3]);
});
