import assert from "node:assert/strict";
import { test } from "node:test";
import { unlessStopped } from "./stoppable";

test("a wait that finishes unstopped hands its value on", async () => {
  const abort = new AbortController();
  assert.deepEqual(await unlessStopped(abort.signal, async () => "pack"), { value: "pack" });
});

test("stopping during the wait cancels what would follow it", async () => {
  const abort = new AbortController();
  let release = () => {};
  const waiting = unlessStopped(abort.signal, () => new Promise<string>((r) => (release = () => r("pack"))));
  abort.abort();
  release();
  assert.equal(await waiting, null);
});

test("an already stopped send does not start the wait", async () => {
  const abort = new AbortController();
  abort.abort();
  let calls = 0;
  assert.equal(await unlessStopped(abort.signal, async () => (calls++, "pack")), null);
  assert.equal(calls, 0);
});

test("a failure after stopping is dropped, one before is thrown", async () => {
  const stopped = new AbortController();
  const failing = (abort: AbortController) => async () => {
    abort.abort();
    throw new Error("offline");
  };
  assert.equal(await unlessStopped(stopped.signal, failing(stopped)), null);
  const live = new AbortController();
  await assert.rejects(unlessStopped(live.signal, async () => Promise.reject(new Error("offline"))), /offline/);
});
