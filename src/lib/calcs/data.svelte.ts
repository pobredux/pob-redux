import { untrack } from "svelte";
import { engine, type CalcEffect, type CalcSection, type CalcSkillSelection } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { game } from "$lib/state/game.svelte";
import { statusEffectArtUrls } from "$lib/item-art";
import { moduleRegistry } from "$lib/modules.svelte";
import { m } from "$lib/paraglide/messages";
import { CHARGE_ART, sectionTitle } from "./format";

export type CalcActor = "player" | "minion";

class CalcsData {
  actor = $state<CalcActor>("player");
  // Which buffs these numbers assume. PoB keeps the sidebar on EFFECTIVE whatever this says.
  mode = $state("EFFECTIVE");
  modes = $state<string[]>(["UNBUFFED", "BUFFED", "COMBAT", "EFFECTIVE"]);
  skill = $state<CalcSkillSelection>({ group: null, groups: [], activeSkill: null, activeSkills: [], hasMinion: false });
  sections = $state<CalcSection[]>([]);
  effects = $state<CalcEffect[]>([]);
  effectArt = $state<Record<string, string>>({});
  loaded = $state(false);

  private key = "";
  private seq = 0;
  private priming = false;

  use() {
    $effect(() => {
      const key = `${build.info?.generation}:${build.rev}:${this.actor}:${game.current}`;
      if (!build.loaded) return;
      untrack(() => this.load(key));
    });
  }

  prime() {
    if (moduleRegistry.ready("calcs") || this.priming || !build.loaded) return;
    this.priming = true;
    engine
      .calcSections("player")
      .then((calc) => this.register(calc.sections))
      .catch(() => {})
      .finally(() => (this.priming = false));
  }

  setMode(next: string) {
    this.mode = next;
    build.run(() => engine.calcMode(next));
  }

  setSkill(patch: { group?: number; activeSkill?: number }) {
    build.run(() => engine.calcSkill(patch)).then((r) => {
      if (!r) return;
      this.skill = r;
      if (!r.hasMinion) this.actor = "player";
    });
  }

  private load(key: string) {
    if (this.key === key) return;
    this.key = key;
    const seq = ++this.seq;
    const actor = this.actor;
    const current = game.current;
    Promise.all([engine.calcMode(), engine.calcSkill(), engine.calcSections(actor), engine.calcEffects(actor)])
      .then(async ([mode, skill, calc, status]) => {
        if (seq !== this.seq) return;
        this.mode = mode.mode;
        this.modes = mode.modes;
        this.skill = skill;
        if (!skill.hasMinion) this.actor = "player";
        this.sections = calc.sections;
        this.effects = status.effects;
        this.effectArt = {};
        this.loaded = true;
        this.register(calc.sections);
        const art = await statusEffectArtUrls(current, [...status.effects.map((effect) => effect.artName), ...CHARGE_ART]);
        if (seq === this.seq) this.effectArt = art;
      })
      .catch(() => {
        if (seq === this.seq) this.key = "";
      });
  }

  private register(sections: CalcSection[]) {
    moduleRegistry.set("calcs", [
      { id: "calcs.controls", title: m.layout_calcs_controls() },
      ...sections.filter((s) => /^[A-Za-z0-9_-]{1,48}$/.test(s.id)).map((s) => ({ id: `calcs.${s.id}`, title: sectionTitle(s) })),
    ]);
  }
}

export const calcsData = new CalcsData();
