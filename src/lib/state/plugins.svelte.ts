import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { build } from "$lib/state/build.svelte";
import { game, type Game } from "$lib/state/game.svelte";
import { pluginList, viewDef, viewDefs, type ViewDef } from "$lib/view-registry";

export type DataState = "none" | "checking" | "downloading" | "ready" | "failed";

export interface DataStatus {
  plugin: string;
  game: Game;
  state: DataState;
  done: number;
  total: number;
  error: string | null;
}

const filesFor = (id: string) => {
  const files = pluginList().find((p) => p.id === id)?.data?.[game.current];
  return files && Object.keys(files).length ? files : null;
};

class PluginStore {
  enabled = $state<string[]>([]);
  private statuses = $state<Record<string, DataStatus>>({});
  private started = false;

  async init() {
    if (this.started || !pluginList().length) return;
    this.started = true;
    await listen("plugins:changed", () => void this.load());
    await listen<DataStatus>("plugins:data", (e) => this.record(e.payload));
    await this.load();
  }

  private async load() {
    this.enabled = await invoke<string[]>("plugins_enabled").catch(() => this.enabled);
  }

  private record(s: DataStatus) {
    this.statuses[`${s.plugin}:${s.game}`] = s;
  }

  on(id: string) {
    return this.enabled.includes(id);
  }

  async set(id: string, on: boolean) {
    await invoke("plugins_set_enabled", { id, enabled: on });
    await this.load();
    if (on) await this.ensure(id);
  }

  /** The download of the open game's files, or null when the plugin has none for it. */
  data(id: string): DataStatus | null {
    return filesFor(id) ? (this.statuses[`${id}:${game.current}`] ?? null) : null;
  }

  ready(id: string) {
    if (!filesFor(id)) return true;
    const state = this.statuses[`${id}:${game.current}`]?.state;
    return state === "ready" || state === "none";
  }

  async ensure(id: string) {
    const def = pluginList().find((p) => p.id === id);
    if (!def?.data || !filesFor(id) || !this.on(id)) return;
    const state = this.data(id)?.state;
    if (state === "ready" || state === "checking" || state === "downloading" || state === "failed") return;
    const current = game.current;
    try {
      this.record(await invoke<DataStatus>("plugin_data_ensure", { plugin: id, data: def.data }));
    } catch (e) {
      this.record({ plugin: id, game: current, state: "failed", done: 0, total: 0, error: String(e) });
    }
  }

  retry(id: string) {
    delete this.statuses[`${id}:${game.current}`];
    return this.ensure(id);
  }
}

export const plugins = new PluginStore();

/** The view exists in the open game and its plugin, if any, is on. */
export function viewShown(id: string) {
  const def = viewDef(id);
  return !!def && (!def.games || def.games.includes(game.current)) && (!def.plugin || plugins.on(def.plugin));
}

/** Views of the plugins that are on in the open game; Tools shows each as a sub-tab. */
export function pluginTools(): ViewDef[] {
  return viewDefs().filter((v) => v.plugin && viewShown(v.id));
}

/** The view can open now: shown, and a build is loaded unless the view works without one. */
export function viewUsable(id: string) {
  if (id === "import") return true;
  const def = viewDef(id);
  if (!def || !viewShown(id)) return false;
  if (build.loaded || !def.needsBuild) return true;
  return id === "tools" && pluginTools().some((v) => !v.needsBuild);
}
