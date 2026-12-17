import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { explainItemRegexTest } from "./compiler";
import { compileHeist, emptyHeist, parseHeist, rogueJobs, type HeistData, type HeistState, type JobSpan } from "./heist";
import heistJson from "./data/poe1/heist.json";

const data = heistJson as unknown as HeistData;
const fixtures = new URL("./fixtures/", import.meta.url);
const items = (name: string) =>
  readFileSync(new URL(name, fixtures), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim())
    .filter(Boolean);

const samples = items("heist-poe1.txt");
const others = readdirSync(fixtures)
  .filter((f) => f.endsWith("-poe1.txt") && f !== "heist-poe1.txt")
  .flatMap(items);
const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const state = (over: Partial<HeistState>): HeistState => ({ ...emptyHeist(), ...over });
const lines = (text: string) => text.split("\n").map((l) => l.trim());
const typeOf = (text: string) => data.types.find((t) => lines(text).includes(`Item Class: ${t.name}`))?.id;
const levels = (text: string, job: string) => {
  const name = data.jobs.find((j) => j.id === job)!.name;
  return lines(text).flatMap((l) => {
    const m = l.match(/^Requires (.+) \(Level (\d)\)$/);
    return m && m[1] === name ? [Number(m[2])] : [];
  });
};
const value = (text: string) => {
  const m = text.match(/^Heist Target: .* \((.+)\)$/m);
  return data.values.find((v) => v.name === m?.[1])?.id;
};
const area = (text: string) => Number(text.match(/^Area Level: (\d+)$/m)?.[1]);
const inSpan = (text: string, job: string, lo: number, hi: number) => levels(text, job).some((n) => n >= lo && n <= hi);

describe("PoE1 Heist", () => {
  test("the fixtures cover both types, every job and every target value", () => {
    for (const t of data.types) assert.ok(samples.some((x) => typeOf(x) === t.id), `no ${t.name}`);
    for (const j of data.jobs) assert.ok(samples.some((x) => levels(x, j.id).length), `no ${j.name}`);
    for (const v of data.values) assert.ok(samples.some((x) => value(x) === v.id), `no ${v.name}`);
    assert.ok(samples.every((x) => typeOf(x)), "an item with an unknown class");
  });

  test("a job span keeps the items that need that job inside it", () => {
    for (const j of data.jobs)
      for (let lo = 1; lo <= data.maxJob; lo++)
        for (let hi = lo; hi <= data.maxJob; hi++) {
          const q = compileHeist(data, state({ jobs: { [j.id]: [lo, hi] } })).query;
          for (const t of samples) assert.equal(matches(q, t), inSpan(t, j.id, lo, hi), `${j.name} ${lo}-${hi} ${q}:\n${t}`);
        }
  });

  test("several jobs keep an item that fits any of them, and gear adds one level", () => {
    const jobs: Record<string, JobSpan> = { Lockpicking: [null, 2], Perception: [3, null], BruteForce: [2, 2] };
    const q = compileHeist(data, state({ jobs })).query;
    for (const t of samples) assert.equal(matches(q, t), inSpan(t, "Lockpicking", 1, 2) || inSpan(t, "Perception", 3, 5) || inSpan(t, "BruteForce", 2, 2), `${q}:\n${t}`);
    const plus = compileHeist(data, state({ jobs, bonus: true })).query;
    for (const t of samples) assert.equal(matches(plus, t), inSpan(t, "Lockpicking", 1, 3) || inSpan(t, "Perception", 3, 5) || inSpan(t, "BruteForce", 2, 3), `${plus}:\n${t}`);
  });

  test("rogue presets use known jobs inside the job levels", () => {
    assert.ok(data.rogues.length >= 9, `${data.rogues.length} rogues`);
    for (const r of data.rogues) {
      for (const [job, level] of Object.entries(r.jobs)) {
        assert.ok(data.jobs.some((j) => j.id === job), `${r.name}: ${job}`);
        assert.ok(level >= 1 && level <= data.maxJob, `${r.name}: ${level}`);
      }
      const q = compileHeist(data, state({ jobs: rogueJobs(r) })).query;
      for (const t of samples) assert.equal(matches(q, t), Object.entries(r.jobs).some(([job, level]) => inSpan(t, job, 1, level)), `${r.name} ${q}:\n${t}`);
    }
  });

  test("target values keep contracts with those values", () => {
    const picks = [...data.values.map((v) => [v.id]), [data.values[2].id, data.values[3].id]];
    for (const pick of picks) {
      const q = compileHeist(data, state({ values: pick })).query;
      for (const t of samples) assert.equal(matches(q, t), pick.includes(value(t) ?? ""), `${pick} ${q}:\n${t}`);
    }
  });

  test("jobs and values must both match unless either is enough", () => {
    const jobs: Record<string, JobSpan> = { TrapDisarmament: [null, 2] };
    const values = [data.values[0].id];
    const both = compileHeist(data, state({ jobs, values })).query;
    const either = compileHeist(data, state({ jobs, values, both: false })).query;
    for (const t of samples) {
      const job = inSpan(t, "TrapDisarmament", 1, 2);
      const val = value(t) === values[0];
      assert.equal(matches(both, t), job && val, `${both}:\n${t}`);
      assert.equal(matches(either, t), job || val, `${either}:\n${t}`);
    }
  });

  test("a type pick keeps that type, and an area level span keeps the levels inside it", () => {
    for (const ty of data.types) {
      const q = compileHeist(data, state({ types: [ty.id] })).query;
      for (const t of samples) assert.equal(matches(q, t), typeOf(t) === ty.id, `${q}:\n${t}`);
    }
    for (const span of [[80, null], [null, 67], [68, 75]] as [number | null, number | null][]) {
      const q = compileHeist(data, state({ level: span })).query;
      for (const t of samples) assert.equal(matches(q, t), area(t) >= (span[0] ?? 1) && area(t) <= (span[1] ?? Infinity), `${q}:\n${t}`);
    }
  });

  test("no filter matches items that are not contracts or blueprints", () => {
    assert.ok(others.length >= 60, `${others.length} other items`);
    const queries = [
      state({ types: ["contract"] }),
      state({ jobs: { Agility: [1, null] } }),
      state({ values: data.values.map((v) => v.id) }),
      state({ level: [1, null] }),
      state({ jobs: { Deception: [null, 3] }, values: [data.values[1].id], both: false }),
    ].map((s) => compileHeist(data, s).query);
    for (const q of queries) for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
  });

  test("an empty page gives no query and extra text goes last", () => {
    assert.equal(compileHeist(data, emptyHeist()).query, "");
    assert.equal(compileHeist(data, state({ custom: "x" })).query, "x");
    assert.ok(compileHeist(data, state({ types: ["blueprint"], custom: "abc" })).query.endsWith(" abc"));
  });

  test("saved state parses back and bad input falls back", () => {
    const s = state({ types: ["contract"], level: [70, null], jobs: { Agility: [2, 4], Deception: [null, 3] }, bonus: true, values: ["t3"], both: false, custom: "z" });
    assert.deepEqual(parseHeist(JSON.parse(JSON.stringify(s))), s);
    assert.deepEqual(parseHeist({ types: [1], level: "x", jobs: { Agility: [null, null], Lockpicking: "a" }, both: 0 }), state({}));
    assert.deepEqual(parseHeist(undefined), emptyHeist());
  });
});
