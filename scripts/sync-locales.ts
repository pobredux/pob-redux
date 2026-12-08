// Regenerates compressed game-locale packs via ggpk-explorer into target/locales/<game>/
// and writes content-addressed SHA-256 manifests to locales/<game>.json for R2 downloads.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const args = process.argv.slice(2);
const manifestOnly = args.includes("--manifest-only");
const gameArg = args.find((a) => a === "--poe1" || a === "--poe2");
const games: ("poe1" | "poe2")[] = gameArg ? [gameArg.slice(2) as "poe1" | "poe2"] : ["poe2", "poe1"];

function findGgpkExplorer(): string {
  const flagIdx = args.indexOf("--ggpk-explorer");
  if (flagIdx !== -1 && args[flagIdx + 1]) return args[flagIdx + 1];
  if (process.env.GGPK_EXPLORER) return process.env.GGPK_EXPLORER;
  for (const candidate of [
    "../ggpk-explorer/target/debug/ggpk-explorer.exe",
    "../ggpk-explorer/target/debug/ggpk-explorer",
    "../ggpk-explorer/target/release/ggpk-explorer.exe",
    "../ggpk-explorer/target/release/ggpk-explorer",
  ]) {
    if (existsSync(candidate)) return resolve(candidate);
  }
  return "ggpk-explorer";
}

interface RawManifest {
  version?: string;
  game?: string;
  locales?: { locale: string; hasDat?: boolean }[];
}

interface LocaleFileMeta {
  hash: string;
  size: number;
  hasDat: boolean;
}

interface LocaleManifest {
  game: "poe1" | "poe2";
  version: string;
  files: Record<string, LocaleFileMeta>;
}

mkdirSync("locales", { recursive: true });

for (const game of games) {
  const outDir = resolve("target", "locales", game);
  mkdirSync(outDir, { recursive: true });

  if (!manifestOnly) {
    const exe = findGgpkExplorer();
    const proc = Bun.spawnSync(
      [exe, "export-locales", `--${game}`, "--cdn", "--flat", "--zst", "-o", outDir],
      { stdout: "inherit", stderr: "inherit" },
    );
    if (proc.exitCode !== 0) {
      throw new Error(`ggpk-explorer export-locales --${game} failed with exit ${proc.exitCode}`);
    }
  }

  const rawPath = join(outDir, "manifest.json");
  const raw: RawManifest = existsSync(rawPath) ? JSON.parse(readFileSync(rawPath, "utf8")) : {};
  const hasDatByLocale = new Map((raw.locales ?? []).map((l) => [l.locale, !!l.hasDat]));

  const files: Record<string, LocaleFileMeta> = {};
  const names = readdirSync(outDir)
    .filter((f) => f.endsWith(".json.zst"))
    .sort();
  for (const file of names) {
    const locale = file.slice(0, -".json.zst".length);
    const buf = readFileSync(join(outDir, file));
    const hash = createHash("sha256").update(buf).digest("hex");
    files[locale] = { hash, size: buf.length, hasDat: hasDatByLocale.get(locale) ?? true };
  }

  const manifest: LocaleManifest = {
    game,
    version: raw.version || "",
    files,
  };
  const dest = join("locales", `${game}.json`);
  writeFileSync(dest, JSON.stringify(manifest, null, 2) + "\n");
  console.log(`wrote ${dest} (${Object.keys(files).length} locales)`);
}
