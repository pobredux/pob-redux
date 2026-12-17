import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { modBody, type AffixData, type AffixMod } from "./affix";
import { explainItemRegexTest } from "./compiler";
import { compileGems, emptyGems, type GemsData, type GemsState } from "./gems";
import { compileMaps, emptyMaps, type MapsData } from "./maps";
import { compilePicks, emptyPicks, type PickData, type PickState } from "./picks";
import { term } from "./search";
import { compileVendor, emptyVendor, statBody, type VendorData, type VendorState } from "./vendor";

const FIXTURES = new URL("./fixtures/", import.meta.url);
const read = (lang: string, file: string) =>
  readFileSync(new URL(`${lang}/${file}`, FIXTURES), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim())
    .filter(Boolean);
const has = (lang: string, file: string) => existsSync(new URL(`${lang}/${file}`, FIXTURES));
const load = <T,>(game: string, lang: string, page: string) => JSON.parse(readFileSync(new URL(`./data/${game}/${lang}/${page}.json`, import.meta.url), "utf8")) as T;
const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const lines = (text: string) => text.split("\n").map((l) => l.trim());
const shape = (line: string) => line.replace(/[+-]?\((-?\d+(?:\.\d+)?)--?(\d+(?:\.\d+)?)\)|[+-]?\d+(?:\.\d+)?/g, "#").toLowerCase();
const nameOf = (text: string) => {
  const head = text.split("\n--------\n")[0].split("\n");
  return head[head.length - 1].trim();
};
const signed = (line: string) => line.replace(/\d+(?:\.\d+)?/g, "#").toLowerCase();
const field = (line: string) => line.replace(/^[^:：]+[:：]\s*/, "").trim();

const LANGS = readdirSync(FIXTURES, { withFileTypes: true })
  .filter((d) => d.isDirectory())
  .map((d) => d.name);

const PICK_PAGES = ["cards", "beasts", "tattoos", "runegrafts"];

