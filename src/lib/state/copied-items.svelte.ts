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
};

type Status = { watching: boolean; items: CopiedItem[]; error: string | null };

// Only the main window asks PoB to validate clipboard candidates.
class CopiedItems {
  watching = $state(false);
  items = $state.raw<CopiedItem[]>([]);
  error = $state<string | null>(null);

  constructor() {
    void listen<Status>("copied-items", (e) => this.apply(e.payload));
    void invoke<Status>("copied_items").then((s) => this.apply(s), () => {});
    if (IS_MAIN_WINDOW) void listen<string>("copied-items:candidate", (e) => void this.consider(e.payload));
  }

  private apply(s: Status) {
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

  private async consider(copied: string) {
    const generation = build.info?.generation;
    if (generation == null) return;
    try {
      const english = await gameLocale.translateClipboardToEnglish(copied);
      const { raw } = await engine.prepareItemPreview(english, generation, true);
      if (raw) this.apply(await invoke<Status>("copied_items_add", { copied, text: raw }));
    } catch {
      // Not an item PoB can read.
    }
  }
}

export const copiedItems = new CopiedItems();
