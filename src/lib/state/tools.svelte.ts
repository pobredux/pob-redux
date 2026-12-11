import { build } from "$lib/state/build.svelte";
import { pluginTools } from "$lib/state/plugins.svelte";

export type ToolTab = "optimise" | "regex" | (string & {});

const KEY = "pob-redux:tools-tab";

class ToolsStore {
  tab = $state<ToolTab>(localStorage.getItem(KEY) ?? "optimise");

  open(tab: ToolTab) {
    this.tab = tab;
    try {
      localStorage.setItem(KEY, tab);
    } catch {}
  }
}

export const tools = new ToolsStore();

/** The sub-tab Tools shows: the chosen one when it can open, else the first that can. */
export function activeTool(): ToolTab {
  const usable: ToolTab[] = [
    ...(build.loaded ? ["optimise", "regex"] : []),
    ...pluginTools()
      .filter((v) => build.loaded || !v.needsBuild)
      .map((v) => v.id),
  ];
  return usable.includes(tools.tab) ? tools.tab : (usable[0] ?? "optimise");
}
