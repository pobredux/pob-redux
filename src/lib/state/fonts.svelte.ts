import { appDataDir } from "@tauri-apps/api/path";
import { open } from "@tauri-apps/api/dialog";
import { readBinaryFile, writeBinaryFile, createDir, exists } from "@tauri-apps/api/fs";

const KEY = "pob-redux:fonts";

/** Identifiers of font faces the user can pick. Only fonts the app actually
 * ships (Figtree, Fontin SmallCaps) plus the system default and a user
 * supplied custom font file. */
export type FontId = "system" | "figtree" | "fontin-smallcaps" | "custom";

export const FONT_IDS: FontId[] = ["system", "figtree", "fontin-smallcaps", "custom"];

/** Human-readable labels. Keys mirror message ids in messages/*.json. */
export const FONT_LABELS: Record<FontId, string> = {
	system: "System default",
	figtree: "Figtree",
	fontinSmallcaps: "Fontin SmallCaps",
	custom: "Custom font",
};

/** CSS font-family value applied to --font-ui. CJK fallbacks are preserved. */
export const FONT_FAMILIES: Record<FontId, string> = {
	system: "ui-sans-serif, system-ui, \"Segoe UI\", var(--font-cjk), sans-serif",
	figtree: '"Figtree", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	fontinSmallcaps: '"Fontin SmallCaps", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	custom: '"Custom Font", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
};

/** Information about a user-supplied custom font file. */
export interface CustomFontInfo {
	path: string;
	name: string;
}

const FONT_SUBDIR = "fonts";
const FONT_FACE_ID = "pob-redux-custom-font";

class FontStore {
	fontUi = $state<FontId>("figtree");
	customFont = $state<CustomFontInfo | null>(null);

	private fileInput = $state<HTMLInputElement | null>(null);

	constructor() {
		this.load();
		// Apply immediately so the UI doesn't flash the default before settings load.
		void this.apply();
		// Another window saved its settings: font and custom font follow in this one.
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
			if (saved.customFont && typeof saved.customFont.path === "string") {
				this.customFont = saved.customFont;
			}
		} catch {}
	}

	async set(font: FontId) {
		if (!FONT_IDS.includes(font)) return;
		this.fontUi = font;
		await this.apply();
		this.save();
	}

	/** Let the user pick a font file, save a copy to the app data dir and use it. */
	async pickCustomFont(input: HTMLInputElement) {
		this.fileInput = input;
		input.value = "";
		input.click();
	}

	async handleFileSelected(files: FileList | null) {
		if (!files || files.length === 0) return;
		const file = files[0];
		try {
			const appData = await appDataDir();
			const fontDir = `${appData}/pob-redux/${FONT_SUBDIR}`;
			await createDir(fontDir, { recursive: true });

			const fileName = file.name.split(/[/\\]/).pop() ?? "custom-font";
			const safeName = fileName.replace(/[^a-zA-Z0-9._-]/g, "_");
			const destPath = `${fontDir}/${safeName}`;

			const existsAlready = await exists(destPath).catch(() => false);
			if (!existsAlready) {
				const bytes = await readBinaryFile(file);
				await writeBinaryFile(destPath, bytes);
			}

			this.customFont = { path: destPath, name: file.name };
			await this.applyCustomFont();
			this.save();
		} catch (e) {
			console.error("Failed to load custom font:", e);
		}
	}

	/** Remove the custom font and fall back to system. */
	async clearCustomFont() {
		this.customFont = null;
		this.fontUi = "system";
		await this.apply();
		this.save();
	}

	private async applyCustomFont() {
		if (!this.customFont) return;
		try {
			const bytes = await readBinaryFile(this.customFont.path);
			const blob = new Blob([bytes], { type: "application/octet-stream" });
			const url = URL.createObjectURL(blob);

			this.injectFontFace(url);
			const el = document.documentElement;
			el.style.setProperty("--font-ui", FONT_FAMILIES.custom);
		} catch (e) {
			console.error("Failed to apply custom font:", e);
		}
	}

	/** Re-apply the saved custom font after a page reload. */
	async restoreCustomFont() {
		if (this.customFont) {
			await this.applyCustomFont();
		}
	}

	private injectFontFace(fontUrl: string) {
		this.removeFontFace();
		const style = document.createElement("style");
		style.id = FONT_FACE_ID;
		style.textContent = `
			@font-face {
				font-family: "Custom Font";
				src: url("${fontUrl}");
				font-display: block;
			}
		`;
		document.head.appendChild(style);
	}

	private removeFontFace() {
		const existing = document.getElementById(FONT_FACE_ID);
		if (existing) existing.remove();
	}

	private async apply() {
		const el = document.documentElement;
		if (this.fontUi === "custom") {
			await this.restoreCustomFont();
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
