import assert from "node:assert/strict";
import { test } from "node:test";
import type { CampaignReward } from "$lib/engine.svelte";
import { withReward } from "./rewards";

const reward = (id: number, taken: boolean, effect: number | null = null): CampaignReward => ({ id, name: String(id), stats: [], source: [], options: [], taken, effect });
const rewards = [reward(1, true), reward(2, true, 20), reward(3, false)];

test("one reward changes and the others stay", () => {
  assert.equal(withReward(rewards, 3, 0), "1 2:20 3");
  assert.equal(withReward(rewards, 2, 21), "1 2:21");
  assert.equal(withReward(rewards, 1, null), "2:20");
});

test("dropping the last reward leaves an empty set", () => {
  assert.equal(withReward([reward(1, true)], 1, null), "");
});
