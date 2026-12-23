import assert from "node:assert/strict";
import { test } from "node:test";
import type { TNode } from "./model";
import { nodeSearch } from "./search";

const node = (o: Partial<TNode>) => ({ id: 1, name: "", stats: [], kind: "normal", recipe: null, masteryEffects: null, options: null, isVariant: false, ...o }) as unknown as TNode;
const surge = node({ id: 4321, name: "Building Surge", kind: "notable", stats: ["10% increased Fire Damage", "Gain up to 40% increased Attack Speed"], recipe: ["ClearOil", "AmberOil", "AmberOil"] });
const small = node({ id: 7, name: "Attack Speed", stats: ["Up to 3% increased Attack Speed"] });
const finds = (q: string, n: TNode) => nodeSearch(q)?.(n) ?? false;

test("a quoted phrase and a node type narrow each other", () => {
  assert.deepEqual([finds('"up to" notable', surge), finds('"up to" notable', small)], [true, false]);
  assert.deepEqual([finds('"up to"', surge), finds('"up to"', small)], [true, true]);
  assert.equal(finds('"to up"', surge), false);
});

test("words match in any order and on different lines", () => {
  assert.ok(finds("speed fire", surge));
  assert.equal(finds("speed cold", surge), false);
});

test("an open quote already searches for its phrase", () => {
  assert.ok(finds('notable "up to', surge));
});

test("PoB's patterns work", () => {
  assert.ok(finds("(cold.damage|fire.damage)", surge));
  assert.ok(finds("cold|fire", surge));
  assert.ok(finds('"%d+%% increased fire"', surge));
  assert.ok(finds("increased.-speed", surge));
  assert.equal(finds("(cold|chaos).damage", surge), false);
});

test("symbols that are no valid pattern match as typed", () => {
  assert.ok(finds("10%", surge));
  assert.ok(finds("+50", node({ stats: ["+50 to maximum Life"] })));
  assert.ok(finds("(4", node({ stats: ["(4-5) to Strength"] })));
  assert.ok(finds("non-keystone", node({ stats: ["Non-Keystone Passive"] })));
});

test("oils, ids and other languages", () => {
  assert.deepEqual([finds("oil: amber clear", surge), finds("oil:gold", surge), finds("oil: amber", small)], [true, false, false]);
  assert.deepEqual([finds("4321", surge), finds("432", surge)], [true, false]);
  assert.ok(nodeSearch("angriff notable")!(surge, ["Angriffstempo"]));
  assert.equal(nodeSearch("a"), null);
  assert.equal(nodeSearch('""'), null);
});
