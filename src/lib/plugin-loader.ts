import { invoke } from "@tauri-apps/api/core";
import { registerPlugin, type PluginDef } from "$lib/view-registry";

const found = import.meta.glob<{ default: PluginDef }>("/plugins/*/src/index.ts", { eager: true });

for (const [path, mod] of Object.entries(found)) {
  const folder = path.split("/")[2];
  try {
    if (mod.default?.id !== folder) throw new Error(`its id must be its folder name, "${folder}"`);
    registerPlugin(mod.default);
  } catch (e) {
    const message = `plugin ${path} not loaded: ${e instanceof Error ? e.message : String(e)}`;
    console.error(message);
    void invoke("log_frontend", { level: "error", message }).catch(() => {});
  }
}
