import { untrack } from "svelte";
import { engine, type CampaignRewards, type ConfigOption, type ConfigState, type CustomModBlock } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { game } from "$lib/state/game.svelte";
import { moduleRegistry } from "$lib/modules.svelte";
import { configLabel } from "$lib/pob-labels";
import { stripPobText } from "$lib/pobtext";
import { m } from "$lib/paraglide/messages";

export type ConfigGroup = { name: string; key: string; items: ConfigOption[] };

// PoB writes each option's default into the config, and an unticked box is stored as nil.
const norm = (v: unknown) => (v === undefined || v === null || v === false ? null : String(v));
export const isChanged = (o: ConfigOption, v: unknown) => norm(v) !== norm(o.defaultState);

// PoB pads some list labels with spaces and then search keywords, which its narrow dropdown clips off.
export function listLabel(label: string | null | undefined): string {
  return stripPobText(configLabel(stripPobText(label).split(/ {8,}/)[0].trim()));
}

export function sectionKey(name: string) {
  return name.replace(/[^A-Za-z0-9]/g, "").slice(0, 48) || "General";
}

class ConfigData {
  options = $state<ConfigOption[]>([]);
  config = $state<Record<string, unknown>>({});
  placeholder = $state<Record<string, unknown>>({});
  sets = $state<ConfigState["sets"]>([]);
  visibility = $state<Record<string, boolean> | null>(null);
  lists = $state<Record<string, ConfigOption["list"] | null>>({});
  customBlocks = $state<CustomModBlock[]>([]);
  rewards = $state<CampaignRewards | null>(null);
  relevantOnly = $state(true);
  loaded = $state(false);

  readonly activeSet = $derived(this.sets.find((s) => s.active));

  private optionsGame = "";
  private key = "";
  private seq = 0;
  private priming = false;

  use() {
    $effect(() => {
      const current = game.current;
      untrack(() => this.loadOptions(current));
    });
    $effect(() => {
      const key = `${build.info?.generation}:${build.rev}:${game.current}`;
      if (!build.loaded) return;
      untrack(() => this.load(key));
    });
  }

  prime() {
    if (moduleRegistry.ready("config") || this.priming) return;
    this.priming = true;
    engine
      .listConfigOptions()
      .then((r) => this.register(r.options))
      .catch(() => {})
      .finally(() => (this.priming = false));
  }

  groups(filter = "", relevantOnly = this.relevantOnly): ConfigGroup[] {
    const q = filter.trim().toLowerCase();
    const out: ConfigGroup[] = [];
    for (const o of this.options) {
      if (q && !stripPobText(`${o.section ?? ""} ${configLabel(o.section ?? "")} ${o.group ?? ""} ${configLabel(o.group ?? "")} ${o.label ?? ""} ${configLabel(o.label ?? "")} ${o.var}`).toLowerCase().includes(q)) continue;
      // Hide options PoB would hide for this build, but never hide one the user changed.
      if (relevantOnly && !q && this.visibility && !this.visibility[o.var] && !isChanged(o, this.config[o.var])) continue;
      const name = o.section ?? m.config_section_general();
      let s = out.find((x) => x.name === name);
      if (!s) out.push((s = { name, key: sectionKey(o.section ?? "General"), items: [] }));
      s.items.push(o);
    }
    for (const s of out) s.items = [...s.items.filter((o) => !o.group), ...s.items.filter((o) => o.group)];
    return out;
  }

  set(o: ConfigOption, value: unknown) {
    build.run(() => engine.setConfig(o.var, value));
  }

  setRewards(taken: string) {
    build.run(() => engine.setCampaignRewards(taken));
  }

  private loadOptions(current: string) {
    if (this.optionsGame === current) return;
    this.optionsGame = current;
    engine
      .listConfigOptions()
      .then((r) => {
        if (this.optionsGame !== current) return;
        this.options = r.options;
        this.register(r.options);
      })
      .catch(() => (this.optionsGame = ""));
  }

  private load(key: string) {
    if (this.key === key) return;
    this.key = key;
    const seq = ++this.seq;
    engine
      .getConfig()
      .then((r) => {
        if (seq !== this.seq) return;
        this.config = r.config;
        this.placeholder = r.placeholder;
        this.sets = r.sets;
        this.loaded = true;
      })
      .catch(() => {
        if (seq === this.seq) this.key = "";
      });
    engine
      .getCustomMods()
      .then((r) => seq === this.seq && (this.customBlocks = r.blocks))
      .catch(() => seq === this.seq && (this.customBlocks = []));
    engine
      .getCampaignRewards()
      .then((r) => seq === this.seq && (this.rewards = r))
      .catch(() => seq === this.seq && (this.rewards = null));
    engine
      .configVisibility()
      .then((r) => {
        if (seq !== this.seq) return;
        this.visibility = r.visibility;
        this.lists = r.lists;
      })
      .catch(() => seq === this.seq && (this.visibility = null));
  }

  private register(options: ConfigOption[]) {
    const seen = new Map<string, string>();
    for (const o of options) {
      const key = sectionKey(o.section ?? "General");
      if (!seen.has(key)) seen.set(key, o.section ? stripPobText(configLabel(o.section)) : m.config_section_general());
    }
    moduleRegistry.set("config", [
      { id: "config.controls", title: m.layout_config_sets() },
      { id: "config.custom", title: m.config_custom_mods() },
      ...(game.current === "poe2" ? [{ id: "config.rewards", title: m.config_rewards() }] : []),
      ...[...seen].map(([key, title]) => ({ id: `config.${key}`, title })),
    ]);
  }
}

export const configData = new ConfigData();
