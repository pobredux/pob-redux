import assert from "node:assert/strict";
import { test } from "node:test";
import { setName, setNames } from "./set-names";

test("names drop colour codes and link tags", () => {
  assert.equal(setName("^xFF0000Boss {1,2}"), "Boss");
  assert.equal(setName("{3} Map gear"), "Map gear");
  assert.equal(setName("Bossing {uber boss}"), "Bossing {uber boss}");
  assert.equal(setName(null), "Default");
});

test("two sets with one name keep their tags", () => {
  assert.deepEqual(setNames(["Gear {1}", "Gear {2}", "Boss {3}", "Plain"]), ["Gear {1}", "Gear {2}", "Boss", "Plain"]);
});
