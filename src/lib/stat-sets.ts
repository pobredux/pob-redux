import type { StatSetDamage } from "$lib/engine.svelte";
import { formatNumber } from "$lib/i18n/format";
import { m } from "$lib/paraglide/messages";

export function statSetDamageText(set: StatSetDamage | undefined): string | undefined {
  if (!set) return undefined;
  const value = formatNumber(set.damage, set.damage >= 100_000 ? { notation: "compact", maximumFractionDigits: 1 } : { maximumFractionDigits: set.damage < 10 ? 1 : 0 });
  return set.perHit ? m.skills_stat_set_damage({ value }) : m.skills_stat_set_dps({ value });
}
