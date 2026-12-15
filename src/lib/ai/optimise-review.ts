import { decide, type Question } from "$lib/ai/decide";
import type { BuildSummary, GearProposal, SkillOptSwap } from "$lib/engine.svelte";
import type { Game } from "$lib/state/game.svelte";

export type SkillCaveat = "none" | "conditional" | "clunky" | "cost_or_downside" | "loses_utility";

export interface SkillSwapReview {
  recommendedGemId: string | "keep_current";
  recommendedName: string;
  confidence: number;
  caveat: SkillCaveat;
  model: string;
}

export type GearVerdict = "strong_upgrade" | "sidegrade_tradeoff" | "check_lost_utility";
export type GearConcern = "none" | "lost_utility" | "lost_defences" | "attribute_or_cost";

export interface GearProposalReview {
  verdict: GearVerdict;
  concern: GearConcern;
  confidence: number;
  model: string;
}

function buildContext(summary: BuildSummary | null, game: Game) {
  const c = summary?.identity?.constraints;
  return {
    game: game === "poe1" ? "Path of Exile 1" : "Path of Exile 2",
    class: summary?.ascendancyName || summary?.className || "Unknown",
    level: summary?.characterLevel ?? null,
    mainSkill: summary?.mainSkill ?? null,
    keystones: summary?.keystones ?? [],
    keystoneRules: summary?.keystoneRules ?? [],
    constraints: c ? { deadStats: c.deadStats, valuedStats: c.valuedStats, slotConstraints: c.slotConstraints } : undefined,
  };
}

export async function reviewSkillSwap(
  swap: SkillOptSwap,
  metric: string,
  summary: BuildSummary | null,
  game: Game,
): Promise<SkillSwapReview> {
  const candidates = swap.alternatives.slice(0, 4);
  const criteria: Record<string, string> = {
    keep_current: `Keep ${swap.fromName}. ${swap.fromUnsupported ? "Currently unsupported." : swap.fromDescription || "Currently socketed support."}`,
  };
  const keyToCandidate = new Map<string, (typeof candidates)[number]>();
  for (let i = 0; i < candidates.length; i++) {
    const c = candidates[i];
    const key = `cand_${i}`;
    keyToCandidate.set(key, c);
    const pct = `${c.metricPct >= 0 ? "+" : ""}${c.metricPct.toFixed(1)}% ${metric}`;
    const cost =
      c.manaCostDelta !== 0
        ? `, mana ${c.manaCostDelta > 0 ? "+" : ""}${Math.round(c.manaCostDelta)}`
        : c.spiritReservedDelta !== 0
          ? `, spirit ${c.spiritReservedDelta > 0 ? "+" : ""}${Math.round(c.spiritReservedDelta)}`
          : "";
    criteria[key] = `${c.name} (${pct}${cost}). ${c.description || ""}`.trim();
  }

  const state = {
    build: buildContext(summary, game),
    skill: swap.groupLabel,
    targetMetric: metric,
    current: {
      name: swap.fromName,
      tags: swap.fromTags,
      description: swap.fromDescription,
      unsupported: swap.fromUnsupported,
      utilityRole: swap.fromRole ?? null,
      utilityWarning: swap.utilityWarning ?? null,
    },
    pobTopPick: {
      name: swap.to.name,
      gainPct: swap.to.metricPct,
      manaDelta: swap.to.manaCostDelta,
      spiritDelta: swap.to.spiritReservedDelta,
      ehpDelta: swap.to.ehpDelta,
      description: swap.to.description,
    },
  };

  const questions: Record<string, Question> = {
    pick: {
      type: "choice",
      instructions:
        "Choose the best real-gameplay support gem option from the PoB-verified choices. Prefer reliable uptime and clear utility over fragile conditional PoB-only DPS bait unless the gain is clearly worth it.",
      criteria,
    },
    caveat: {
      type: "choice",
      instructions: "What is the main practical caveat of `pobTopPick` compared to `current`?",
      criteria: {
        none: "No major practical downside; clean upgrade.",
        conditional: "Relies on conditional uptime (full life, low life, specific charges, enemy status, or ramp).",
        clunky: "Hurts clear speed, AoE, cooldown, attack/cast feel, or playstyle.",
        cost_or_downside: "Adds meaningful resource cost, self-damage, or stat penalty.",
        loses_utility: "Replaces a useful utility or mechanical support (clear, sustain, defence, trigger) for modest damage.",
      },
    },
  };

  const res = await decide(state, questions, 8000);
  const pickAns = res.answers.pick;
  const caveatAns = res.answers.caveat;
  const chosenKey = pickAns?.type === "choice" ? pickAns.choice : "cand_0";
  const picked = keyToCandidate.get(chosenKey);
  const caveat = (caveatAns?.type === "choice" ? caveatAns.choice : "none") as SkillCaveat;

  return {
    recommendedGemId: picked ? picked.gemId : chosenKey === "keep_current" ? "keep_current" : swap.to.gemId,
    recommendedName: picked ? picked.name : chosenKey === "keep_current" ? swap.fromName : swap.to.name,
    confidence: pickAns?.type === "choice" ? pickAns.confidence : 0,
    caveat,
    model: res.model,
  };
}

export async function reviewGearProposal(
  proposal: GearProposal,
  aim: string,
  summary: BuildSummary | null,
  game: Game,
): Promise<GearProposalReview> {
  const state = {
    build: buildContext(summary, game),
    aim,
    slot: proposal.slot,
    base: proposal.base,
    replaces: proposal.replaces,
    mods: proposal.mods,
    carried: proposal.carried,
    delta: proposal.delta,
  };

  const questions: Record<string, Question> = {
    verdict: {
      type: "choice",
      instructions: "Judge this PoB-verified rare gear upgrade for practical play, considering the mods, slot, and stat deltas.",
      criteria: {
        strong_upgrade: "Clear practical upgrade that fits the build and aim.",
        sidegrade_tradeoff: "Mixed trade-off; worth checking whether the lost stats matter.",
        check_lost_utility: "May drop an important non-DPS utility, unique effect, resist, or speed mod from the replaced item.",
      },
    },
    concern: {
      type: "choice",
      instructions: "What is the main thing the player should double-check before applying this gear proposal?",
      criteria: {
        none: "No notable concern.",
        lost_utility: "Possible loss of utility, speed, rarity, or special item mechanics.",
        lost_defences: "Noticeable drop in EHP, life/ES pool, armour, evasion, or resistances.",
        attribute_or_cost: "Tight attribute requirements or mana/spirit impact.",
      },
    },
  };

  const res = await decide(state, questions, 8000);
  const vAns = res.answers.verdict;
  const cAns = res.answers.concern;
  return {
    verdict: (vAns?.type === "choice" ? vAns.choice : "strong_upgrade") as GearVerdict,
    concern: (cAns?.type === "choice" ? cAns.choice : "none") as GearConcern,
    confidence: vAns?.type === "choice" ? vAns.confidence : 0,
    model: res.model,
  };
}