for (const lang of LANGS) {
  const poe1 = readdirSync(new URL(`${lang}/`, FIXTURES)).filter((f) => f.endsWith("-poe1.txt"));
  const othersThan = (file: string) => poe1.filter((f) => f !== file).flatMap((f) => read(lang, f));

  for (const page of PICK_PAGES.filter((p) => has(lang, `${p}-poe1.txt`))) {
    const file = `${page}-poe1.txt`;
    describe(`${lang} PoE1 ${page}`, () => {
      const data = load<PickData>("poe1", lang, page);
      const own = read(lang, file);
      const state = (over: Partial<PickState>): PickState => ({ ...emptyPicks(), ...over });

      test("the data names every item in the fixtures", () => {
        for (const t of own) assert.ok(data.items.some((x) => x.name === nameOf(t)), `unknown: ${nameOf(t)}`);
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
        const others = othersThan(file);
        for (let i = 0; i < data.items.length; i += 25) {
          const q = compilePicks(data, state({ picks: data.items.slice(i, i + 25).map((x) => x.id) })).query;
          for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
        }
      });
    });
  }

  if (has(lang, "gems-poe1.txt")) {
    describe(`${lang} PoE1 gems`, () => {
      const data = load<GemsData>("poe1", lang, "gems");
      const own = read(lang, "gems-poe1.txt");
      const state = (over: Partial<GemsState>): GemsState => ({ ...emptyGems(), ...over });
      const carries = (text: string, name: string) => lines(text).some((l) => l.toLowerCase() === name.toLowerCase());

      test("a gem pick finds the items that carry that name line and no others", () => {
        for (const t of own) assert.ok(data.gems.some((g) => carries(t, g.name)), `unknown gem:\n${t}`);
        for (const g of data.gems) {
          const q = compileGems(data, state({ gems: [g.id] })).query;
          for (const t of own) assert.equal(matches(q, t), carries(t, g.name), `${g.name} ${q}:\n${t}`);
        }
      });

      test("no gem filter finds items that are not gems", () => {
        const others = othersThan("gems-poe1.txt");
        const queries = [state({ gems: data.gems.slice(0, 40).map((g) => g.id) }), state({ level: [1, null] }), state({ quality: [1, null] }), state({ max: true })].map((s) => compileGems(data, s).query);
        for (const q of queries) for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
      });
    });
  }

  if (has(lang, "maps-poe1.txt")) {
    describe(`${lang} PoE1 maps`, () => {
      const data = load<MapsData>("poe1", lang, "maps");
      const own = read(lang, "maps-poe1.txt");
      const rolls = (mod: { text: string[] }, ls: string[]) => mod.text.every((t) => ls.includes(shape(t)));

      test("a mod's fragment finds only items whose lines it rolls", () => {
        let found = 0;
        for (const text of own) {
          const ls = lines(text).map(shape);
          for (const m of data.mods) {
            const owned = new Set([m.id, ...(m.shares ?? [])]);
            const rolled = data.mods.some((o) => owned.has(o.id) && rolls(o, ls));
            if (rolled) found++;
            if (rolled) assert.ok(matches(term(m.frag), text), `${m.id} (${m.frag}) misses:\n${text}`);
            else if (!data.mods.some((o) => rolls(o, ls) && o.text.some((t) => m.text.includes(t)))) assert.ok(!matches(term(m.frag), text), `${m.id} (${m.frag}) hits:\n${text}`);
          }
        }
        assert.ok(found >= own.length, `only ${found} mods found`);
      });

      test("a tier span finds the maps of that tier", () => {
        for (const text of own) {
          const tier = Number(/(\d+)\D*[)）]$/.exec(nameOf(text))?.[1]);
          if (!tier) continue;
          const q = (lo: number, hi: number) => compileMaps(data, { ...emptyMaps(), tier: [lo, hi] }).query;
          assert.ok(matches(q(tier, tier), text), `${q(tier, tier)}:\n${text}`);
          assert.ok(!matches(q(tier === 16 ? 1 : tier + 1, tier === 16 ? 15 : 16), text), `not tier ${tier}:\n${text}`);
        }
      });
    });
  }

  if (has(lang, "vendor-poe1.txt")) {
    describe(`${lang} PoE1 vendor`, () => {
      const data = load<VendorData>("poe1", lang, "vendor");
      const own = read(lang, "vendor-poe1.txt");
      const stats = data.stats.flat();
      const value = (text: string, stat: string) =>
        lines(text)
          .filter((l) => signed(l) === stat.toLowerCase())
          .map((l) => Number(/\d+/.exec(l)![0]));
      const state = (over: Partial<VendorState>): VendorState => ({ ...emptyVendor(), ...over });

      test("every stat fragment finds exactly the items that have the stat", () => {
        for (const s of stats) for (const text of own) assert.equal(matches(term(s.frag), text), value(text, s.text).length > 0, `${s.id} (${s.frag}):\n${text}`);
      });

      test("a minimum keeps the items that reach it", () => {
        for (const s of stats.filter((x) => x.min)) {
          for (const text of own) {
            const best = Math.max(...value(text, s.text));
            if (!Number.isFinite(best)) continue;
            assert.ok(matches(term(statBody(s, best)), text), `${s.id} >= ${best} misses:\n${text}`);
            assert.ok(!matches(term(statBody(s, best + 1)), text), `${s.id} >= ${best + 1} hits:\n${text}`);
          }
        }
      });

      test("class picks find only items of those classes", () => {
        for (const c of data.classes) {
          const q = compileVendor(data, state({ classes: [c.id] })).query;
          for (const text of own) assert.equal(matches(q, text), field(text.split("\n")[0]) === c.name, `${c.name} (${q}):\n${text}`);
        }
      });
    });
  }

  const modsOnly = (file: string) => (has(lang, file) ? read(lang, file) : []);

  for (const [page, file] of [["waystones", "waystones-poe2.mods.txt"]] as const) {
    if (!has(lang, file)) continue;
    describe(`${lang} PoE2 ${page} mod lines`, () => {
      const data = load<MapsData>("poe2", lang, page);
      const rolls = (mod: { text: string[] }, ls: string[]) => mod.text.every((t) => ls.includes(shape(t)));
      test("a mod's fragment finds the item lines that roll it", () => {
        for (const text of modsOnly(file)) {
          const ls = lines(text).map(shape);
          for (const m of data.mods) {
            const owned = new Set([m.id, ...(m.shares ?? [])]);
            if (data.mods.some((o) => owned.has(o.id) && rolls(o, ls))) assert.ok(matches(term(m.frag), text), `${m.id} (${m.frag}) misses:\n${text}`);
            else if (!data.mods.some((o) => rolls(o, ls) && o.text.some((t) => m.text.includes(t)))) assert.ok(!matches(term(m.frag), text), `${m.id} (${m.frag}) hits:\n${text}`);
          }
        }
      });
    });
  }

  for (const page of ["tablets", "relics"] as const) {
    const file = `${page}-poe2.mods.txt`;
    if (!has(lang, file)) continue;
    describe(`${lang} PoE2 ${page} mod lines`, () => {
      const data = load<AffixData>("poe2", lang, page);
      const owns = (text: string, mod: AffixMod) => {
        const own = new Set(lines(text).map(shape));
        return mod.text.every((l) => own.has(shape(l))) || (mod.alt ?? []).some((l) => own.has(shape(l)));
      };
      test("every mod fragment finds exactly the items that have the mod", () => {
        for (const mod of data.mods) for (const text of modsOnly(file)) assert.equal(matches(term(mod.frag), text), owns(text, mod), `${mod.id} (${mod.frag}):\n${text}`);
      });
      test("a minimum keeps the items that reach it", () => {
        for (const mod of data.mods.filter((x) => x.min)) {
          for (const text of modsOnly(file)) {
            const values = lines(text).filter((l) => shape(l) === shape(mod.text[0])).map((l) => Number(/\d+/.exec(l)![0]));
            const best = Math.max(...values);
            if (!Number.isFinite(best)) continue;
            assert.ok(matches(term(modBody(mod, best)), text), `${mod.id} >= ${best} misses:\n${text}`);
            assert.ok(!matches(term(modBody(mod, best + 1)), text), `${mod.id} >= ${best + 1} hits:\n${text}`);
          }
        }
      });
    });
  }

  if (has(lang, "vendor-poe2.mods.txt")) {
    describe(`${lang} PoE2 vendor mod lines`, () => {
      const data = load<VendorData>("poe2", lang, "vendor");
      test("every stat fragment finds exactly the items that have the stat", () => {
        for (const s of data.stats.flat())
          for (const text of modsOnly("vendor-poe2.mods.txt")) {
            const owns = lines(text).some((l) => signed(l) === s.text.toLowerCase());
            assert.equal(matches(term(s.frag), text), owns, `${s.id} (${s.frag}):\n${text}`);
          }
      });
    });
  }
}
