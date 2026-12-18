import { untrack } from "svelte";
import { engine, type LoadoutKind, type LoadoutTable } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";

export type LoadoutTab = "trees" | LoadoutKind;

class Loadouts {
  dialog = $state<LoadoutTab | null>(null);
  table = $state.raw<LoadoutTable | null>(null);

  readonly open = $derived(this.table?.trees.find((t) => t.active));

  private key = "";

  use() {
    $effect(() => {
      const key = `${build.info?.generation}:${build.rev}`;
      if (build.loaded) untrack(() => void this.load(key));
    });
  }

  private async load(key: string) {
    if (key === this.key) return;
    this.key = key;
    const table = await engine.loadoutTable().catch(() => null);
    if (key === this.key) this.table = table;
  }
}

export const loadouts = new Loadouts();
