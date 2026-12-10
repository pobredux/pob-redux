import assert from "node:assert/strict";
import { test } from "node:test";
import { shouldLearnWake, splitWake } from "./wake-text";

test("learns only non-empty transcripts without a wake token anywhere", () => {
  for (const text of ["", "  ", "Hey Redux, what is my life?", "so yeah, hey Redux, what's my life?", "so yeah, re ducks, what's my life?", "so yeah, redox, what's my life?"]) {
    assert.equal(shouldLearnWake(text), false, text);
  }
  assert.equal(shouldLearnWake("so yeah, hey Redüks, canım ne kadar?", true), false);
  assert.equal(shouldLearnWake("so yeah, hey Ridaks, canım ne kadar?", true), false);
  assert.equal(shouldLearnWake("this video is about resistances"), true);
  assert.equal(shouldLearnWake("this is a reduxstore"), true);
  assert.equal(shouldLearnWake("Redis is running", false), true);
  assert.equal(shouldLearnWake("Redis is running", true), false);
});

test("still strips a wake phrase only at the start of a question", () => {
  assert.deepEqual(splitWake("Hey Redux, what's my life?"), { heard: true, question: "What's my life?" });
  assert.equal(splitWake("so yeah, hey Redux, what's my life?").heard, false);
});
