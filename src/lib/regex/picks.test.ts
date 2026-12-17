import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { explainItemRegexTest } from "./compiler";
import { compilePicks, emptyPicks, parsePicks, showPick, type PickData, type PickState } from "./picks";
import cardsJson from "./data/poe1/cards.json";
import beastsJson from "./data/poe1/beasts.json";
import tattoosJson from "./data/poe1/tattoos.json";
import runegraftsJson from "./data/poe1/runegrafts.json";

const fixtures = new URL("./fixtures/", import.meta.url);
const items = (name: string) =>
  readFileSync(new URL(name, fixtures), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim())
    .filter(Boolean);
const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const state = (over: Partial<PickState>): PickState => ({ ...emptyPicks(), ...over });
const nameOf = (text: string) => {
  const head = text.split("\n--------\n")[0].split("\n");
  return head[head.length - 1].trim();
};

const PAGES: [string, PickData, number][] = [
  ["cards", cardsJson as unknown as PickData, 400],
  ["beasts", beastsJson as unknown as PickData, 300],
  ["tattoos", tattoosJson as unknown as PickData, 80],
  ["runegrafts", runegraftsJson as unknown as PickData, 25],
];

for (const [page, data, floor] of PAGES) {
  const own = items(`${page}-poe1.txt`);
  const others = readdirSync(fixtures)
    .filter((f) => f.endsWith("-poe1.txt") && f !== `${page}-poe1.txt`)
    .flatMap(items);

  describe(`PoE1 ${page}`, () => {
    test("the data covers every item in the fixtures", () => {
      assert.ok(data.items.length >= floor, `${data.items.length} items`);
      assert.ok(own.length >= 10, `${own.length} fixtures`);
      for (const t of own) assert.ok(data.items.some((x) => x.name === nameOf(t)), `unknown ${page}: ${nameOf(t)}`);
      assert.equal(new Set(data.items.map((x) => x.id)).size, data.items.length, "ids are unique");
    });

    test("each pick finds the items with that name and no others", () => {
      for (const x of data.items) {
        const q = compilePicks(data, state({ picks: [x.id] })).query;
        for (const t of own) {
          if (x.also?.includes(nameOf(t))) continue;
          assert.equal(matches(q, t), nameOf(t) === x.name, `${x.name} ${q}:\n${t}`);
        }
      }
    });

    test("no pick finds items of another kind", () => {
      assert.ok(others.length >= 200, `${others.length} other items`);
      for (let i = 0; i < data.items.length; i += 25) {
        const q = compilePicks(data, state({ picks: data.items.slice(i, i + 25).map((x) => x.id) })).query;
        for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
      }
    });

    test("kind and facet filters narrow the list", () => {
      for (const x of data.items) {
        assert.ok(x.kinds.every((k) => data.kinds.includes(k)), `${x.name} kinds`);
        assert.ok(Object.keys(x.facets).every((f) => data.facets.includes(f)), `${x.name} facets`);
      }
      assert.equal(data.items.filter((x) => showPick(data, x, emptyPicks())).length, data.items.length);
      for (const k of data.kinds) {
        const n = data.items.filter((x) => showPick(data, x, state({ kinds: [k] }))).length;
        assert.ok(n > 0 && n < data.items.length, `${k}: ${n}`);
      }
      for (const f of data.facets) {
        const values = new Set(data.items.map((x) => x.facets[f]).filter(Boolean));
        assert.ok(values.size > 1, `${f}: ${values.size} values`);
        for (const v of values) assert.ok(data.labels[f]?.[v], `${f} ${v} has no label`);
        const v = [...values][0];
        assert.ok(data.items.filter((x) => showPick(data, x, state({ facets: { [f]: v } }))).every((x) => x.facets[f] === v));
        assert.equal(data.items.filter((x) => showPick(data, x, state({ facets: { [f]: "Gone Value" } }))).length, data.items.length);
      }
    });

    test("a long pick list splits into parts that each fit and together find every pick", () => {
      const all = state({ picks: data.items.map((x) => x.id), custom: "zz" });
      const first = compilePicks(data, all);
      assert.ok(first.parts > 1, `${first.parts} parts`);
      const seen = new Set<string>();
      for (let part = 0; part < first.parts; part++) {
        const c = compilePicks(data, { ...all, part });
        assert.equal(c.part, part);
        assert.ok(c.query.length <= 250, `part ${part}: ${c.query.length}`);
        assert.ok(c.query.endsWith(" zz"));
        for (const x of data.items) if (matches(c.query.slice(0, -3), x.name)) seen.add(x.id);
      }
      assert.equal(seen.size, data.items.length);
      assert.equal(compilePicks(data, { ...all, part: 999 }).part, first.parts - 1);
    });

    test("an empty page gives no query and extra text goes last", () => {
      assert.equal(compilePicks(data, emptyPicks()).query, "");
      assert.equal(compilePicks(data, state({ custom: "x" })).query, "x");
      assert.ok(compilePicks(data, state({ picks: [data.items[0].id], custom: "abc" })).query.endsWith(" abc"));
    });
  });
}

test("saved pick state parses back and bad input falls back", () => {
  const s = state({ picks: ["a", "b"], kinds: ["red"], facets: { group: "Felines" }, part: 2, custom: "z" });
  assert.deepEqual(parsePicks(JSON.parse(JSON.stringify(s))), s);
  assert.deepEqual(parsePicks({ picks: [1, "a"], kinds: "x", facets: ["no"], custom: 3 }), state({ picks: ["a"] }));
  assert.deepEqual(parsePicks({ facets: { group: 2, family: "" } }), emptyPicks());
  assert.deepEqual(parsePicks(undefined), emptyPicks());
});
