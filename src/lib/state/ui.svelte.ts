import { invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ItemDbName, WeaponSetMode } from "$lib/engine.svelte";
import { CURSORS, cursorValue } from "$lib/cursors";
import { renamedView } from "$lib/layout";
import { m } from "$lib/paraglide/messages";
import type { ToolTab } from "$lib/state/tools.svelte";
import { defaultAttrKeys, parseAttrKeys, withAttrKey, type Attribute, type AttrKeys } from "$lib/tree/attr-keys";

const KEY = "pob-redux:ui";
/** Must match the window's minimum size in tauri.conf.json. */
const LAYOUT_MIN_W = 1100;
const LAYOUT_MIN_H = 680;

export type Dock = "top" | "bottom";
export type Side = "left" | "right";
export const TREE_UNALLOC = ["show", "fade", "hide"] as const;
export type TreeUnalloc = (typeof TREE_UNALLOC)[number];
/** Something the command palette asked a view to show; the view clears it once shown. */
export type Jump =
  | { view: "tree"; node: number; name: string }
  | { view: "items"; item: number }
  | { view: "items"; slot: string; db?: ItemDbName }
  | { view: "items"; preview: string }
  | { view: "skills"; group: number }
  | { view: "config"; label: string }
  | { view: "calcs"; label: string }
  | { view: "tools"; tool: ToolTab; regex?: string };
export const THEMES = ["system", "dark", "light", "wraeclast", "abyss", "breach", "ritual", "delirium", "ezomyr", "harvest", "wildwood", "kingsmarch"] as const;
export type Theme = (typeof THEMES)[number];
export const SCALE_MIN = 0.75;
export const SCALE_MAX = 2;
export const SCALE_STEP = 0.1;
export const CONTRAST_MAX = 100;
export const FONTS = ["figtree", "system", "custom"] as const;
export type UiFont = (typeof FONTS)[number];
const SYSTEM_FONT = 'ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif';
const CUSTOM_FAMILY = "PoB Redux Custom";
const CUSTOM_FONT = `"${CUSTOM_FAMILY}", "Figtree", ${SYSTEM_FONT}`;
/** How far each grey may travel toward --fg-0 at full lift, so the ramp keeps its order. */
const CONTRAST_REACH = [0.8, 0.7, 0.65, 0.6];
/** What the OS asking for more contrast is worth, matching the old More step. */
const CONTRAST_SYSTEM = 25;
export const NOTE_COLOURS_MAX = 24;
export type NoteColour = { name: string; hex: string };

function parseNoteColours(raw: unknown): NoteColour[] {
  if (!Array.isArray(raw)) return [];
  return raw
    .filter((c): c is NoteColour => typeof c?.name === "string" && typeof c?.hex === "string" && /^[0-9a-fA-F]{6}$/.test(c.hex))
    .slice(0, NOTE_COLOURS_MAX)
    .map((c) => ({ name: c.name.slice(0, 40), hex: c.hex.toUpperCase() }));
}

export const AUTO_SAVE_MINUTES = [1, 2, 5, 10, 15, 30] as const;

class UiStore {
  private sidebarPref = $state(false);
  private sidebarAutoCollapsed = $state(false);
  treeBarDock = $state<Dock>("top");
  sidebarSide = $state<Side>("left");
  theme = $state<Theme>("system");
  contrastAuto = $state(true);
  contrastLevel = $state(0);
  scale = $state(1);
  scaleApplied = $state(1);
  treeWeaponSet = $state<WeaponSetMode>(0);
  treeStatDiff = $state(true);
  treeAscCentre = $state(true);
  treeGpu = $state(true);
  treeUnalloc = $state<TreeUnalloc>("show");
  treeAttrKeys = $state<AttrKeys>(defaultAttrKeys());
  gemValidOnly = $state(true);
  tabIcons = $state(false);
  customLayout = $state(false);
  snapDividers = $state(true);
  /** Tabs left out of the tab bar when custom layout is off. */
  hiddenTabs = $state<string[]>([]);
  startEmpty = $state(false);
  autoSave = $state(false);
  autoSaveMinutes = $state<number>(5);
  cursor = $state("system");
  font = $state<UiFont>("figtree");
  fontCopy = $state<string | null>(null);
  fontName = $state<string | null>(null);
  noteColours = $state<NoteColour[]>([]);
  fontError = $state<string | null>(null);
  private fontFace: FontFace | null = null;
  private fontFaceFile: string | null = null;
  paletteOpen = $state(false);
  newBuildOpen = $state(false);
  newBuildFolder = $state<string | null>(null);
  jump = $state<Jump | null>(null);
  notice = $state<{ id: number; text: string } | null>(null);
  private noticeSeq = 0;
  openFileAsked = $state(false);

