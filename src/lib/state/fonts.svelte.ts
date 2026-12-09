const KEY = "pob-redux:fonts";

/** Base pixel values for the --fs-* tokens declared in src/app.css. */
const BASE_FS: Record<string, number> = {
	"--fs-2xs": 11,
	"--fs-xs": 11,
	"--fs-sm": 12,
	"--fs-md": 13,
	"--fs-lg": 15,
	"--fs-xl": 20,
};

/** Identifiers of built-in font faces declared in src/app.css @font-face. */
const BUILT_IN = ["figtree", "fontin-smallcaps"] as const;

/** Font presets the user can pick. Each maps to a CSS font-family value.
 *
 * Only freely usable fonts are listed. No claims are made about matching
 * Path of Exile / Path of Exile 2 typography — we simply do not know which
 * fonts those games use, and we do not redistribute any game font files.
 */
export type FontId =
	| "system"
	| "figtree"
	| "fontin-smallcaps"
	| "inter"
	| "roboto"
	| "open-sans"
	| "lato"
	| "source-sans"
	| "ubuntu"
	| "noto-sans"
	| "dejavu-sans"
	| "liberation-sans"
	| "custom";

export const FONT_IDS: FontId[] = [
	"system",
	"figtree",
	"fontin-smallcaps",
	"inter",
	"roboto",
	"open-sans",
	"lato",
	"source-sans",
	"ubuntu",
	"noto-sans",
	"dejavu-sans",
	"liberation-sans",
	"custom",
];

/** Human-readable labels. The keys mirror message ids in messages/*.json. */
export const FONT_LABELS: Record<FontId, string> = {
	system: "System default",
	figtree: "Figtree",
	"fontin-smallcaps": "Fontin SmallCaps",
	inter: "Inter",
	roboto: "Roboto",
	"open-sans": "Open Sans",
	lato: "Lato",
	"source-sans": "Source Sans Pro",
	ubuntu: "Ubuntu",
	"noto-sans": "Noto Sans",
	"dejavu-sans": "DejaVu Sans",
	"liberation-sans": "Liberation Sans",
	custom: "Custom font",
};

/** Detail text shown under each option (origin / license hint). */
export const FONT_DETAILS: Record<FontId, string> = {
	system: "Uses the operating system UI font",
	figtree: "Bundled with the app",
	"fontin-smallcaps": "Bundled with the app; used for PoE item tags",
	inter: "Open source (SIL OFL)",
	roboto: "Open source (Apache 2.0)",
	"open-sans": "Open source (Apache 2.0)",
	lato: "Open source (SIL OFL)",
	"source-sans": "Open source (SIL OFL)",
	ubuntu: "Open source (Ubuntu Font License)",
	"noto-sans": "Open source (SIL OFL)",
	"dejavu-sans": "Open source (Bitstream Vera)",
	"liberation-sans": "Open source (metric-compatible with Arial)",
	custom: "Your own .ttf / .otf / .woff / .woff2 file",
};

/** CSS font-family value applied to --font-ui. CJK fallbacks are preserved. */
export const FONT_FAMILIES: Record<FontId, string> = {
	system: "ui-sans-serif, system-ui, \"Segoe UI\", var(--font-cjk), sans-serif",
	figtree: '"Figtree", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	"fontin-smallcaps": '"Fontin SmallCaps", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	inter: '"Inter", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	roboto: '"Roboto", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	"open-sans": '"Open Sans", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	lato: '"Lato", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	"source-sans": '"Source Sans Pro", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	ubuntu: '"Ubuntu", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
	"noto-sans": '"Noto Sans", ui-sans-serif, system-ui, var(--font-cjk), sans-serif',
	"dejavu-sans": '"DejaVu Sans", ui-sans-serif, system-ui, var(--font-cjk), sans-serif',
	"liberation-sans": '"Liberation Sans", ui-sans-serif, system-ui, var(--font-cjk), sans-serif',
	custom: '"Custom Font", ui-sans-serif, system-ui, "Segoe UI", var(--font-cjk), sans-serif',
};

/** Font size presets, in percent of the base size. */
export const FONT_SIZE_PRESETS = [80, 90, 100, 110, 125, 150] as const;
export type FontSizePreset = (typeof FONT_SIZE_PRESETS)[number];

/** Information about a user-supplied custom font file. */
export interface CustomFontInfo {
	path: string;
	name: string;
	dataUrl: string;
}

const FONT_FACE_ID = "pob-redux-custom-font";

class FontStore {
	fontUi = $state<FontId>("figtree");
	fontSize = $state<FontSizePreset>(100);
	customFont = $state<CustomFontInfo | null>(null);

	private customFontUrl = $state<string | null>(null);

	private fileInput = $state<HTMLInputElement | null>(null);

	constructor() {
		this.load();
		// Apply immediately so the UI doesn't flash the default before settings load.
		void this.apply();
		void this.applyFontSize();
	}

	private load() {
		try {
			const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
			if (typeof saved.fontUi === "string" && FONT_IDS.includes(saved.fontUi as FontId)) {
				this.fontUi = saved.fontUi;
			}
			if (FONT_SIZE_PRESETS.includes(saved.fontSize as FontSizePreset)) {
				this.fontSize = saved.fontSize;
			}
			if (saved.customFont && typeof saved.customFont.dataUrl === "string") {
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

	async setFontSize(pct: FontSizePreset) {
		if (!FONT_SIZE_PRESETS.includes(pct)) return;
		this.fontSize = pct;
		await this.applyFontSize();
		this.save();
	}

	/** Let the user pick a font file via a hidden file input. */
	pickCustomFont(input: HTMLInputElement) {
		this.fileInput = input;
		input.value = "";
		input.click();
	}

	async handleFileSelected(files: FileList | null) {
		if (!files || files.length === 0) return;
		const file = files[0];
		try {
			const dataUrl = await readFileAsDataUrl(file);
			this.customFont = {
				path: file.name,
				name: file.name,
				dataUrl,
			};
			await this.applyCustomFont();
			this.save();
		} catch (e) {
			console.error("Failed to load custom font:", e);
		}
	}

	/** Remove the custom font and fall back to system. */
	async clearCustomFont() {
		this.customFont = null;
		this.customFontUrl = null;
		this.removeFontFace();
		this.fontUi = "system";
		await this.apply();
		this.save();
	}

	private async applyCustomFont() {
		if (!this.customFont) return;
		try {
			const url = this.customFont.dataUrl;

			// Revoke previous blob URL if any.
			if (this.customFontUrl) {
				URL.revokeObjectURL(this.customFontUrl);
			}
			this.customFontUrl = url;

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

	private async applyFontSize() {
		const el = document.documentElement;
		const scale = this.fontSize / 100;
		for (const [prop, basePx] of Object.entries(BASE_FS)) {
			el.style.setProperty(prop, `${Math.round(basePx * scale)}px`);
		}
	}

	private save() {
		try {
			localStorage.setItem(
				KEY,
				JSON.stringify({ fontUi: this.fontUi, fontSize: this.fontSize, customFont: this.customFont }),
			);
		} catch {}
	}
}

function readFileAsDataUrl(file: File): Promise<string> {
	return new Promise((resolve, reject) => {
		const reader = new FileReader();
		reader.onload = () => resolve(reader.result as string);
		reader.onerror = () => reject(reader.error);
		reader.readAsDataURL(file);
	});
}

export const fonts = new FontStore();
