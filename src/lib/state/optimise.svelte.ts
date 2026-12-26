import {
  engine,
  powerScanParallel,
  planPointsParallel,
  type BuildSummary,
  type PointPlan,
  type PowerReportRow,
  type GearDefenceProfile,
  type GearDpsStat,
  type GearOptParams,
  type GearOptProgress,
  type GearOptResult,
  type GearProposal,
  type SkillOptCandidate,
  type SkillOptLevelMode,
  type SkillOptMetric,
  type SkillOptParams,
  type SkillOptProgress,
  type SkillOptResult,
  type SkillOptSupportTypes,
  type SkillOptSwap,
  type ClusterSuggestion,
  type ClusterSuggestions,
} from "$lib/engine.svelte";
import { reviewGearProposal, reviewSkillSwap, type GearProposalReview, type SkillSwapReview } from "$lib/ai/optimise-review";
import { build } from "$lib/state/build.svelte";
import { decider } from "$lib/state/decide.svelte";
import { game } from "$lib/state/game.svelte";

export type GearAim = "balanced" | "defence" | "damage" | "custom";
export type OptimiseTab = "gear" | "skills" | "tree";

const PRESET_WEIGHTS: Record<Exclude<GearAim, "custom">, { dps: number; life: number; ehp: number }> = {
  balanced: { dps: 1, life: 1, ehp: 1 },
  defence: { dps: 0.5, life: 1.5, ehp: 1.5 },
  damage: { dps: 2, life: 0.6, ehp: 0.6 },
};

function parseKeywords(raw: string): string[] {
  return raw
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
}

class OptimiseStore {
  activeTab = $state<OptimiseTab>("gear");

  preset = $state<GearAim>("balanced");
  weightDps = $state(1);
  weightLife = $state(1);
  weightEhp = $state(1);
  dpsStat = $state<GearDpsStat>("CombinedDPS");
  itemLevel = $state(82);
  itemLevelTouched = $state(false);
  range = $state(1);
  resistTarget = $state(75);
  chaosTarget = $state(0);
  keepMoveSpeed = $state(true);
  protectEhp = $state(true);
  maxEhpDrop = $state(5);
  defenceProfile = $state<GearDefenceProfile>("auto");
  replaceUniques = $state(false);
  keepAttributes = $state(true);
  keepSpirit = $state(false);
  capSuppression = $state(false);
  requireModsText = $state("");
  blockModsText = $state("");
  gearUseDecider = $state(false);
  gearShowAdvanced = $state(false);

  chosen = $state<Set<string>>(new Set());
  slotsSeeded = $state(false);
  running = $state(false);
  progress = $state<GearOptProgress | null>(null);
  result = $state<GearOptResult | null>(null);
  error = $state<string | null>(null);
  applied = $state<Set<string>>(new Set());
  gearReviewing = $state(false);
  gearReviews = $state<Map<string, GearProposalReview>>(new Map());
  gearReviewError = $state<string | null>(null);
  cancel = false;

  skillGroups = $state<Set<number>>(new Set());
  skillGroupsSeeded = $state(false);
  skillMetric = $state<SkillOptMetric>("CombinedDPS");
  skillSupportTypes = $state<SkillOptSupportTypes>("ALL");
  skillIncludeLegacy = $state(false);
  skillLevelMode = $state<SkillOptLevelMode>("match");
  skillLocked = $state<Set<string>>(new Set());
  skillRespectAttributes = $state(true);
  skillKeepSustainable = $state(true);
  skillMaxCostPct = $state<number | null>(null);
  skillMinGainPct = $state(1);
  skillTwoPass = $state(true);
  skillUseDecider = $state(false);

  skillRunning = $state(false);
  skillProgress = $state<SkillOptProgress | null>(null);
  skillResult = $state<SkillOptResult | null>(null);
  skillError = $state<string | null>(null);
  skillApplied = $state<Set<string>>(new Set());
  skillChoice = $state<Map<string, string>>(new Map());
  skillReviewing = $state(false);
  skillReviews = $state<Map<string, SkillSwapReview>>(new Map());
  skillReviewError = $state<string | null>(null);
  skillCancel = false;

  clusterRunning = $state(false);
  clusters = $state<ClusterSuggestions | null>(null);
  clusterError = $state<string | null>(null);
  clusterRev = $state(-1);

  treeStat = $state("Life");
  treeStatChosen = false;
  notablesOnly = $state(true);
  treeRunning = $state(false);
  treeRows = $state<{ best: PowerReportRow[]; weakest: PowerReportRow[]; stat: string; key: string; base: number | null; ms: number } | null>(null);
  treeError = $state<string | null>(null);
  treeStale = $state(false);