  private systemLight = window.matchMedia("(prefers-color-scheme: light)");
  private systemContrast = window.matchMedia("(prefers-contrast: more)");

  constructor() {
    this.load();
    this.applyTheme();
    this.applyCursor();
    void this.applyFont();
    // Another window saved its settings: theme, scale and the rest follow in this one.
    window.addEventListener("storage", (e) => {
      if (e.key !== KEY) return;
      this.load();
      this.applyTheme();
      this.applyCursor();
      void this.applyFont();
      void this.applyScale();
    });
    this.systemLight.addEventListener("change", () => this.applyTheme());
    this.systemContrast.addEventListener("change", () => this.applyContrast());
    void this.applyScale();
    let timer = 0;
    const refit = () => {
      clearTimeout(timer);
      timer = window.setTimeout(() => void this.applyScale(), 120);
    };
    const win = getCurrentWindow();
    win.onResized(refit).catch(() => {});
    win.onScaleChanged(refit).catch(() => {});
  }

  private load() {
    try {
      const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
      if (typeof saved.sidebarCollapsed === "boolean") this.sidebarPref = saved.sidebarCollapsed;
      if (saved.treeBarDock === "top" || saved.treeBarDock === "bottom") this.treeBarDock = saved.treeBarDock;
      if (saved.sidebarSide === "left" || saved.sidebarSide === "right") this.sidebarSide = saved.sidebarSide;
      if ((THEMES as readonly string[]).includes(saved.theme)) this.theme = saved.theme;
      const named = typeof saved.contrast === "string" ? saved.contrast : null;
      if (typeof saved.contrastAuto === "boolean") this.contrastAuto = saved.contrastAuto;
      else if (named) this.contrastAuto = named === "system";
      if (typeof saved.contrastLevel === "number") this.contrastLevel = clampContrast(saved.contrastLevel);
      // The three steps this replaced, at the levels that reproduce them.
      else if (named) this.contrastLevel = named === "most" ? 40 : named === "more" ? CONTRAST_SYSTEM : 0;
      if (typeof saved.scale === "number") this.scale = clampScale(saved.scale);
      if (typeof saved.treeStatDiff === "boolean") this.treeStatDiff = saved.treeStatDiff;
      if (typeof saved.treeAscCentre === "boolean") this.treeAscCentre = saved.treeAscCentre;
      if (typeof saved.treeGpu === "boolean") this.treeGpu = saved.treeGpu;
      if ((TREE_UNALLOC as readonly string[]).includes(saved.treeUnalloc)) this.treeUnalloc = saved.treeUnalloc;
      this.treeAttrKeys = parseAttrKeys(saved.treeAttrKeys) ?? defaultAttrKeys();
      if (typeof saved.gemValidOnly === "boolean") this.gemValidOnly = saved.gemValidOnly;
      if (typeof saved.tabIcons === "boolean") this.tabIcons = saved.tabIcons;
      if (typeof saved.customLayout === "boolean") this.customLayout = saved.customLayout;
      if (typeof saved.snapDividers === "boolean") this.snapDividers = saved.snapDividers;
      if (Array.isArray(saved.hiddenTabs)) this.hiddenTabs = saved.hiddenTabs.map(renamedView).filter((v: unknown): v is string => typeof v === "string");
      if (typeof saved.startEmpty === "boolean") this.startEmpty = saved.startEmpty;
      if (typeof saved.autoSave === "boolean") this.autoSave = saved.autoSave;
      if ((AUTO_SAVE_MINUTES as readonly number[]).includes(saved.autoSaveMinutes)) this.autoSaveMinutes = saved.autoSaveMinutes;
      if (typeof saved.cursor === "string" && CURSORS.includes(saved.cursor)) this.cursor = saved.cursor;
      if ((FONTS as readonly string[]).includes(saved.font)) this.font = saved.font;
      this.fontCopy = typeof saved.fontCopy === "string" ? saved.fontCopy : null;
      this.fontName = typeof saved.fontName === "string" ? saved.fontName : null;
      this.noteColours = parseNoteColours(saved.noteColours);
    } catch {}
  }

  get sidebarCollapsed() {
    return this.sidebarPref || this.sidebarAutoCollapsed;
  }

  get sidebarHiddenByUser() {
    return this.sidebarPref;
  }

  get scaleLimited() {
    return this.scaleApplied < this.scale;
  }

  openNewBuild(folder?: string) {
    this.newBuildFolder = folder ?? null;
    this.newBuildOpen = true;
  }

  closeNewBuild() {
    this.newBuildOpen = false;
    this.newBuildFolder = null;
  }

  setSidebarAutoCollapsed(collapsed: boolean) {
    this.sidebarAutoCollapsed = collapsed && !this.sidebarPref;
  }

