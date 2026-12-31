import assert from "node:assert/strict";
import { test } from "node:test";
import type { GggTradeReply, TradeLive } from "./engine.svelte";
import { runTradeSearch, TradeStopped } from "./trade-search";

const live = (change: Partial<TradeLive>): TradeLive => ({
  requests: [], done: false, error: null, results: null, unpriced: false, queryId: null, equipSlot: null, refusal: null, trimmed: null, signInHelps: false, ...change,
});
const request = (id: number) => ({ id, kind: "search" as const, url: `u${id}`, body: null });
const ok: GggTradeReply = { kind: "reply", status: 200, body: "{}" };

test("sends every request the engine asks for, in order", async () => {
  const sent: string[] = [];
  const states = [live({ requests: [request(2), request(3)] }), live({}), live({ done: true, results: [] })];
  const end = await runTradeSearch({
    start: async () => live({ requests: [request(1)] }),
    reply: async () => states.shift()!,
    send: async (url) => (sent.push(url), ok),
    stopped: () => false,
    waiting: () => {},
  });
  assert.deepEqual(sent, ["u1", "u2", "u3"]);
  assert.equal(end.done, true);
});

test("waits as long as the site asks, then sends the same request again", async () => {
  const waits: number[] = [];
  const sent: string[] = [];
  await runTradeSearch({
    start: async () => live({ requests: [request(1)] }),
    reply: async () => live({ done: true }),
    send: async (url) => (sent.push(url), sent.length === 1 ? { kind: "wait", seconds: 3 } : ok),
    stopped: () => false,
    waiting: (s) => waits.push(s),
    sleep: async () => {},
  });
  assert.deepEqual(sent, ["u1", "u1"]);
  assert.deepEqual(waits, [3, 2, 1, 0, 0]);
});

test("stopping during a wait sends nothing more", async () => {
  let stopped = false;
  let sent = 0;
  await assert.rejects(
    runTradeSearch({
      start: async () => live({ requests: [request(1)] }),
      reply: async () => live({ done: true }),
      send: async () => (sent++, { kind: "wait", seconds: 9 }),
      stopped: () => stopped,
      waiting: (s) => (stopped = s === 8),
      sleep: async () => {},
    }),
    TradeStopped,
  );
  assert.equal(sent, 1);
});

test("a search with nothing left to send ends unfinished", async () => {
  const end = await runTradeSearch({ start: async () => live({}), reply: async () => live({}), send: async () => ok, stopped: () => false, waiting: () => {} });
  assert.equal(end.done, false);
});