  planBudget = $state<number | null>(null);
  planRunning = $state(false);
  plan = $state<PointPlan | null>(null);
  planError = $state<string | null>(null);
  planStale = $state(false);

  private generation: number | undefined;

  get clusterStale() {
    return this.clusters != null && build.rev !== this.clusterRev;
  }

  get canUseDecider() {
    return decider.enabled && decider.ready;
  }

  /** The build that ended a run the user did not stop, by generation; the notice shows while it is open. */
  gearStoppedOn = $state<number | null>(null);
  skillStoppedOn = $state<number | null>(null);

  get gearStopped() {
    return this.gearStoppedOn !== null && this.gearStoppedOn === build.info?.generation;
  }

  get skillStopped() {
    return this.skillStoppedOn !== null && this.skillStoppedOn === build.info?.generation;
  }

  syncBuild = () => {
    const generation = build.info?.generation;
    if (generation === this.generation) return;
    const first = this.generation === undefined;
    this.generation = generation;
    if (first) return;
    if (this.running && !this.cancel) this.gearStoppedOn = generation ?? null;
    if (this.skillRunning && !this.skillCancel) this.skillStoppedOn = generation ?? null;
    this.cancel = true;
    this.skillCancel = true;
    this.itemLevelTouched = false;
    this.chosen = new Set();
    this.slotsSeeded = false;
    this.result = null;
    this.error = null;
    this.applied = new Set();
    this.gearReviews = new Map();
    this.gearReviewError = null;
    this.skillGroups = new Set();
    this.skillGroupsSeeded = false;
    this.skillLocked = new Set();
    this.skillResult = null;
    this.skillError = null;
    this.skillApplied = new Set();
    this.skillChoice = new Map();
    this.skillReviews = new Map();
    this.skillReviewError = null;
    this.clusters = null;
    this.clusterError = null;
    this.treeStatChosen = false;
    this.treeRows = null;
    this.treeError = null;
    this.treeStale = false;
    this.planBudget = null;
    this.plan = null;
    this.planError = null;
    this.planStale = false;
  };

  setPreset = (aim: Exclude<GearAim, "custom">) => {
    this.preset = aim;
    const w = PRESET_WEIGHTS[aim];
    this.weightDps = w.dps;
    this.weightLife = w.life;
    this.weightEhp = w.ehp;
    this.protectEhp = aim !== "damage";
  };

  setWeight = (which: "dps" | "life" | "ehp", value: number) => {
    const v = Math.max(0, Math.min(5, Number.isFinite(value) ? value : 0));
    if (which === "dps") this.weightDps = v;
    else if (which === "life") this.weightLife = v;
    else this.weightEhp = v;
    this.preset = "custom";
  };

  toggleSlot = (slot: string) => {
    const next = new Set(this.chosen);
    if (next.has(slot)) next.delete(slot);
    else next.add(slot);
    this.chosen = next;
  };

  toggleSkillGroup = (groupIndex: number) => {
    const next = new Set(this.skillGroups);
    if (next.has(groupIndex)) next.delete(groupIndex);
    else next.add(groupIndex);
    this.skillGroups = next;
  };

  toggleSkillLock = (groupIndex: number, gemIndex: number) => {
    const key = `${groupIndex}:${gemIndex}`;
    const next = new Set(this.skillLocked);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    this.skillLocked = next;
  };

  selectSkillCandidate = (swapId: string, gemId: string) => {
    const next = new Map(this.skillChoice);
    next.set(swapId, gemId);
    this.skillChoice = next;
  };

  selectedCandidate = (swap: SkillOptSwap): SkillOptCandidate => {
    const picked = this.skillChoice.get(swap.id);
    return swap.alternatives.find((c) => c.gemId === picked) ?? swap.to;
  };

