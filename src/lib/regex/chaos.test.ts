import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { compileChaos, emptyChaos, parseChaos, type ChaosData, type ChaosState } from "./chaos";
import { explainItemRegexTest } from "./compiler";
import chaosJson from "./data/poe2/chaos.json";

const data = chaosJson as ChaosData;
const fixtures = new URL("./fixtures/", import.meta.url);
const items = (name: string) =>
  readFileSync(new URL(name, fixtures), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim())
    .filter(Boolean);

const samples = items("chaos-poe2.txt");
const others = readdirSync(fixtures)
  .filter((f) => f.endsWith("-poe2.txt") && f !== "chaos-poe2.txt")
  .flatMap(items);
const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const state = (over: Partial<ChaosState>): ChaosState => ({ ...emptyChaos(), ...over });
const numberAfter = (label: string, text: string) => Number(new RegExp(`^${label}: (\\d+)$`, "m").exec(text)?.[1]);
const level = (text: string) => numberAfter("Area Level", text);
const trials = (text: string) => numberAfter("Number of Trials", text);
const fate = (text: string) => data.fates.find((f) => text.split("\n").some((l) => l.trim() === f.name))?.id;

describe("PoE2 Trial of Chaos", () => {
  test("the fixtures cover every trial count and Fate", () => {
    assert.ok(samples.length >= 15, `${samples.length} items`);
    for (const l of data.lengths) assert.ok(samples.some((t) => trials(t) === l.length), `no ${l.length} trials`);
    for (const f of data.fates) assert.ok(samples.some((t) => fate(t) === f.id), `no ${f.name}`);
  });

  test("trial counts start at the game's area levels", () => {
    for (const t of samples) {
      const expected = [...data.lengths].reverse().find((l) => level(t) >= l.minLevel)!.length;
      assert.equal(trials(t), expected, t);
    }
  });

  test("an area level span keeps the items inside it", () => {
    for (const span of [[48, null], [60, null], [75, null], [80, null], [60, 70], [null, 59], [70, 79]] as [number | null, number | null][]) {
      const q = compileChaos(data, state({ level: span })).query;
      for (const t of samples) assert.equal(matches(q, t), level(t) >= (span[0] ?? 1) && level(t) <= (span[1] ?? Infinity), `${q}:\n${t}`);
    }
  });

  test("a trial pick keeps those counts", () => {
    const all = data.lengths.map((l) => l.length);
    for (const pick of [[4], [7], [10], [4, 10], [7, 10]]) {
      const q = compileChaos(data, state({ trials: pick })).query;
      for (const t of samples) assert.equal(matches(q, t), pick.includes(trials(t)), `${q}:\n${t}`);
    }
    assert.equal(compileChaos(data, state({ trials: all })).query, "");
  });

  test("a Fate pick keeps the items that name it", () => {
    for (const f of data.fates) {
      const q = compileChaos(data, state({ fates: [f.id] })).query;
      for (const t of samples) assert.equal(matches(q, t), fate(t) === f.id, `${q}:\n${t}`);
    }
    const two = data.fates.slice(0, 2).map((f) => f.id);
    const q = compileChaos(data, state({ fates: two })).query;
    for (const t of samples) assert.equal(matches(q, t), two.includes(fate(t) ?? ""), `${q}:\n${t}`);
  });

  test("no filter matches items that are not Ultimatums", () => {
    assert.ok(others.length >= 100, `${others.length} other items`);
    for (const s of [state({ level: [1, null] }), state({ trials: [4] }), state({ trials: [10] }), state({ fates: data.fates.map((f) => f.id) })]) {
      const q = compileChaos(data, s).query;
      for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
    }
  });

  test("filters combine and extra text goes last", () => {
    const q = compileChaos(data, state({ level: [78, null], trials: [10], fates: ["cowardly"], custom: "corrupted" })).query;
    for (const t of samples) assert.equal(matches(q.replace(/ corrupted$/, ""), t), level(t) >= 78 && trials(t) === 10 && fate(t) === "cowardly");
    assert.ok(q.endsWith(" corrupted"));
    assert.equal(compileChaos(data, emptyChaos()).query, "");
    assert.equal(compileChaos(data, state({ custom: "x" })).query, "x");
  });

  test("saved state parses back and bad input falls back", () => {
    const s = state({ level: [70, 80], trials: [10], fates: ["deadly"], custom: "abc" });
    assert.deepEqual(parseChaos(JSON.parse(JSON.stringify(s))), s);
    assert.deepEqual(parseChaos({ level: ["x", -3], trials: [0, 2.5, "7"], fates: [1], custom: 5 }), emptyChaos());
    assert.deepEqual(parseChaos(null), emptyChaos());
  });
});
