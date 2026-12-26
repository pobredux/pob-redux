import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { fetchBuildCode } from "$lib/engine.svelte";
import { creditFor } from "$lib/build-source";
import { build } from "$lib/state/build.svelte";
import { game } from "$lib/state/game.svelte";
import { m } from "$lib/paraglide/messages";

type Link = { game: "poe1" | "poe2"; url: string };

class LinkStore {
  private listening = false;
  /** macOS can report the launch link twice; the same link within this window is ignored. */
  private recent = new Map<string, number>();

  async init(): Promise<boolean> {
    if (!this.listening) {
      this.listening = true;
      await listen("open-link", () => void this.openPending());
    }
    return this.openPending();
  }

  async openPending(): Promise<boolean> {
    const link = await invoke<Link | null>("take_open_link").catch(() => null);
    if (!link) return false;
    const seen = this.recent.get(link.url);
    if (seen && Date.now() - seen < 10_000) return false;
    this.recent.set(link.url, Date.now());
    return this.open(link);
  }

  private async open(link: Link): Promise<boolean> {
    // switching game asks on its own
    if (link.game === game.current) {
      const ok = await build.confirmLoss(
        build.info?.unsaved
          ? {
              title: m.link_open_title(),
              message: m.link_open_message(),
              ok: m.link_open_ok(),
              cancel: m.link_open_cancel(),
            }
          : null,
      );
      if (!ok) return false;
    }
    try {
      const r = await fetchBuildCode(link.url);
      const loaded = await build.loadCode(r.code, undefined, false);
      if (loaded) {
        await build.credit(creditFor(link.url, { site: r.site }));
        build.say(m.link_opened({ site: r.site }));
      }
      return !!loaded;
    } catch (e) {
      build.error = m.link_failed({ error: String(e) });
      return false;
    }
  }
}

export const links = new LinkStore();
