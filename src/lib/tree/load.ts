import { readTreeJson } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { treeArt } from "$lib/state/tree-art.svelte";
import { AssetStore } from "./assets";
import { parseTree, type TreeModel } from "./model";

export interface LoadedTree {
  model: TreeModel;
  assets: AssetStore | null;
}

let lastModel: { version: string; model: Promise<TreeModel> } | null = null;
let last: { key: string; tree: Promise<LoadedTree> } | null = null;
let unsubArt: (() => void) | null = null;

function loadModel(version: string): Promise<TreeModel> {
  if (lastModel?.version !== version) {
    const model = readTreeJson(version).then((json) => parseTree(version, json));
    const entry = { version, model };
    model.catch(() => {
      if (lastModel === entry) lastModel = null;
    });
    lastModel = entry;
  }
  return lastModel.model;
}

export function loadTree(version: string): Promise<LoadedTree> {
  const key = `${version}#${treeArt.generation}`;
  if (last?.key !== key) {
    const prev = last;
    unsubArt?.();
    unsubArt = null;
    const tree = Promise.all([loadModel(version), loadArt(version)]).then(([model, assets]) => ({ model, assets }));
    const entry = { key, tree };
    if (prev) {
      prev.tree.then((t) => t.assets?.dispose()).catch(() => {});
    }
    tree.catch(() => {
      if (last === entry) last = null;
    });
    last = entry;
  }
  return last.tree;
}

// pob-sync builds sprite sheets for the newest tree only.
async function loadArt(version: string): Promise<AssetStore | null> {
  void treeArt.init();
  const latest = build.meta?.latestTreeVersion;
  const store = (await AssetStore.load(version)) ?? (latest && latest !== version ? await AssetStore.load(latest) : null);
  if (store) {
    unsubArt?.();
    unsubArt = treeArt.onReady(() => store.retryFailed());
  }
  return store;
}

export function warmTreeArt(model: TreeModel, store: AssetStore, className?: string | null, ascendancy?: string | null) {
  const scale = 0.13;
  const dpr = window.devicePixelRatio || 1;
  const px = (half: number) => 2 * half * scale * dpr;
  store.prefetch("Background2", false, 100 * dpr);
  const cls = model.classes.find((c) => c.name === className) ?? model.classes.find((c) => c.startNode != null);
  if (cls) {
    const ascBg = ascendancy && cls.hubAsc ? cls.ascendancies.find((a) => a.name === ascendancy)?.bg : null;
    if (ascBg ?? cls.bg) store.prefetch(ascBg ?? cls.bg, false, px(cls.bgHalf));
    if (cls.activeHalf > 0) store.prefetch("BGTreeActive", false, px(cls.activeHalf));
    if (cls.ringHalf > 0) store.prefetch("BGTree", false, px(cls.ringHalf));
  }
  const seen = new Set<string>();
  for (const n of model.nodes.values()) {
    if (n.hidden || n.kind === "classStart" || n.kind === "onlyImage" || n.kind === "ascStart") continue;
    if (n.size.base > 0 && n.icon) {
      for (const off of [true, false]) {
        const r = store.rect(n.icon, off);
        if (r && !seen.has(r.file)) {
          seen.add(r.file);
          store.prefetch(n.icon, off, px(n.size.base));
        }
      }
    }
    if (n.size.overlay > 0 && n.overlay?.unalloc) {
      const r = store.rect(n.overlay.unalloc, false);
      if (r && !seen.has(r.file)) {
        seen.add(r.file);
        store.prefetch(n.overlay.unalloc, false, px(n.size.overlay));
      }
    }
    if (seen.size >= 8) break;
  }
}
