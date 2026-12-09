import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { OVERLAY_KIND, TAB_PAGE, TAB_SIDEBAR, TAB_VIEW, type OverlayKind } from "$lib/window";

export interface OverlayConfig {
  open: boolean;
  alwaysOnTop: boolean;
  clickThrough: boolean;
  opacity: number;
}

export interface OverlayHotkeys {
  clickThrough: string | null;
  toggleGear: string | null;
  toggleSkills: string | null;
}

export type HotkeyAction = keyof OverlayHotkeys;

export interface HotkeyErrors {
  clickThrough: string | null;
  toggleGear: string | null;
  toggleSkills: string | null;
}

export interface OverlaySnapshot {
  hotkey: string | null;
  hotkeys: OverlayHotkeys;
  hotkeyErrors: HotkeyErrors;
  overlays: Record<string, OverlayConfig>;
}

export const DEFAULT_OVERLAY_HOTKEYS: OverlayHotkeys = {
  clickThrough: "CommandOrControl+Shift+O",
  toggleGear: null,
  toggleSkills: null,
};

type Bounds = { x: number; y: number; width: number; height: number };
type SavedPrefs = { alwaysOnTop: boolean; opacity: number };

const boundsKey = (kind: OverlayKind) => `pob-redux:overlay-window:${kind}`;
const prefsKey = (kind: OverlayKind) => `pob-redux:overlay-prefs:${kind}`;
const HOTKEYS_KEY = "pob-redux:overlay-hotkeys";

function defaultConfig(kind: OverlayKind): OverlayConfig {
  const prefs = loadPrefs(kind);
  return {
    open: false,
    alwaysOnTop: prefs.alwaysOnTop,
    clickThrough: false,
    opacity: prefs.opacity,
  };
}

function loadPrefs(kind: OverlayKind): SavedPrefs {
  try {
    const raw = JSON.parse(localStorage.getItem(prefsKey(kind)) ?? "null");
    if (raw && typeof raw === "object") {
      return {
        alwaysOnTop: typeof raw.alwaysOnTop === "boolean" ? raw.alwaysOnTop : true,
        opacity: typeof raw.opacity === "number" && Number.isFinite(raw.opacity) ? Math.max(0.35, Math.min(1, raw.opacity)) : 0.92,
      };
    }
  } catch {}
  return { alwaysOnTop: true, opacity: 0.92 };
}

function savePrefs(kind: OverlayKind, prefs: SavedPrefs) {
  try {
    localStorage.setItem(prefsKey(kind), JSON.stringify(prefs));
  } catch {}
}

function normKey(v: unknown, fallback: string | null): string | null {
  if (v === null) return null;
  if (typeof v === "string") {
    const t = v.trim();
    return t ? t : null;
  }
  return fallback;
}

function loadHotkeys(): OverlayHotkeys {
  try {
    const raw = JSON.parse(localStorage.getItem(HOTKEYS_KEY) ?? "null");
    if (raw && typeof raw === "object") {
      return {
        clickThrough: normKey(raw.clickThrough, DEFAULT_OVERLAY_HOTKEYS.clickThrough),
        toggleGear: normKey(raw.toggleGear, DEFAULT_OVERLAY_HOTKEYS.toggleGear),
        toggleSkills: normKey(raw.toggleSkills, DEFAULT_OVERLAY_HOTKEYS.toggleSkills),
      };
    }
  } catch {}
  return { ...DEFAULT_OVERLAY_HOTKEYS };
}

function saveHotkeys(hotkeys: OverlayHotkeys) {
  try {
    localStorage.setItem(HOTKEYS_KEY, JSON.stringify(hotkeys));
  } catch {}
}

function savedBounds(kind: OverlayKind): Bounds | null {
  try {
    const b = JSON.parse(localStorage.getItem(boundsKey(kind)) ?? "null");
    return b && [b.x, b.y, b.width, b.height].every(Number.isFinite) ? b : null;
  } catch {
    return null;
  }
}

export async function rememberOverlayBounds(kind: OverlayKind | null = OVERLAY_KIND) {
  if (!kind) return;
  const win = getCurrentWindow();
  if (await win.isMaximized().catch(() => true)) return;
  try {
    const f = await win.scaleFactor();
    const pos = (await win.outerPosition()).toLogical(f);
    const size = (await win.innerSize()).toLogical(f);
    localStorage.setItem(boundsKey(kind), JSON.stringify({ x: pos.x, y: pos.y, width: size.width, height: size.height }));
  } catch {}
}

