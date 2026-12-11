import { build } from "$lib/state/build.svelte";
import { goTo } from "$lib/state/tabs.svelte";

const CLAIM_MS = 5000;

/** Settings and the command palette ask for a run; the tree view that owns the keys claims it. */
class TreeSpeed {
  pending = $state(false);
  private timer = 0;

  request() {
    if (!build.loaded) return;
    this.pending = true;
    goTo("tree");
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => (this.pending = false), CLAIM_MS);
  }

  claim(): boolean {
    if (!this.pending) return false;
    this.pending = false;
    clearTimeout(this.timer);
    return true;
  }
}

export const treeSpeed = new TreeSpeed();
