import monster from "$lib/assets/enemy/monster.webp";
import boss from "$lib/assets/enemy/boss.webp";
import pinnacle from "$lib/assets/enemy/pinnacle.webp";
import breach from "$lib/assets/enemy/breach.webp";
import delirium from "$lib/assets/enemy/delirium.webp";
import expedition from "$lib/assets/enemy/expedition.webp";
import ritual from "$lib/assets/enemy/ritual.webp";
import kingInTheMists from "$lib/assets/enemy/king-in-the-mists.webp";
import { m } from "$lib/paraglide/messages";

const content: Record<string, string> = { breach, delirium, expedition, ritual, "king-in-the-mists": kingInTheMists };

export const tierArt = (tier: string) => (tier === "None" ? monster : tier === "Boss" ? boss : pinnacle);

export const bossArt = (b: { pinnacle: boolean; content: string | null }) => (b.content && content[b.content]) || (b.pinnacle ? pinnacle : boss);

export const tierLabel = (tier: string, fallback: string) =>
  ({ None: m.sidebar_enemy_none(), Boss: m.sidebar_enemy_boss(), Pinnacle: m.sidebar_enemy_pinnacle(), Uber: m.sidebar_enemy_uber() })[tier] ?? fallback;
