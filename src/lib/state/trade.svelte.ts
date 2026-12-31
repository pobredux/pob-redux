import { invoke } from "@tauri-apps/api/core";
import { openUrl, type TradeResult, type TradeSort } from "$lib/engine.svelte";

const KEY = "pob-redux:trade-window";

export interface TraderFilter {
  tradeId: string;
  value: string;
}

export interface TraderRowSaved {
  url: string;
  error: string | null;
  hint: string | null;
  signIn: boolean;
  linkOpen: boolean;
  results: TradeResult[] | null;
  picked: number;
  more: boolean;
  collapsed: boolean;
  open: number | null;
  equipSlot: string | null;
  nodeId: number | null;
  ringSlot: string | null;
  allMods: boolean;
  filtersOpen: boolean;
  required: TraderFilter[];
  blocked: TraderFilter[];
}

export interface TraderSessionSnapshot {
  rev: number;
  sort: TradeSort;
  weights: string;
  before: Record<string, number | null> | null;
  rows: Record<string, TraderRowSaved>;
}

class TraderSession {
  private byKey = new Map<string, TraderSessionSnapshot>();
  private scope = "";

  get(scope: string, key: string): TraderSessionSnapshot | undefined {
    if (this.scope !== scope) return undefined;
    return this.byKey.get(key);
  }

  set(scope: string, key: string, snapshot: TraderSessionSnapshot) {
    if (this.scope !== scope) {
      this.byKey.clear();
      this.scope = scope;
    }
    this.byKey.set(key, snapshot);
  }
}

export const traderSession = new TraderSession();

class TradeWindow {
  inApp = $state(false);

  constructor() {
    try {
      this.inApp = localStorage.getItem(KEY) === "1";
    } catch {}
  }

  setInApp(on: boolean) {
    this.inApp = on;
    try {
      localStorage.setItem(KEY, on ? "1" : "0");
    } catch {}
  }

  /** Opens a trade search in the app's trade window, or the browser when that is off or fails. */
  async open(url: string) {
    if (this.inApp) {
      try {
        await invoke("trade_window_open", { url });
        return;
      } catch (e) {
        console.warn("trade window:", e);
      }
    }
    await openUrl(url);
  }
}

export const tradeWindow = new TradeWindow();
