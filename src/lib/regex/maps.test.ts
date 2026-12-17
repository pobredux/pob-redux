import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { explainItemRegexTest } from "./compiler";
import { compileMaps, emptyMaps, parseMaps, type MapsData } from "./maps";
import { term } from "./search";
import poe1 from "./data/poe1/maps.json";
import poe2 from "./data/poe2/waystones.json";

const items = (name: string) =>
  readFileSync(new URL(`./fixtures/${name}`, import.meta.url), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim());

const shape = (line: string) => line.replace(/[+-]?\((\d+(?:\.\d+)?)-(\d+(?:\.\d+)?)\)|[+-]?\d+(?:\.\d+)?/g, "#").toLowerCase();

const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;

const rolls = (mod: { text: string[] }, lines: string[]) => mod.text.every((t) => lines.includes(shape(t)));

describe("search terms", () => {
  test("quotes only terms with spaces", () => {
    assert.equal(term("ops"), "ops");
    assert.equal(term("ops", true), "!ops");
    assert.equal(term("r li|f cu", true), '"!r li|f cu"');
  });

  test("edge spaces become \\s", () => {
    assert.equal(term(" stu|f a "), '"\\sstu|f a\\s"');
  });
});

for (const [name, data, fixture] of [
  ["PoE1 maps", poe1 as MapsData, ["maps-poe1.txt", "valdo-poe1.txt"]],
  ["PoE2 waystones", poe2 as MapsData, ["waystones-poe2.txt"]],
] as const) {
  describe(name, () => {
    const samples = fixture.flatMap(items);

    test("every mod has a fragment that fits on one line", () => {
      for (const m of data.mods) {
        assert.ok(m.frag.length > 0 && !m.frag.includes("\n"), m.id);
        assert.ok(!m.clash, `${m.id} has no unique fragment`);
      }
    });

    test("a mod's fragment finds only items whose lines it rolls", () => {
      for (const text of samples) {
        const lines = text.split("\n").map(shape);
        for (const m of data.mods) {
          const owned = new Set([m.id, ...(m.shares ?? [])]);
          const rolled = data.mods.some((o) => owned.has(o.id) && rolls(o, lines));
          if (rolled) assert.ok(matches(term(m.frag), text), `${m.id} (${m.frag}) misses:\n${text}`);
          else if (!data.mods.some((o) => rolls(o, lines) && o.text.some((t) => m.text.includes(t)))) assert.ok(!matches(term(m.frag), text), `${m.id} (${m.frag}) hits:\n${text}`);
        }
      }
    });

    test("avoiding a mod hides the items that have it", () => {
      for (const text of samples) {
        const lines = text.split("\n").map(shape);
        const present = data.mods.filter((m) => rolls(m, lines));
        if (!present.length) continue;
        const s = { ...emptyMaps(), avoid: [present[0].id] };
        assert.equal(matches(compileMaps(data, s).query, text), false, text);
      }
    });

    test("minimums read the property lines", () => {
      const text = samples[0];
      const prop = data.props.find((p) => new RegExp(`^${p.label}: \\+(\\d+)%`, "m").test(text))!;
      const value = Number(new RegExp(`^${prop.label}: \\+(\\d+)%`, "m").exec(text)![1]);
      assert.equal(matches(compileMaps(data, { ...emptyMaps(), mins: { [prop.id]: value } }).query, text), true);
      assert.equal(matches(compileMaps(data, { ...emptyMaps(), mins: { [prop.id]: value + 1 } }).query, text), false);
    });

    test("rarity, tier and corruption filters", () => {
      const text = samples.find((t) => /\(Tier \d+\)/.test(t))!;
      const tier = Number(/\(Tier (\d+)\)/.exec(text)![1]);
      const corrupted = /^Corrupted$/m.test(text);
      const q = (patch: Partial<ReturnType<typeof emptyMaps>>) => compileMaps(data, { ...emptyMaps(), ...patch }).query;
      assert.equal(matches(q({ tier: [tier, tier] }), text), true);
      assert.equal(matches(q({ tier: [tier === 16 ? 1 : tier + 1, tier === 16 ? 15 : 16] }), text), false);
      assert.equal(matches(q({ rarity: ["rare"] }), text), true);
      assert.equal(matches(q({ rarity: ["normal", "magic"] }), text), false);
      assert.equal(matches(q({ corrupted: corrupted ? "yes" : "no" }), text), true);
      assert.equal(matches(q({ corrupted: corrupted ? "no" : "yes" }), text), false);
    });

    test("saved state survives a round trip", () => {
      const s = { ...emptyMaps(), avoid: [data.mods[0].id], want: [data.mods[1].id], mins: { [data.props[0].id]: 40 }, tier: [10, null] as [number, null] };
      assert.deepEqual(parseMaps(JSON.parse(JSON.stringify(s))), s);
    });
  });
}
