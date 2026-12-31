import type { CampaignReward } from "$lib/engine.svelte";

// The engine reads each taken reward as "id", or "id:effect" when it has a choice.
export function withReward(rewards: CampaignReward[], id: number, effect: number | null): string {
  return rewards
    .map((r) => (r.id === id ? { id, effect } : { id: r.id, effect: r.taken ? (r.effect ?? 0) : null }))
    .filter((r) => r.effect !== null)
    .map((r) => (r.effect ? `${r.id}:${r.effect}` : String(r.id)))
    .join(" ");
}