  run = async (summary: BuildSummary | null = null) => {
    if (this.running || !build.loaded) return;
    this.running = true;
    this.cancel = false;
    this.gearStoppedOn = null;
    this.error = null;
    this.result = null;
    this.applied = new Set();
    this.gearReviews = new Map();
    this.gearReviewError = null;
    const reqMods = parseKeywords(this.requireModsText);
    const blkMods = parseKeywords(this.blockModsText);
    const params: GearOptParams = {
      preset: this.preset === "custom" ? undefined : this.preset,
      weights: { dps: this.weightDps, life: this.weightLife, ehp: this.weightEhp },
      dpsStat: this.dpsStat,
      itemLevel: this.itemLevel,
      range: this.range,
      resist: this.resistTarget,
      chaos: this.chaosTarget,
      moveSpeed: this.keepMoveSpeed ? 1 : 0,
      maxEhpDrop: this.protectEhp ? Math.max(0, Math.min(99, this.maxEhpDrop)) : false,
      defenceProfile: this.defenceProfile,
      replaceUniques: this.replaceUniques,
      keepAttributes: this.keepAttributes,
      keepSpirit: game.isPoe2 ? this.keepSpirit : false,
      capSuppression: game.isPoe1 ? this.capSuppression : false,
      requireMods: reqMods.length ? reqMods : undefined,
      blockMods: blkMods.length ? blkMods : undefined,
      slots: [...this.chosen],
    };
    const letGo = build.trackOptimiser(() => (this.cancel = true));
    try {
      let r = await engine.gearOptStart(params);
      this.progress = r.progress;
      while (!r.done && !this.cancel) {
        r = await engine.gearOptStep(120);
        this.progress = r.progress;
        await new Promise((res) => setTimeout(res, 0));
      }
      if (r.cancelled && !this.cancel) {
        this.cancel = true;
        this.gearStoppedOn = (await engine.getBuild()).generation;
      }
      if (this.cancel) await engine.gearOptCancel();
      else {
        const res = await engine.gearOptResult();
        if (!this.cancel) this.result = res;
      }
      await build.sync();
      letGo();
      if (!this.cancel && this.result && this.result.proposals.length > 0 && this.gearUseDecider && this.canUseDecider) {
        await this.reviewGear(summary);
      }
    } catch (e) {
      this.error = String(e);
    } finally {
      letGo();
      this.running = false;
      this.progress = null;
    }
  };

  reviewGear = async (summary: BuildSummary | null = null) => {
    if (!this.result || this.gearReviewing || !this.canUseDecider) return;
    this.gearReviewing = true;
    this.gearReviewError = null;
    const aim = `${this.preset} (dps:${this.weightDps} pool:${this.weightLife} ehp:${this.weightEhp}, target:${this.dpsStat})`;
    try {
      const next = new Map(this.gearReviews);
      for (const p of this.result.proposals) {
        const rev = await reviewGearProposal(p, aim, summary, game.current);
        next.set(p.slot, rev);
        this.gearReviews = new Map(next);
      }
    } catch (e) {
      this.gearReviewError = String(e);
    } finally {
      this.gearReviewing = false;
    }
  };

  apply = async (p: GearProposal) => {
    const ok = await build.run(() => engine.equipItemRaw(p.raw, p.slot));
    if (ok) this.applied = new Set([...this.applied, p.slot]);
  };

  applyAll = async () => {
    if (!this.result) return;
    const pending = this.result.proposals.filter((p) => !this.applied.has(p.slot));
    if (!pending.length) return;
    await build.run(async () => {
      const done = new Set(this.applied);
      for (const p of pending) {
        await engine.equipItemRaw(p.raw, p.slot);
        done.add(p.slot);
      }
      this.applied = done;
    });
  };

  runSkills = async (summary: BuildSummary | null = null) => {
    if (this.skillRunning || !build.loaded || this.skillGroups.size === 0) return;
    this.skillRunning = true;
    this.skillCancel = false;
    this.skillStoppedOn = null;
    this.skillError = null;
    this.skillResult = null;
    this.skillApplied = new Set();
    this.skillChoice = new Map();
    this.skillReviews = new Map();
    this.skillReviewError = null;
    const params: SkillOptParams = {
      groups: [...this.skillGroups].sort((a, b) => a - b),
      metric: this.skillMetric,
      supportTypes: this.skillSupportTypes,
      includeLegacy: this.skillIncludeLegacy,
      gemLevelMode: this.skillLevelMode,
      locked: [...this.skillLocked],
      respectAttributes: this.skillRespectAttributes,
      keepSustainable: this.skillKeepSustainable,
      maxCostIncreasePct: this.skillMaxCostPct,
      minGainPct: this.skillMinGainPct,
      passes: this.skillTwoPass ? 2 : 1,
      topK: 5,
    };
    const letGo = build.trackOptimiser(() => (this.skillCancel = true));
    try {
      let r = await engine.skillOptStart(params);
      this.skillProgress = r.progress;
      while (!r.done && !this.skillCancel) {
        r = await engine.skillOptStep(120);
        this.skillProgress = r.progress;
        await new Promise((res) => setTimeout(res, 0));
      }
      if (r.cancelled && !this.skillCancel) {
        this.skillCancel = true;
        this.skillStoppedOn = (await engine.getBuild()).generation;
      }
      if (this.skillCancel) {
        await engine.skillOptCancel();
      } else {
        const res = await engine.skillOptResult();
        if (!this.skillCancel) {
          this.skillResult = res;
          const choices = new Map<string, string>();
          for (const s of res.swaps) choices.set(s.id, s.to.gemId);
          this.skillChoice = choices;
        }
      }
      await build.sync();
      letGo();
      if (!this.skillCancel && this.skillResult && this.skillResult.swaps.length > 0 && this.skillUseDecider && this.canUseDecider) {
        await this.reviewSkills(summary);
      }
    } catch (e) {
      this.skillError = String(e);
    } finally {
      letGo();
      this.skillRunning = false;
      this.skillProgress = null;
    }
  };