  toggleSidebar() {
    if (this.sidebarAutoCollapsed) {
      this.sidebarAutoCollapsed = false;
      this.sidebarPref = false;
    } else {
      this.sidebarPref = !this.sidebarPref;
    }
    this.save();
  }

  setTreeStatDiff(show: boolean) {
    this.treeStatDiff = show;
    this.save();
  }

  setTreeUnalloc(mode: TreeUnalloc) {
    this.treeUnalloc = mode;
    this.save();
  }

  setTreeAttrKey(attr: Attribute, slot: 0 | 1, key: string | null) {
    this.treeAttrKeys = withAttrKey(this.treeAttrKeys, attr, slot, key);
    this.save();
  }

  resetTreeAttrKeys() {
    this.treeAttrKeys = defaultAttrKeys();
    this.save();
  }

  setGemValidOnly(on: boolean) {
    this.gemValidOnly = on;
    this.save();
  }

  setTreeAscCentre(centre: boolean) {
    this.treeAscCentre = centre;
    this.save();
  }

  setTreeGpu(on: boolean) {
    this.treeGpu = on;
    this.save();
  }

  setTabIcons(always: boolean) {
    this.tabIcons = always;
    this.save();
  }

  setCustomLayout(on: boolean) {
    this.customLayout = on;
    this.save();
  }

  setSnapDividers(on: boolean) {
    this.snapDividers = on;
    this.save();
  }

  setTabHidden(id: string, hidden: boolean) {
    const rest = this.hiddenTabs.filter((t) => t !== id);
    this.hiddenTabs = hidden ? [...rest, id] : rest;
    this.save();
  }

  showAllTabs() {
    this.hiddenTabs = [];
    this.save();
  }

  setStartEmpty(empty: boolean) {
    this.startEmpty = empty;
    this.save();
  }

  setAutoSave(on: boolean, minutes = this.autoSaveMinutes) {
    this.autoSave = on;
    this.autoSaveMinutes = minutes;
    this.save();
  }

  setNoteColours(list: NoteColour[]) {
    this.noteColours = parseNoteColours(list);
    this.save();
  }

  setTreeBarDock(dock: Dock) {
    this.treeBarDock = dock;
    this.save();
  }

  setSidebarSide(side: Side) {
    this.sidebarSide = side;
    this.save();
  }

  setTheme(theme: Theme) {
    this.theme = theme;
    this.applyTheme();
    this.save();
  }

  /** The lift actually in force, which Auto takes from the OS. */
  get contrastEffective() {
    return this.contrastAuto ? (this.systemContrast.matches ? CONTRAST_SYSTEM : 0) : this.contrastLevel;
  }

  setContrastAuto(auto: boolean) {
    this.contrastAuto = auto;
    this.applyContrast();
    this.save();
  }

  setContrastLevel(level: number) {
    this.contrastLevel = clampContrast(level);
    this.applyContrast();
    this.save();
  }

  setScale(scale: number) {
    this.scale = clampScale(scale);
    void this.applyScale();
    this.save();
  }

  stepScale(direction: 1 | -1) {
    this.setScale(this.scale + direction * SCALE_STEP);
  }

  setCursor(id: string) {
    this.cursor = id === "system" || CURSORS.includes(id) ? id : "system";
    this.applyCursor();
    this.save();
  }

  setFont(font: UiFont) {
    this.font = font;
    this.fontError = null;
    void this.applyFont();
    this.save();
  }

  async importFont(path: string) {
    this.fontError = null;
    let file: string;
    try {
      file = await invoke<string>("font_import", { path });
    } catch (e) {
      this.fontError = String(e);
      return;
    }
    try {
      await this.loadFontFace(file);
    } catch {
      this.fontError = m.settings_font_unreadable();
      void invoke("font_delete", { file }).catch(() => {});
      return;
    }
    const old = this.fontCopy;
    this.font = "custom";
    this.fontCopy = file;
    this.fontName = path.split(/[\\/]/).pop() ?? path;
    this.save();
    await this.applyFont();
    if (old && old !== file) void invoke("font_delete", { file: old }).catch(() => {});
  }

  removeFont() {
    const old = this.fontCopy;
    this.font = "figtree";
    this.fontCopy = null;
    this.fontName = null;
    this.fontError = null;
    void this.applyFont();
    this.save();
    if (old) void invoke("font_delete", { file: old }).catch(() => {});
  }

  private async loadFontFace(file: string) {
    if (this.fontFaceFile === file) return;
    const bytes = await invoke<ArrayBuffer>("font_read", { file });
    const face = new FontFace(CUSTOM_FAMILY, bytes);
    await face.load();
    if (this.fontFace) document.fonts.delete(this.fontFace);
    document.fonts.add(face);
    this.fontFace = face;
    this.fontFaceFile = file;
  }

