import { invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";

const KEY = "pob-redux:fonts";

export type FontId = "system" | "figtree" | "custom";

export const FONT_IDS: FontId[] = ["system", "figtree", "custom"];

export const FONT_FAMILIES: Record<FontId, string> = {
  system: "ui-sans-serif, system-ui, \"Segoe UI\", var(--font-cjk), sans-serif",
  figtree: '"Figtree", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
  custom: '"Custom Font", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
};

export interface CustomFontInfo {
  name: string;
}

let customFace: FontFace | null = null;

class FontStore {
  fontUi = $state<FontId>("figtree");
  customFont = $state<CustomFontInfo | null>(null);
  fontError = $state<string | null>(null);

  constructor() {
    this.load();
    void this.apply();
    window.addEventListener("storage", (e) => {
      if (e.key !== KEY) return;
      this.load();
      void this.apply();
    });
  }

  private load() {
    try {
      const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
      if (typeof saved.fontUi === "string" && FONT_IDS.includes(saved.fontUi as FontId)) {
        this.fontUi = saved.fontUi;
      }
      if (saved.customFont && typeof saved.customFont.name === "string") {
        this.customFont = saved.customFont;
      } else {
        this.customFont = null;
      }
    } catch {}
  }

  async set(font: FontId) {
    if (!FONT_IDS.includes(font)) return;
    this.fontUi = font;
    this.fontError = null;
    await this.apply();
    this.save();
  }

  async pickCustomFont() {
    const path = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: "Font files", extensions: ["ttf", "otf", "woff", "woff2"] }],
    });
    if (typeof path !== "string") return;
    try {
      const oldName = this.customFont?.name;
      const name = await invoke<string>("save_custom_font", { path });
      if (oldName && oldName !== name) {
        try { await invoke("delete_custom_font", { name: oldName }); } catch {}
      }
      this.customFont = { name };
      this.fontError = null;
      await this.applyCustomFont();
      this.save();
    } catch (e) {
      this.fontError = String(e);
      console.error("Failed to load custom font:", e);
    }
  }

  async clearCustomFont() {
    const name = this.customFont?.name;
    this.customFont = null;
    this.fontUi = "figtree";
    this.fontError = null;
    if (name) {
      try {
        await invoke("delete_custom_font", { name });
      } catch {}
    }
    await this.apply();
    this.save();
  }

  private async applyCustomFont() {
    if (!this.customFont) return;
    try {
      const bytes = await invoke<ArrayBuffer>("read_custom_font", { name: this.customFont.name });
      if (customFace) {
        document.fonts.delete(customFace);
      }
      customFace = new FontFace("Custom Font", bytes);
      await customFace.load();
      document.fonts.add(customFace);
      const el = document.documentElement;
      el.style.setProperty("--font-ui", FONT_FAMILIES.custom);
    } catch (e) {
      this.fontError = String(e);
      console.error("Failed to apply custom font:", e);
    }
  }

  async restoreCustomFont() {
    if (this.customFont) {
      await this.applyCustomFont();
    }
  }

  private async apply() {
    const el = document.documentElement;
    if (this.fontUi === "custom") {
      if (this.customFont) {
        await this.restoreCustomFont();
      } else {
        el.style.setProperty("--font-ui", FONT_FAMILIES.figtree);
      }
      return;
    }
    const family = FONT_FAMILIES[this.fontUi];
    el.style.setProperty("--font-ui", family);
  }

  private save() {
    try {
      localStorage.setItem(
        KEY,
        JSON.stringify({ fontUi: this.fontUi, customFont: this.customFont }),
      );
    } catch {}
  }
}

export const fonts = new FontStore();