class OverlaysStore {
  configs = $state<Record<OverlayKind, OverlayConfig>>({
    gear: defaultConfig("gear"),
    skills: defaultConfig("skills"),
  });
  hotkey = $state<string | null>(null);
  hotkeys = $state<OverlayHotkeys>(loadHotkeys());
  hotkeyErrors = $state<HotkeyErrors>({ clickThrough: null, toggleGear: null, toggleSkills: null });
  private started = false;

  get hotkeysChanged() {
    return (
      this.hotkeys.clickThrough !== DEFAULT_OVERLAY_HOTKEYS.clickThrough ||
      this.hotkeys.toggleGear !== DEFAULT_OVERLAY_HOTKEYS.toggleGear ||
      this.hotkeys.toggleSkills !== DEFAULT_OVERLAY_HOTKEYS.toggleSkills
    );
  }

  private apply(snap: OverlaySnapshot | null | undefined) {
    if (!snap) return;
    this.hotkey = snap.hotkey;
    if (snap.hotkeys) this.hotkeys = snap.hotkeys;
    if (snap.hotkeyErrors) this.hotkeyErrors = snap.hotkeyErrors;
    const next = { ...this.configs };
    for (const kind of ["gear", "skills"] as const) {
      const incoming = snap.overlays?.[kind];
      if (incoming) next[kind] = incoming;
    }
    this.configs = next;
  }

  init() {
    if (this.started) return;
    this.started = true;
    const isMain = !OVERLAY_KIND && !TAB_VIEW && !TAB_PAGE && !TAB_SIDEBAR;
    if (isMain) {
      const saved = loadHotkeys();
      this.hotkeys = saved;
      void invoke<OverlaySnapshot>("overlay_hotkeys_set", { hotkeys: saved })
        .then((snap) => this.apply(snap))
        .catch(() => {});
      void listen<OverlayKind>("overlay-window:toggle", (e) => {
        const kind = e.payload;
        if (kind !== "gear" && kind !== "skills") return;
        if (this.isOpen(kind)) void this.close(kind);
        else void this.open(kind);
      });
    } else {
      void invoke<OverlaySnapshot>("overlay_window_state")
        .then((snap) => this.apply(snap))
        .catch(() => {});
    }
    void listen<OverlaySnapshot>("overlay-window:state", (e) => this.apply(e.payload));
  }

  isOpen(kind: OverlayKind) {
    return this.configs[kind].open;
  }

  async open(kind: OverlayKind, atCursor = false) {
    const prefs = loadPrefs(kind);
    const snap = await invoke<OverlaySnapshot>("overlay_window_open", {
      kind,
      bounds: savedBounds(kind),
      atCursor,
      alwaysOnTop: prefs.alwaysOnTop,
      opacity: prefs.opacity,
    }).catch(() => null);
    this.apply(snap);
  }

  async close(kind: OverlayKind) {
    await invoke("overlay_window_close", { kind }).catch(() => {});
  }

  async setAlwaysOnTop(kind: OverlayKind, alwaysOnTop: boolean) {
    savePrefs(kind, { alwaysOnTop, opacity: this.configs[kind].opacity });
    const snap = await invoke<OverlaySnapshot>("overlay_window_update", { kind, alwaysOnTop }).catch(() => null);
    this.apply(snap);
  }

  async setClickThrough(kind: OverlayKind, clickThrough: boolean) {
    const snap = await invoke<OverlaySnapshot>("overlay_window_update", { kind, clickThrough }).catch(() => null);
    this.apply(snap);
  }

  async setOpacity(kind: OverlayKind, opacity: number) {
    const clamped = Math.max(0.35, Math.min(1, Math.round(opacity * 100) / 100));
    this.configs = { ...this.configs, [kind]: { ...this.configs[kind], opacity: clamped } };
    savePrefs(kind, { alwaysOnTop: this.configs[kind].alwaysOnTop, opacity: clamped });
    const snap = await invoke<OverlaySnapshot>("overlay_window_update", { kind, opacity: clamped }).catch(() => null);
    this.apply(snap);
  }

  async setHotkey(action: HotkeyAction, value: string | null) {
    const next: OverlayHotkeys = { ...this.hotkeys, [action]: value };
    this.hotkeys = next;
    saveHotkeys(next);
    const snap = await invoke<OverlaySnapshot>("overlay_hotkeys_set", { hotkeys: next }).catch(() => null);
    this.apply(snap);
  }

  async resetHotkeys() {
    const next: OverlayHotkeys = { ...DEFAULT_OVERLAY_HOTKEYS };
    this.hotkeys = next;
    saveHotkeys(next);
    const snap = await invoke<OverlaySnapshot>("overlay_hotkeys_set", { hotkeys: next }).catch(() => null);
    this.apply(snap);
  }
}

export const overlays = new OverlaysStore();
