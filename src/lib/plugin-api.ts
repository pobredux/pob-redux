// The only app module a plugin under plugins/ may import; `bun run check:plugins` enforces it.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { chat } from "$lib/state/chat.svelte";
import { game, type Game } from "$lib/state/game.svelte";
import { pluginList, type PluginData, type PluginDef, type PluginFile, type PluginView } from "$lib/view-registry";

export { m } from "$lib/paraglide/messages";
export { default as Icon, type IconName } from "$lib/components/Icon.svelte";
export { default as ItemFrame } from "$lib/components/ItemFrame.svelte";
export type { TooltipLine } from "$lib/engine.svelte";
export { default as Kbd } from "$lib/components/Kbd.svelte";
export { default as MoreMenu, type MenuItem } from "$lib/components/MoreMenu.svelte";
export { default as TreeCanvas, type TreeGraph, type TreeLayers } from "$lib/components/TreeCanvas.svelte";
export { DrawList, cssColor, type CircleShape, type EdgePass, type Rect, type RGBA, type SpriteOpts } from "$lib/tree/gl";
export type { Arc } from "$lib/tree/model";
export { LINE } from "$lib/tree/art";
export { readText as readClipboard, writeText as writeClipboard } from "@tauri-apps/plugin-clipboard-manager";
export { isTextField, keycaps, modKey, osKeys } from "$lib/keys";
export { moduleScope } from "$lib/state/module-scope.svelte";
export { scrollHint } from "$lib/scroll-hint";
export { formatDate } from "$lib/i18n/format";
export { itemArtUrl } from "$lib/item-art";
export { openUrl };
export type { Game, PluginData, PluginDef, PluginFile, PluginView };

export function definePlugin(def: PluginDef): PluginDef {
  return def;
}

export const openBuild = {
  get loaded() {
    return build.loaded;
  },
  get blank() {
    return build.blank;
  },
  /** Changes whenever PoB recalculates the build. */
  get rev() {
    return build.rev;
  },
  get name(): string | null {
    return build.info?.name ?? null;
  },
};

export const currentGame = {
  get id(): Game {
    return game.current;
  },
};

export const assistant = {
  /** Opens the assistant with `prompt` in its input, for the user to send. */
  start(prompt: string) {
    chat.input = prompt;
    if (!chat.open) chat.toggle();
  },
};

export type LanStatus = {
  running: boolean;
  plugin: string | null;
  url: string | null;
  address: string | null;
  qrSvg: string | null;
  phones: number;
  paired: PairedPhone[];
  warnings: ("plain-http" | "public-network" | "address-changed")[];
};

export type PairedPhone = { id: string; name: string; paired: number; lastUsed: number };

/** Serves the plugin's `phone/` files to browsers on the local network; the app owns the server, its token and the read-only method list. */
export function lanServer(id: string) {
  return {
    start() {
      const all = pluginList().find((p) => p.id === id)?.data?.[game.current] ?? {};
      const files = Object.fromEntries(
        Object.entries(all)
          .filter(([rel]) => rel.startsWith("phone/"))
          .map(([rel, f]) => [rel.slice("phone/".length), f]),
      );
      return invoke<LanStatus>("lan_start", { plugin: id, files });
    },
    stop: () => invoke<LanStatus>("lan_stop"),
    status: () => invoke<LanStatus>("lan_status"),
    forget: (phone?: string) => invoke<LanStatus>("lan_forget", { id: phone ?? null }),
    listen: (handler: (s: LanStatus) => void): Promise<UnlistenFn> => listen<LanStatus>("lan:status", (e) => handler(e.payload)),
  };
}

/** The plugin's native commands (`Plugin::command` in Rust) and the events it emits with `Host::emit`. */
export function pluginHost(id: string) {
  const file = (rel: string): string | null => {
    const f = pluginList().find((p) => p.id === id)?.data?.[game.current]?.[rel];
    if (!f) return null;
    const dot = rel.lastIndexOf(".");
    return convertFileSrc(`${id}/${f.hash}.${dot < 0 ? "bin" : rel.slice(dot + 1)}`, "pobplugin");
  };
  return {
    invoke: <T>(command: string, args?: unknown) => invoke<T>("plugin_call", { plugin: id, command, args: args ?? null }),
    listen: <T>(event: string, handler: (payload: T) => void): Promise<UnlistenFn> => listen<T>(`${id}:${event}`, (e) => handler(e.payload)),
    /** A URL for one of the open game's files in the plugin's `data`, or null when it lists no such file. */
    file,
    async json<T>(rel: string): Promise<T> {
      const url = file(rel);
      if (!url) throw new Error(`${id} has no file ${rel} for ${game.current}`);
      const res = await fetch(url);
      if (!res.ok) throw new Error(`${rel}: ${res.status}`);
      return (await res.json()) as T;
    },
  };
}
