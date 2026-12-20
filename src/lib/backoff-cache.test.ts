import assert from "node:assert/strict";
import { test } from "node:test";
import { BackoffCache } from "./backoff-cache";

test("a loaded value is returned at once and not fetched again", async () => {
  const cache = new BackoffCache<string>(1000);
  let calls = 0;
  const fetch = async () => (calls++, "pack");
  assert.equal(await cache.load("tr", fetch), "pack");
  assert.equal(cache.peek("tr"), "pack");
  assert.equal(await cache.within("tr", fetch, 0), "pack");
  assert.equal(calls, 1);
});

test("a failure is not retried until the backoff has passed", async () => {
  let now = 0;
  const cache = new BackoffCache<string>(5 * 60_000, () => now);
  let calls = 0;
  const failing = async () => {
    calls++;
    throw new Error("offline");
  };
  assert.equal(await cache.load("tr", failing), null);
  assert.equal(await cache.within("tr", failing, 1500), null);
  assert.equal(cache.peek("tr"), null);
  assert.equal(calls, 1);
  now = 5 * 60_000;
  assert.equal(cache.peek("tr"), undefined);
  assert.equal(await cache.load("tr", async () => "pack"), "pack");
  assert.equal(cache.peek("tr"), "pack");
});

test("a slow load stops being awaited after the limit and is used once it lands", async () => {
  const cache = new BackoffCache<string>(1000);
  let finish!: (v: string) => void;
  let calls = 0;
  const slow = () => (calls++, new Promise<string>((resolve) => (finish = resolve)));
  const started = performance.now();
  assert.equal(await cache.within("tr", slow, 20), null);
  assert.ok(performance.now() - started < 1000);
  assert.equal(await cache.within("tr", slow, 20), null);
  assert.equal(calls, 1);
  finish("pack");
  await new Promise((r) => setTimeout(r, 0));
  assert.equal(await cache.within("tr", slow, 20), "pack");
  assert.equal(calls, 1);
});
