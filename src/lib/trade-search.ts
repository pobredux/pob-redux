import type { GggTradeReply, TradeLive, TradeRequest } from "$lib/engine.svelte";

export class TradeStopped extends Error {}

export interface TradeSearchIo {
  start: () => Promise<TradeLive>;
  reply: (p: { id: number; status: number; body: string }) => Promise<TradeLive>;
  send: (url: string, body: string | null) => Promise<GggTradeReply>;
  stopped: () => boolean;
  /** Seconds left of a pause the trade site asked for; 0 when it is over. */
  waiting: (seconds: number) => void;
  sleep?: (ms: number) => Promise<void>;
}

const sleepFor = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));

/** PoB decides which searches and listings to ask for; each one is sent with the user's sign-in. */
export async function runTradeSearch(io: TradeSearchIo): Promise<TradeLive> {
  const sleep = io.sleep ?? sleepFor;
  const halt = () => {
    if (io.stopped()) throw new TradeStopped();
  };
  let state = await io.start();
  const queue: TradeRequest[] = [...state.requests];
  try {
    while (!state.done) {
      halt();
      const request = queue.shift();
      if (!request) return state;
      let reply = await io.send(request.url, request.body);
      while (reply.kind === "wait") {
        for (let left = reply.seconds; left > 0; left--) {
          halt();
          io.waiting(left);
          await sleep(1000);
        }
        io.waiting(0);
        halt();
        reply = await io.send(request.url, request.body);
      }
      state = await io.reply({ id: request.id, status: reply.status, body: reply.body });
      queue.push(...state.requests);
    }
    return state;
  } finally {
    io.waiting(0);
  }
}
