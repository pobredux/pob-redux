import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { engine, type TradeResult } from "$lib/engine.svelte";
import { tradeWindow } from "$lib/state/trade.svelte";

export const whispers = (result: TradeResult) => !!result.whisper && result.priceType !== "~b/o";

/** Copies the whisper and returns true, or opens the trade site on the one listing: a listing with no whisper is bought there. */
export async function contactSeller(key: string, result: TradeResult, urlFor: (state: string) => string): Promise<boolean> {
  if (whispers(result)) {
    await writeText(result.whisper ?? "");
    return true;
  }
  const { state } = await engine.tradeResultQuery({ key, index: result.index });
  await tradeWindow.open(urlFor(state));
  return false;
}
