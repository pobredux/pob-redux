import assert from "node:assert/strict";
import { test } from "node:test";
import { levelAfter, levelBefore, pathAfter, pathAt } from "./path";

const step = (id: number, level: number, o: { set?: number; remove?: boolean } = {}) => ({ id, level, set: o.set ?? 0, remove: o.remove ?? false, ascendancy: id === 90 });
const path = { base: [1], lastLevel: 24, steps: [step(90, 22), step(2, 2), step(3, 3, { set: 1 }), step(4, 24), step(3, 24, { remove: true })] };

test("the tree at a level holds what was taken by then, ascendancy included", () => {
  assert.deepEqual([...pathAt(path, 1).alloc], [1]);
  assert.deepEqual([...pathAt(path, 3).alloc], [1, 2, 3]);
  assert.equal(pathAt(path, 3).sets.get(3), 1);
  assert.ok(pathAt(path, 22).alloc.has(90));
});

test("the next level lists its refunds and new passives", () => {
  const at = pathAt(path, 22);
  assert.equal(at.nextLevel, 24);
  assert.deepEqual(at.next.map((s) => [s.id, s.remove]), [[3, true], [4, false]]);
  assert.deepEqual([...at.goal!], [1, 90, 2, 4]);
});

test("the end of the path has nothing next", () => {
  const at = pathAt(path, 24);
  assert.deepEqual([at.next.length, at.nextLevel, at.goal, at.sets.size], [0, null, null, 0]);
  assert.deepEqual([levelBefore(path, 24), levelBefore(path, 2)], [22, 1]);
});

test("ordering counts steps and aims at the finished tree", () => {
  const at = pathAfter(path, 2);
  assert.deepEqual([...at.alloc], [1, 90, 2]);
  assert.deepEqual([...at.goal!], [1, 90, 2, 4]);
  assert.deepEqual([levelAfter(path, 1), levelAfter(path, 2)], [1, 2]);
  assert.equal(pathAfter(path, 5).goal, null);
});
