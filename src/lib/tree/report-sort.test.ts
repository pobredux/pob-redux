import assert from "node:assert/strict";
import { test } from "node:test";
import { nextSort, pointsUp, sortReport, type ReportEntry } from "./report-sort";

const row = (name: string, a: number, b: number, dist: number): ReportEntry => ({ name, a, b, dist, score: a + b });
const rows = [row("Beta", 1, 9, 2), row("alpha", 5, 0, 1), row("Gamma 10", 5, 2, 7), row("Gamma 2", -3, 2, 7)];
const order = (...sort: Parameters<typeof sortReport>[1][]) => sortReport(rows, sort[0]).map((r) => r.name);

test("each column sorts both ways and ties fall back to the score", () => {
  assert.deepEqual(order({ column: "a", reverse: false }), ["Gamma 10", "alpha", "Beta", "Gamma 2"]);
  assert.deepEqual(order({ column: "a", reverse: true }), ["Gamma 2", "Beta", "Gamma 10", "alpha"]);
  assert.deepEqual(order({ column: "dist", reverse: false }), ["alpha", "Beta", "Gamma 10", "Gamma 2"]);
  assert.deepEqual(order({ column: "dist", reverse: true }), ["Gamma 10", "Gamma 2", "Beta", "alpha"]);
  assert.deepEqual(order({ column: "name", reverse: false }), ["alpha", "Beta", "Gamma 2", "Gamma 10"]);
  assert.deepEqual(order({ column: "name", reverse: true }), ["Gamma 10", "Gamma 2", "Beta", "alpha"]);
  assert.deepEqual(order(null), ["Beta", "Gamma 10", "alpha", "Gamma 2"]);
});

test("clicks reverse a column, and a report with its own order returns to it", () => {
  const first = nextSort(null, "a");
  assert.deepEqual(first, { column: "a", reverse: false });
  assert.deepEqual(nextSort(first, "a"), { column: "a", reverse: true });
  assert.deepEqual(nextSort({ column: "a", reverse: true }, "a"), { column: "a", reverse: false });
  assert.equal(nextSort({ column: "a", reverse: true }, "a", null), null);
  assert.deepEqual(nextSort({ column: "a", reverse: true }, "name"), { column: "name", reverse: false });
});

test("the arrow points up when the smallest value is on top", () => {
  assert.deepEqual((["name", "dist", "a", "b"] as const).map((column) => pointsUp({ column, reverse: false })), [true, true, false, false]);
  assert.equal(pointsUp({ column: "a", reverse: true }), true);
});
