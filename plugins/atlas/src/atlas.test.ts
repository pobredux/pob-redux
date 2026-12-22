import assert from "node:assert/strict";
import { test } from "node:test";
import { Atlas } from "./planner.svelte";
import { codeGame, decodePlan, encodePlan } from "./share";
import { effectLines } from "./summary";
import type { AtlasFile, AtlasNode } from "./types";

const node = (id: number, links: number[], stats: string[] = [], extra: Partial<AtlasNode> = {}): AtlasNode => ({
  id,
  name: `N${id}`,
  stats,
  x: id * 10,
  y: 0,
  kind: "normal",
  icon: "i",
  group: 1,
  links,
  ...extra,
});

// 1 is the start; 2-3-4 is a chain, 5 hangs off 2, 6 off 4, and 7 links to both 3 and 6.
const atlasFile: AtlasFile = {
  game: "poe1",
  patch: "3.30",
  points: 150,
  bounds: [0, 0, 1, 1],
  sheets: {},
  sprites: {},
  tile: null,
  under: [],
  over: [],
  emblems: {},
  roots: [1],
  edges: [],
  nodes: [
    node(1, [2], [], { kind: "start" }),
    node(2, [1, 3, 5], ["2% increased Maps found"]),
    node(3, [2, 4, 7], ["3% increased Maps found"]),
    node(4, [3, 6], ["Tier 1-15 Maps have 5% chance to become 1 tier higher"]),
    node(5, [2], ["Tier 1-15 Maps have 5% chance to become 1 tier higher"]),
    node(6, [4, 7], [], { choices: [{ id: 60, stats: ["Choice A"] }, { id: 61, stats: ["Choice B"] }] }),
    node(7, [3, 6]),
  ],
};
const atlas = new Atlas(atlasFile);

test("a path runs from the tree outwards and stops at what is taken", () => {
  assert.deepEqual(atlas.path(4, new Set([1])), [2, 3, 4]);
  assert.deepEqual(atlas.path(4, new Set([1, 2, 3])), [4]);
  assert.deepEqual(atlas.path(1, new Set([1])), []);
});

test("ordering keeps each step linked to an earlier one and drops the unreachable", () => {
  assert.deepEqual(atlas.ordered([3, 2, 4]), [2, 3, 4]);
  assert.deepEqual(atlas.ordered([2, 6, 99]), [2]);
  assert.deepEqual(atlas.ordered([2, 3, 7, 6]), [2, 3, 7, 6]);
});

test("refunding a node keeps what another route still connects", () => {
  assert.deepEqual([...atlas.connected(new Set([2, 3, 7, 6]))].sort(), [2, 3, 6, 7]);
  assert.deepEqual([...atlas.connected(new Set([3, 7, 6]))], []);
});

test("optimising keeps every goal and finds the shorter route", () => {
  // 1 is the start; 2 links to 3 and 4; 3-5-6 and 4-6 both reach 6, the notable.
  const ring = new Atlas({
    ...atlasFile,
    nodes: [
      node(1, [2], [], { kind: "start" }),
      node(2, [1, 3, 4]),
      node(3, [2, 5]),
      node(5, [3, 6]),
      node(4, [2, 6]),
      node(6, [5, 4, 7], [], { kind: "notable" }),
      node(7, [6]),
    ],
  });
  assert.deepEqual(ring.shorter([2, 3, 5, 6, 7], [6, 7]), [2, 4, 6, 7]);
  assert.equal(ring.shorter([2, 4, 6, 7], [6, 7]), null);
  assert.equal(atlas.shorter([2, 3, 7, 6], [6]), null);
  assert.deepEqual(atlas.shorter([2, 3, 7, 6, 4], [6, 4]), [2, 3, 4, 6]);

  const steps = [2, 3, 5, 6, 7];
  assert.deepEqual(ring.goals(steps, new Set()), [6, 7]);
  assert.deepEqual(ring.goals(steps, new Set([3])), [3, 6, 7]);
  assert.equal(ring.shorter(steps, ring.goals(steps, new Set([3, 5]))), null);
  const kept = ring.shorter([...steps, 4], ring.goals([...steps, 4], new Set([5])));
  assert.ok(kept?.includes(5) && kept.length === 5);
});

test("effects add up single numbers and count other repeats", () => {
  assert.deepEqual(effectLines(atlas, [2, 3, 4, 5, 6], { 6: 61 }), [
    "5% increased Maps found",
    "Tier 1-15 Maps have 5% chance to become 1 tier higher (×2)",
    "Choice B",
  ]);
  assert.deepEqual(effectLines(atlas, [6], {}), []);
});

test("share codes round-trip and name their game", () => {
  const plan = { steps: [2, 3, 4], choices: { 6: 61 }, milestones: [{ at: 2, label: "Maps ✓" }], title: "Rush", notes: "Line one\nline two" };
  const code = encodePlan("poe2", "0.5.5.10", plan);
  assert.equal(codeGame(code), "poe2");
  assert.deepEqual(decodePlan(code), { game: "poe2", patch: "0.5.5.10", plan });
  assert.deepEqual(decodePlan(`https://example.com/atlas?code=${code}`), { game: "poe2", patch: "0.5.5.10", plan });
  assert.equal(decodePlan("A2" + code.slice(2, 10)), "bad");
  assert.equal(decodePlan("hello"), "bad");
  assert.equal(decodePlan("A2notacode"), "bad");
  assert.equal(decodePlan(code + "AAAA"), "bad");
  assert.equal(decodePlan("A1" + btoa("\x09")), "version");
});
