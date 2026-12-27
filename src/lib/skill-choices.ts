import type { SkillChoiceDamage } from "$lib/engine.svelte";
import { formatNumber } from "$lib/i18n/format";
import { m } from "$lib/paraglide/messages";

export function skillChoiceText(choice: SkillChoiceDamage | undefined): string | undefined {
  if (!choice) return undefined;
  const value = formatNumber(choice.damage, choice.damage >= 100_000 ? { notation: "compact", maximumFractionDigits: 1 } : { maximumFractionDigits: choice.damage < 10 ? 1 : 0 });
  return choice.perHit ? m.skills_choice_damage({ value }) : m.skills_choice_dps({ value });
}
