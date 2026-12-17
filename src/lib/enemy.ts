export { bossArt, tierArt } from "./enemy-art";
import { m } from "$lib/paraglide/messages";

export const tierLabel = (tier: string, fallback: string) =>
  ({ None: m.sidebar_enemy_none(), Boss: m.sidebar_enemy_boss(), Pinnacle: m.sidebar_enemy_pinnacle(), Uber: m.sidebar_enemy_uber() })[tier] ?? fallback;
