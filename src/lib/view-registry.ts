import type { Component } from "svelte";
import type { IconName } from "$lib/components/Icon.svelte";
import type { Game } from "$lib/state/game.svelte";
import { m } from "$lib/paraglide/messages";

export const CORE_VIEWS = ["overview", "tree", "skills", "items", "calcs", "config", "notes", "party", "tools", "compare"] as const;
export type CoreView = (typeof CORE_VIEWS)[number];

export type ViewDef = {
  id: string;
  label: () => string;
  /** The English name the assistant reads. */
  name: string;
  icon: IconName;
  /** Mod+<key> opens it; empty for none. */
  key: string;
  minWidth: number;
  needsBuild: boolean;
  games: readonly Game[] | null;
  plugin: string | null;
  /** Null for core views, which ViewHost renders itself. */
  component: (() => Promise<{ default: Component }>) | null;
};

export type PluginView = {
  id: string;
  label: () => string;
  name: string;
  icon: IconName;
  minWidth?: number;
  needsBuild?: boolean;
  games?: readonly Game[];
  component: () => Promise<{ default: Component }>;
};

export type PluginFile = { hash: string; size: number };

/** Written by the plugin's own data script; the app downloads the open game's files when the plugin is on. */
export type PluginData = Partial<Record<Game, Record<string, PluginFile>>>;

export type PluginDef = {
  id: string;
  name: () => string;
  description: () => string;
  author: string;
  games: readonly Game[];
  views?: PluginView[];
  data?: PluginData;
  communitySources?: CommunitySource[];
};

export type CommunitySource = {
  id: string;
  game?: Game;
  label: () => string;
  component: () => Promise<{ default: Component<{ source: string }> }>;
};

const core = (id: CoreView, label: () => string, name: string, icon: IconName, key: string, minWidth: number): ViewDef => ({
  id,
  label,
  name,
  icon,
  key,
  minWidth,
  needsBuild: true,
  games: null,
  plugin: null,
  component: null,
});

const all: ViewDef[] = [
  core("overview", () => m.view_overview(), "Overview", "squares-four", "1", 420),
  core("tree", () => m.view_tree(), "Tree", "graph", "2", 360),
  core("skills", () => m.view_skills(), "Skills", "diamonds-four", "3", 560),
  core("items", () => m.view_items(), "Items", "sword", "4", 720),
  core("calcs", () => m.view_calcs(), "Calcs", "calculator", "5", 480),
  core("config", () => m.view_config(), "Config", "sliders-horizontal", "6", 400),
  core("notes", () => m.view_notes(), "Notes", "note-pencil", "7", 320),
  core("party", () => m.view_party(), "Party", "users-three", "8", 480),
  core("tools", () => m.view_tools(), "Tools", "wrench", "9", 760),
  core("compare", () => m.view_compare(), "Compare", "scales", "", 560),
];
const plugins: PluginDef[] = [];

/** Ids become window labels (`tab-<id>`), event prefixes and folder names; the Rust side checks the same rule. */
export function validId(id: string) {
  return /^[a-z][a-z0-9-]{1,39}$/.test(id) && !id.startsWith("page-") && id !== "sidebar" && id !== "import";
}

export function registerPlugin(def: PluginDef) {
  if (!validId(def.id)) throw new Error(`"${def.id}" is not a valid plugin id`);
  if (plugins.some((p) => p.id === def.id)) throw new Error(`two plugins use the id "${def.id}"`);
  if (!def.author?.trim()) throw new Error(`plugin ${def.id}: author is required`);
  if (!def.games?.length || def.games.some((g) => g !== "poe1" && g !== "poe2")) throw new Error(`plugin ${def.id}: games must list poe1, poe2 or both`);
  const views = def.views ?? [];
  const sources = def.communitySources ?? [];
  for (const s of sources) {
    if (!validId(s.id) || sources.filter((other) => other.id === s.id).length > 1) throw new Error(`plugin ${def.id}: invalid or duplicate Community source id ${s.id}`);
    if (s.game && !def.games.includes(s.game)) throw new Error(`plugin ${def.id}: Community source ${s.id} uses an unsupported game`);
  }
  for (const v of views) {
    if (!validId(v.id)) throw new Error(`plugin ${def.id}: "${v.id}" is not a valid view id`);
    if (all.some((d) => d.id === v.id) || views.filter((o) => o.id === v.id).length > 1) throw new Error(`plugin ${def.id}: view id "${v.id}" is taken`);
  }
  plugins.push(def);
  for (const v of views) {
    all.push({
      id: v.id,
      label: v.label,
      name: v.name,
      icon: v.icon,
      key: "",
      minWidth: v.minWidth ?? 480,
      needsBuild: v.needsBuild ?? true,
      games: def.games.filter((g) => !v.games || v.games.includes(g)),
      plugin: def.id,
      component: v.component,
    });
  }
}

export const pluginList = (): readonly PluginDef[] => plugins;

/** Every registered view, whether or not its plugin is on or it runs in the open game. */
export const viewDefs = (): readonly ViewDef[] => all;

export const viewDef = (id: string): ViewDef | null => all.find((v) => v.id === id) ?? null;

export const viewName = (id: string) => (id === "import" ? "Builds" : (viewDef(id)?.name ?? id));
