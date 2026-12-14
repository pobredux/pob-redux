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

const warmed = new WeakMap<AssetStore, string[]>();

export function warmedFiles(store: AssetStore): readonly string[] {
  return warmed.get(store) ?? [];
}

function scheduleIdle(fn: () => void) {
  const ric = (window as unknown as { requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number }).requestIdleCallback;
  if (typeof ric === "function") ric(fn, { timeout: 250 });
  else window.setTimeout(fn, 80);
}

function preloadQuiet(store: AssetStore, files: string[]) {
  let i = 0;
  const next = () => {
    if (store.isDisposed || i >= files.length) return;
    store.image(files[i++]!, true);
    if (i < files.length) scheduleIdle(next);
  };
  void treeArt.settled().then(() => {
    if (!store.isDisposed && files.length) scheduleIdle(next);
  });
}

export function warmTreeArt(model: TreeModel, store: AssetStore, className?: string | null, ascendancy?: string | null) {
  const scale = 0.13;
  const dpr = window.devicePixelRatio || 1;
  const px = (half: number) => 2 * half * scale * dpr;
  store.prefetch("Background2", false, 100 * dpr);
  const cls = model.classes.find((c) => c.name === className) ?? model.classes.find((c) => c.startNode != null);
  const bgFiles = new Set<string>();
  if (cls) {
    const ascBg = ascendancy && cls.hubAsc ? cls.ascendancies.find((a) => a.name === ascendancy)?.bg : null;
    const bgName = ascBg ?? cls.bg;
    if (bgName) {
      store.prefetch(bgName, false, px(cls.bgHalf));
      const r = store.rect(bgName, false);
      if (r) bgFiles.add(r.file);
    }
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
  if (warmed.has(store)) return;
  const sharp: string[] = [];
  for (const file of bgFiles) {
    const lod2 = store.manifest.lods?.[file]?.find((l) => l.scale === 2);
    if (lod2) sharp.push(lod2.file);
  }
  for (const file of seen) {
    const lod2 = store.manifest.lods?.[file]?.find((l) => l.scale === 2);
    if (lod2) sharp.push(lod2.file);
    sharp.push(file);
  }
  warmed.set(store, sharp);
  preloadQuiet(store, sharp);
}
