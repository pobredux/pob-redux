import assert from "node:assert/strict";
import { test } from "node:test";
import { moved } from "./gem-order";

test("moves one entry and keeps the others in order", () => {
  const list = ["a", "b", "c", "d"];
  assert.deepEqual(moved(list, 0, 2), ["b", "c", "a", "d"]);
  assert.deepEqual(moved(list, 3, 0), ["d", "a", "b", "c"]);
  assert.deepEqual(list, ["a", "b", "c", "d"]);
});