  reviewSkills = async (summary: BuildSummary | null = null) => {
    if (!this.skillResult || this.skillReviewing || !this.canUseDecider) return;
    this.skillReviewing = true;
    this.skillReviewError = null;
    try {
      const next = new Map(this.skillReviews);
      for (const s of this.skillResult.swaps) {
        const rev = await reviewSkillSwap(s, this.skillResult.metric, summary, game.current);
        next.set(s.id, rev);
        this.skillReviews = new Map(next);
      }
    } catch (e) {
      this.skillReviewError = String(e);
    } finally {
      this.skillReviewing = false;
    }
  };

  applySkillSwap = async (swap: SkillOptSwap) => {
    const picked = this.selectedCandidate(swap);
    const ok = await build.run(() =>
      engine.applySkillSwaps([
        {
          groupIndex: swap.groupIndex,
          gemIndex: swap.gemIndex,
          gemId: picked.gemId,
          level: picked.level,
          quality: picked.quality,
        },
      ]),
    );
    if (ok) this.skillApplied = new Set([...this.skillApplied, swap.id]);
  };

  applyAllSkillSwaps = async () => {
    if (!this.skillResult) return;
    const pending = this.skillResult.swaps.filter((s) => !this.skillApplied.has(s.id));
    if (pending.length === 0) return;
    const batch = pending.map((s) => {
      const picked = this.selectedCandidate(s);
      return {
        groupIndex: s.groupIndex,
        gemIndex: s.gemIndex,
        gemId: picked.gemId,
        level: picked.level,
        quality: picked.quality,
      };
    });
    const ok = await build.run(() => engine.applySkillSwaps(batch));
    if (ok) {
      const next = new Set(this.skillApplied);
      for (const s of pending) next.add(s.id);
      this.skillApplied = next;
    }
  };

  findClusters = async () => {
    if (this.clusterRunning || !build.loaded) return;
    this.clusterRunning = true;
    this.clusterError = null;
    try {
      const preset = this.preset === "custom" ? "balanced" : this.preset;
      const r = await engine.suggestClusterJewels(preset, 8);
      await build.sync();
      this.clusters = r;
      this.clusterRev = build.rev;
    } catch (e) {
      this.clusterError = String(e);
    } finally {
      this.clusterRunning = false;
    }
  };

  applyCluster = async (s: ClusterSuggestion) => {
    await build.run(() => engine.applyClusterJewel(s));
  };

  scanTree = async () => {
    if (this.treeRunning || !build.loaded) return;
    this.treeRunning = true;
    this.treeError = null;
    try {
      const { result } = await powerScanParallel(this.treeStat, null);
      const best = result.report
        .filter((r) => !r.allocated && r.pathPower > 0 && (r.pathDist ?? 99) <= 8 && r.type !== "Mastery" && (!this.notablesOnly || r.type !== "Normal"))
        .sort((a, b) => b.pathPower - a.pathPower)
        .slice(0, 12);
      const weakest = result.report
        .filter((r) => r.allocated && r.type !== "ClassStart")
        .sort((a, b) => b.power - a.power)
        .slice(0, 8);
      this.treeRows = { best, weakest, stat: result.label, key: result.stat ?? this.treeStat, base: result.base ?? null, ms: result.ms };
      this.treeStale = false;
    } catch (e) {
      this.treeError = String(e);
    } finally {
      this.treeRunning = false;
    }
  };

  allocate = async (id: number) => {
    await build.allocNode(id);
    this.treeStale = this.planStale = true;
  };

  remove = async (id: number) => {
    await build.deallocNode(id);
    this.treeStale = this.planStale = true;
  };

  planTree = async (unspent: number) => {
    if (this.planRunning || !build.loaded) return;
    const budget = Math.round(this.planBudget ?? (unspent || 10));
    if (!(budget >= 1)) return;
    this.planRunning = true;
    this.planError = null;
    try {
      this.plan = (await planPointsParallel(this.treeStat, Math.min(budget, 120))).result;
      this.planStale = false;
    } catch (e) {
      this.planError = String(e);
    } finally {
      this.planRunning = false;
    }
  };

  applyPlan = async () => {
    if (!this.plan) return;
    const picks = this.plan.picks;
    if (!picks.length) return;
    await build.run(async () => {
      for (const p of picks) {
        await engine.allocNode(p.id);
      }
    });
    this.planStale = this.treeStale = true;
  };
}

export const optimise = new OptimiseStore();
