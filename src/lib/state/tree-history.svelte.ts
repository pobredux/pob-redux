import type { BuildInfo, Sidebar, SpecInfo, TreeState } from "$lib/engine.svelte";
import { weaponSetMap } from "$lib/tree/art";
import { captureSidebarStats, diffTreeChange, pushTreeHistory, type TreeHistoryEntry, type TreeSnapshot } from "$lib/tree/history";

/**
 * Session passive-tree change history, kept outside TreeView so tab switches
 * do not wipe it and edits made by the assistant on other tabs are recorded.
 */
class TreeHistoryStore {
  entries = $state.raw<TreeHistoryEntry[]>([]);
  private prevSnap: TreeSnapshot | null = null;
  private seq = 0;
  private kindsByVersion = new Map<string, Map<number, string>>();
  private activeVersion = "";

  registerNodeKinds(treeVersion: string, kinds: Map<number, string>) {
    if (!this.kindsByVersion.has(treeVersion)) {
      this.kindsByVersion.set(treeVersion, kinds);
    }
    this.activeVersion = treeVersion;
  }

  private kindOf = (id: number): string | undefined => {
    return this.kindsByVersion.get(this.activeVersion)?.get(id);
  };

  observe(info: BuildInfo, tree: TreeState, sidebar: Sidebar | null, specs: SpecInfo[]) {
    this.activeVersion = tree.treeVersion;
    const activeSpecIndex = specs.find((s) => s.active)?.index ?? 0;
    // Key by build generation (unchanged on Save / Save As), active spec, and tree version.
    const key = `${info.generation}|${activeSpecIndex}|${tree.treeVersion}`;
    const snap: TreeSnapshot = {
      key,
      allocated: new Set(tree.allocatedNodes),
      weaponSets: weaponSetMap(tree),
      stats: captureSidebarStats(sidebar?.rows),
    };
    const res = diffTreeChange(this.prevSnap, snap, () => ++this.seq, this.kindOf);
    this.prevSnap = snap;
    if (res.reset) {
      this.entries = [];
    } else if (res.entries.length > 0) {
      let next = this.entries;
      for (const entry of res.entries) next = pushTreeHistory(next, entry);
      this.entries = next;
    }
  }

  clear() {
    this.entries = [];
  }

  reset() {
    this.prevSnap = null;
    this.entries = [];
  }
}

export const treeHistory = new TreeHistoryStore();
