import assert from "node:assert/strict";
import { test } from "node:test";
import { pickMatches } from "./pick-search";

const stats = ["Hit DPS", "Attack/Cast Speed", "Area of Effect", "Stun Threshold", "Strength", "Stun Buildup", "Minion Stun Buildup"].map((label) => ({ label }));
const find = (q: string) => pickMatches(stats, q).map((o) => o.label);

test("an empty search keeps the list as it is", () => assert.equal(pickMatches(stats, "  "), stats));
test("options that start with the text come first", () => assert.deepEqual(find("stun b"), ["Stun Buildup", "Minion Stun Buildup"]));
test("words match in any order", () => assert.deepEqual(find("build stun"), ["Stun Buildup", "Minion Stun Buildup"]));
test("initials and skipped letters match when nothing holds the text", () => {
  assert.deepEqual(find("aoe"), ["Area of Effect"]);
  assert.equal(find("stbu")[0], "Stun Buildup");
  assert.deepEqual(find("strngth"), ["Strength"]);
});
test("letters spread across a long line do not match", () => assert.deepEqual(pickMatches([{ label: "Increased damage taken while standing on burning ground" }], "idg"), []));
test("detail and search text count too", () => assert.equal(pickMatches([{ label: "Deutsch", detail: "German" }], "german").length, 1));