  private async applyFont() {
    const el = document.documentElement;
    const file = this.font === "custom" ? this.fontCopy : null;
    if (!file && this.fontFace) {
      document.fonts.delete(this.fontFace);
      this.fontFace = null;
      this.fontFaceFile = null;
    }
    if (file) {
      try {
        await this.loadFontFace(file);
      } catch (e) {
        if (this.fontCopy === file) this.fontError = String(e);
      }
    }
    if (this.font === "system") el.style.setProperty("--font-ui", SYSTEM_FONT);
    else if (this.font === "custom" && this.fontCopy && this.fontFaceFile === this.fontCopy) el.style.setProperty("--font-ui", CUSTOM_FONT);
    else el.style.removeProperty("--font-ui");
  }

  private applyCursor() {
    const el = document.documentElement;
    const values = {
      "--cursor-arrow": cursorValue(this.cursor, "arrow", "default"),
      "--cursor-pointer": cursorValue(this.cursor, "hover", "pointer"),
      "--cursor-click": cursorValue(this.cursor, "click", "default"),
    };
    const on = Object.values(values).every(Boolean);
    el.classList.toggle("game-cursor", on);
    for (const [name, value] of Object.entries(values)) {
      if (on && value) el.style.setProperty(name, value);
      else el.style.removeProperty(name);
    }
  }

  private applyTheme() {
    const effective = this.theme === "system" ? (this.systemLight.matches ? "light" : "dark") : this.theme;
    document.documentElement.dataset.theme = effective;
    // Each theme has its own ramp, so the lift has to be recomputed with it.
    this.applyContrast();
  }

  notify(text: string) {
    this.notice = { id: ++this.noticeSeq, text };
  }

  clearNotice(id?: number) {
    if (id == null || this.notice?.id === id) this.notice = null;
  }

  private applyContrast() {
    const el = document.documentElement;
    const level = this.contrastEffective;
    for (let i = 1; i <= 4; i++) {
      if (level <= 0) {
        el.style.removeProperty(`--fg-${i}`);
        continue;
      }
      // Mixed in oklab so each step of the slider lifts by the same perceived
      // amount, and against the tokens so it follows a theme change on its own.
      const pct = (level / 100) * CONTRAST_REACH[i - 1] * 100;
      el.style.setProperty(`--fg-${i}`, `color-mix(in oklab, var(--fg-0) ${pct.toFixed(1)}%, var(--ramp-${i}))`);
    }
  }

  private async applyScale() {
    let target = this.scale;
    if (target > 1) {
      try {
        const win = getCurrentWindow();
        const size = (await win.innerSize()).toLogical(await win.scaleFactor());
        const fit = Math.min(size.width / LAYOUT_MIN_W, size.height / LAYOUT_MIN_H);
        target = Math.max(1, Math.min(target, Math.floor(fit * 20) / 20));
      } catch {}
    }
    if (target === this.scaleApplied) return;
    this.scaleApplied = target;
    await getCurrentWebview()
      .setZoom(target)
      .catch(() => {});
  }

  private save() {
    try {
      localStorage.setItem(
        KEY,
        JSON.stringify({
          sidebarCollapsed: this.sidebarPref,
          treeBarDock: this.treeBarDock,
          sidebarSide: this.sidebarSide,
          theme: this.theme,
          contrastAuto: this.contrastAuto,
          contrastLevel: this.contrastLevel,
          scale: this.scale,
          treeStatDiff: this.treeStatDiff,
          treeAscCentre: this.treeAscCentre,
          treeGpu: this.treeGpu,
          treeUnalloc: this.treeUnalloc,
          treeAttrKeys: this.treeAttrKeys,
          gemValidOnly: this.gemValidOnly,
          tabIcons: this.tabIcons,
          customLayout: this.customLayout,
          snapDividers: this.snapDividers,
          hiddenTabs: this.hiddenTabs,
          startEmpty: this.startEmpty,
          autoSave: this.autoSave,
          autoSaveMinutes: this.autoSaveMinutes,
          cursor: this.cursor,
          font: this.font,
          fontCopy: this.fontCopy,
          fontName: this.fontName,
          noteColours: this.noteColours,
        }),
      );
    } catch {}
  }
}

function clampContrast(n: number) {
  return Math.min(CONTRAST_MAX, Math.max(0, Math.round(n / 5) * 5));
}

function clampScale(s: number) {
  const snapped = Math.round(s / 0.05) * 0.05;
  return Math.min(SCALE_MAX, Math.max(SCALE_MIN, Number(snapped.toFixed(2))));
}

export const ui = new UiStore();
