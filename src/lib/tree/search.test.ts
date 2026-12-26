import assert from "node:assert/strict";
import { test } from "node:test";
import type { TNode } from "./model";
import { findNodes } from "./search";

const node = (o: Partial<TNode>) => ({ id: 1, name: "", stats: [], kind: "normal", recipe: null, masteryEffects: null, options: null, isVariant: false, ...o }) as unknown as TNode;
const surge = node({ id: 4321, name: "Building Surge", kind: "notable", stats: ["10% increased Fire Damage", "Gain up to 40% increased Attack Speed"], recipe: ["ClearOil", "AmberOil", "AmberOil"] });
const small = node({ id: 7, name: "Attack Speed", stats: ["Up to 3% increased Attack Speed"] });
const shock = node({ id: 9, name: "Shockwaves", stats: ["12% increased Area of Effect", "Regenerate 0,5 Life"] });
const finds = (q: string, n: TNode) => findNodes(q, [n])?.has(n.id) ?? false;
const ids = (q: string) => [...(findNodes(q, [surge, small, shock]) ?? [])].sort((a, b) => a - b);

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
  assert.deepEqual([finds("4321", surge), finds("#4321", surge), finds("id:4321", surge), finds("432", surge), finds("#432", surge)], [true, true, true, false, false]);
  assert.deepEqual([finds("#7", small), finds("id:7", small)], [true, true]);
  assert.ok(findNodes("angriff notable", [surge], () => ["Angriffstempo"])!.has(4321));
  assert.equal(findNodes("a", [surge]), null);
  assert.equal(findNodes('""', [surge]), null);
});

test("accent folding matches Latin text without breaking Japanese or Korean", () => {
  const ptNode = node({ id: 50, name: "Proteção da Fúria", stats: ["+10% de Precisão", "Regeneração do Coração"] });
  assert.ok(findNodes("protecao", [ptNode], () => [ptNode.name, ...ptNode.stats])!.has(50));
  assert.ok(findNodes("furia coracao", [ptNode], () => [ptNode.name, ...ptNode.stats])!.has(50));
  assert.ok(findNodes("precisao", [ptNode], () => [ptNode.name, ...ptNode.stats])!.has(50));
  assert.ok(findNodes('"protecao da furia"', [ptNode], () => [ptNode.name, ...ptNode.stats])!.has(50));

  const idAndText = node({ id: 50, name: "Bonus", stats: ["+50 to maximum Life"] });
  assert.equal(findNodes("#50", [idAndText, surge])!.size, 1);
  assert.equal(findNodes("id:50", [idAndText, surge])!.has(50), true);
  assert.equal(findNodes("#50", [node({ id: 99, stats: ["+50 to maximum Life"] })])!.size, 0);

  const jpGa = node({ id: 60, name: "が" });
  const jpKa = node({ id: 61, name: "か" });
  assert.deepEqual([...(findNodes("が", [jpGa, jpKa]) ?? [])], [60]);
  assert.deepEqual([...(findNodes("か", [jpGa, jpKa]) ?? [])], [61]);

  const ko = node({ id: 70, name: "한글 노드" });
  assert.deepEqual([...(findNodes("한글", [ko]) ?? [])], [70]);

  const ru = node({ id: 80, name: "Лёд" });
  assert.deepEqual([...(findNodes("лед", [ru]) ?? [])], [80]);

  const tr = node({ id: 85, name: "Işık" });
  assert.deepEqual([...(findNodes("isik", [tr]) ?? [])], [85]);

  // Quoted digits match text only, never node IDs.
  assert.equal(findNodes('"4321"', [surge])!.size, 0);
});

test("a comma means or", () => {
  assert.deepEqual(ids("area, fire"), [9, 4321]);
  assert.deepEqual(ids("attack notable, area"), [9, 4321]);
  assert.deepEqual(ids("area, s"), [9]);
  assert.deepEqual(ids("area,"), [9]);
  assert.deepEqual(ids("0,5"), [9]);
  assert.deepEqual(ids('"area, of"'), []);
});

test("a word found nowhere falls back to initials, typos and short forms", () => {
  assert.deepEqual(ids("aoe"), [9]);
  assert.deepEqual(ids("aera"), [9]);
  assert.deepEqual(ids("atack sped"), [7, 4321]);
  assert.deepEqual(ids("fire dmg"), [4321]);
  assert.deepEqual(ids("shok"), [9]);
  assert.deepEqual(ids("zzzz"), []);
});

test("a word found somewhere is never loosened", () => {
  assert.deepEqual(ids("surge"), [4321]);
  assert.deepEqual(ids('"atack"'), []);
});
