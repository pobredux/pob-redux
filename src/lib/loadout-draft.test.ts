import assert from "node:assert/strict";
import { test } from "node:test";
import type { LoadoutSet, LoadoutTable, LoadoutTree } from "./engine.svelte";
import { addSet, addTree, canDrop, changeCount, chooseSet, clashes, draftOf, draftOps, dropSet, dropTree, goneSets, liveSets, renameTree, restoreSet } from "./loadout-draft";

const set = (id: number, name: string, users = 1, wornBy: string | null = null): LoadoutSet => ({ id, title: name, name, size: 3, users, active: id === 1, wornBy });
const tree = (index: number, name: string, items: number | null, skills = 1): LoadoutTree => ({
  index, title: name, name, version: null, className: "Witch", ascendancy: null, points: 10, active: index === 1, items, skills, config: 1,
});
const table = (): LoadoutTable => ({
  trees: [tree(1, "Map", 1), tree(2, "Boss", 2)],
  items: [set(1, "Map"), set(2, "Boss"), set(3, "Spare", 0)],
  skills: [set(1, "Default", 2)],
  config: [set(1, "Default", 2)],
});

test("sharing a set links it and leaves the old one unused", () => {
  const d = draftOf(table());
  chooseSet(d, d.trees[1], "items", "use:1");
  assert.deepEqual(draftOps(d), [{ op: "link", tree: 2, kind: "items", set: 1 }]);
  assert.equal(canDrop(d, "items", d.sets.items[1]), true);
  chooseSet(d, d.trees[1], "items", "use:2");
  assert.deepEqual(draftOps(d), []);
});

test("a copy made in a cell disappears when the loadout goes back to its own set", () => {
  const d = draftOf(table());
  chooseSet(d, d.trees[1], "skills", "copy:1");
  assert.deepEqual(draftOps(d), [
    { op: "add", kind: "skills", key: "new1", name: "Boss", from: 1 },
    { op: "link", tree: 2, kind: "skills", set: "new1" },
  ]);
  assert.equal(changeCount(d), 1);
  chooseSet(d, d.trees[1], "skills", "use:1");
  assert.deepEqual(draftOps(d), []);
});

test("deleting a loadout takes only the sets no other loadout uses", () => {
  const d = draftOf(table());
  dropTree(d, d.trees[1]);
  assert.deepEqual(goneSets(d, "items"), new Map([["2", "Boss"]]));
  assert.deepEqual(draftOps(d), [
    { op: "drop", kind: "tree", tree: 2 },
    { op: "drop", kind: "items", set: 2 },
  ]);
  assert.equal(changeCount(d), 1);
  restoreSet(d.sets.items[1]);
  assert.deepEqual(draftOps(d), [{ op: "drop", kind: "tree", tree: 2 }]);
});

test("a set a minion wears stays when its loadout is deleted", () => {
  const t = table();
  t.items[1].wornBy = "Animate Guardian";
  const d = draftOf(t);
  dropTree(d, d.trees[1]);
  assert.equal(goneSets(d, "items").size, 0);
});

test("renaming a loadout renames the sets that carry its name", () => {
  const d = draftOf(table());
  renameTree(d, d.trees[1], "Pinnacle");
  assert.deepEqual(draftOps(d), [
    { op: "rename", tree: 2, name: "Pinnacle", only: true },
    { op: "renameSet", kind: "items", set: 2, name: "Pinnacle" },
  ]);
  assert.equal(changeCount(d), 1);
  renameTree(d, d.trees[1], "Map");
  assert.deepEqual([...clashes(d)], ["Map"]);
});

test("copying a copy still copies the original", () => {
  const d = draftOf(table());
  const a = addTree(d, "Boss (Copy)", d.trees[1]);
  const b = addTree(d, "Third", a);
  dropTree(d, a);
  assert.equal(b.from, "2");
  assert.deepEqual(draftOps(d), [
    { op: "add", kind: "items", key: "new5", name: "Third", from: 2 },
    { op: "add", kind: "skills", key: "new6", name: "Third", from: 1 },
    { op: "add", kind: "config", key: "new7", name: "Third", from: 1 },
    { op: "copy", tree: 2, name: "Third", items: { set: "new5" }, skills: { set: "new6" }, config: { set: "new7" } },
  ]);
});

test("the last set of a kind cannot be deleted", () => {
  const t = table();
  for (const x of t.trees) x.items = null;
  const d = draftOf(t);
  for (const s of [...d.sets.items]) dropSet(d, "items", s);
  assert.equal(liveSets(d, "items").length, 1);
});

test("a new set nobody uses is created and can be removed again", () => {
  const d = draftOf(table());
  const s = addSet(d, "items", "Spare");
  assert.equal(s.name, "Spare 2");
  assert.deepEqual(draftOps(d), [{ op: "add", kind: "items", key: s.key, name: "Spare 2" }]);
  dropSet(d, "items", s);
  assert.deepEqual(draftOps(d), []);
});
