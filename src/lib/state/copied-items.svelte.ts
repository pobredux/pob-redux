import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { engine } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { gameLocale } from "$lib/state/game-locale.svelte";
import { IS_MAIN_WINDOW } from "$lib/window";

export type CopiedItem = {
  id: number;
  // The preview and assistant need PoB's English text.
  text: string;
  rarity: string | null;
  name: string;
  base: string | null;
  itemLevel: number | null;
  advanced: boolean;
  kind: "pob" | "game";
  stack: number | null;
};

type Status = { epoch: number; watching: boolean; items: CopiedItem[]; error: string | null };
type Candidate = { epoch: number; copied: string };

// Only the main window asks PoB to validate clipboard candidates.
class CopiedItems {
  private epoch = 0;
  watching = $state(false);
  items = $state.raw<CopiedItem[]>([]);
  error = $state<string | null>(null);

  constructor() {
    void listen<Status>("copied-items", (e) => this.apply(e.payload));
    void invoke<Status>("copied_items").then((s) => this.apply(s), () => {});
    if (IS_MAIN_WINDOW) void listen<Candidate>("copied-items:candidate", (e) => void this.consider(e.payload));
  }

  private apply(s: Status) {
    if (s.epoch < this.epoch) return;
    this.epoch = s.epoch;
    this.watching = s.watching;
    this.items = s.items;
    this.error = s.error;
  }

  async toggle() {
    this.apply(await invoke<Status>("copied_items_watch", { on: !this.watching }));
  }

  async remove(id?: number) {
    this.apply(await invoke<Status>("copied_items_remove", { id }));
  }

  private async consider({ epoch, copied }: Candidate) {
    if (epoch < this.epoch) return;
    const generation = build.info?.generation;
    if (generation == null) return;
    try {
      const english = await gameLocale.translateClipboardToEnglish(copied);
      if (epoch < this.epoch) return;
      const raw = await engine.prepareItemPreview(english, generation, true).then((p) => p.raw, () => undefined);
      if (epoch < this.epoch) return;
      // The backend keeps text PoB cannot read only when it is a game item it knows by name.
      if (raw) this.apply(await invoke<Status>("copied_items_add", { epoch, copied, text: raw }));
      else this.apply(await invoke<Status>("copied_items_add_game", { epoch, copied, text: english }));
    } catch {
      // Neither an item PoB can read nor a known game item.
    }
  }
}

export const copiedItems = new CopiedItems();
