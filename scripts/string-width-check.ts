import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

/** Приближенная ширина одного символа в em-единицах для шрифта Geist (переменный sans-serif). */
function charWidth(ch: string): number {
  const code = ch.codePointAt(0)!;
  // CJK ideographs — full width
  if (code >= 0x4e00 && code <= 0x9fff) return 1.0;
  if (code >= 0x3400 && code <= 0x4dbf) return 1.0;
  if (code >= 0xf900 && code <= 0xfaff) return 1.0;
  // Hangul syllables
  if (code >= 0xac00 && code <= 0xd7af) return 1.0;
  // Cyrillic
  if (code >= 0x0400 && code <= 0x04ff) return 0.62;
  // Thai
  if (code >= 0x0e00 && code <= 0x0e7f) return 0.66;
  // Basic Latin, digits, punctuation
  if (code <= 0x007f) return 0.52;
  // Everything else (Greek, Arabic, etc.)
  return 0.60;
}

/** Приближенная ширина строки в пикселях при заданном размере шрифта. */
function measureTextWidth(text: string, fontSize: number): number {
  let width = 0;
  for (const ch of text) width += charWidth(ch);
  return width * fontSize;
}

/** Пороги обрезки (px). */
const DEFAULT_LIMIT_SIDEBAR = 180;
const DEFAULT_LIMIT_TOOLTIP = 148;
const DEFAULT_FONT_SIZE = 13; // --fs-md, используется в сайдбаре и тулпитах

interface Options {
  messagesDir: string;
  limitSidebar: number;
  limitTooltip: number;
  fontSize: number;
}

function findOverlong(
  dir: string,
  opts: Options,
): { key: string; text: string; width: number; limit: number; locale: string }[] {
  const results: Array<{ key: string; text: string; width: number; limit: number; locale: string }> = [];
  const files = readdirSync(dir).filter((f) => f.endsWith(".json"));
  for (const file of files) {
    const locale = file.replace(/\.json$/, "");
    const content = readFileSync(join(dir, file), "utf8");
    let json: Record<string, unknown>;
    try {
      json = JSON.parse(content);
    } catch {
      console.error(`skip ${file}: invalid JSON`);
      continue;
    }
    for (const [key, value] of Object.entries(json)) {
      if (typeof value !== "string") continue;
      const text = value;
      const width = measureTextWidth(text, opts.fontSize);
      const limit = key.includes("tooltip") || key.includes("tip")
        ? opts.limitTooltip
        : opts.limitSidebar;
      if (width > limit) {
        results.push({ key, text, width, limit, locale });
      }
    }
  }
  return results.sort((a, b) => b.width - a.width);
}

function parseArgs(argv: string[]): Options {
  const opts: Options = {
    messagesDir: join(process.cwd(), "messages"),
    limitSidebar: DEFAULT_LIMIT_SIDEBAR,
    limitTooltip: DEFAULT_LIMIT_TOOLTIP,
    fontSize: DEFAULT_FONT_SIZE,
  };
  for (let i = 2; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--messages-dir" && argv[i + 1]) opts.messagesDir = argv[++i];
    else if (a === "--limit-sidebar" && argv[i + 1]) opts.limitSidebar = Number(argv[++i]);
    else if (a === "--limit-tooltip" && argv[i + 1]) opts.limitTooltip = Number(argv[++i]);
    else if (a === "--font-size" && argv[i + 1]) opts.fontSize = Number(argv[++i]);
    else if (a === "--help" || a === "-h") {
      console.log("Usage: bun run string-width-check [--messages-dir <dir>] [--limit-sidebar <px>] [--limit-tooltip <px>] [--font-size <px>]");
      process.exit(0);
    }
  }
  return opts;
}

async function main() {
  const opts = parseArgs(process.argv);
  if (!existsSync(opts.messagesDir)) {
    console.error(`messages directory not found: ${opts.messagesDir}`);
    process.exit(1);
  }

  const results = findOverlong(opts.messagesDir, opts);

  if (results.length === 0) {
    console.log(`No overlong strings found (sidebar ≤ ${opts.limitSidebar}px, tooltip ≤ ${opts.limitTooltip}px, font ${opts.fontSize}px).`);
    return;
  }

  console.log(
    `Found ${results.length} overlong string(s) (sidebar > ${opts.limitSidebar}px, tooltip > ${opts.limitTooltip}px, font ${opts.fontSize}px):\n`,
  );
  for (const r of results) {
    const escaped = r.text.replace(/\n/g, "\\n").slice(0, 80);
    console.log(
      `  [${r.locale}] ${r.key} — ${Math.round(r.width)}px > ${r.limit}px — "${escaped}"`,
    );
  }
  process.exit(1);
}

void main();
