// bun plugins/companion/scripts/data.ts: builds the phone page and writes data.json plus the dev store.
import { createHash } from "node:crypto";
import { copyFileSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";

const root = resolve(import.meta.dir, "../../..");
const out = join(root, "target/plugin-data/companion/phone");
const store = join(root, "target/plugin-data/companion/store");

const build = Bun.spawnSync(["bunx", "vite", "build", "--config", "plugins/companion/phone/vite.config.ts"], { cwd: root, stdout: "inherit", stderr: "inherit" });
if (build.exitCode !== 0) process.exit(build.exitCode ?? 1);

function walk(dir: string): string[] {
  return readdirSync(dir).flatMap((n) => {
    const p = join(dir, n);
    return statSync(p).isDirectory() ? walk(p) : [p];
  });
}

mkdirSync(store, { recursive: true });
const files: Record<string, { hash: string; size: number }> = {};
for (const file of walk(out)) {
  const rel = relative(out, file).replaceAll("\\", "/");
  const bytes = readFileSync(file);
  const hash = createHash("sha256").update(bytes).digest("hex");
  const ext = rel.includes(".") ? rel.slice(rel.lastIndexOf(".") + 1) : "bin";
  copyFileSync(file, join(store, `${hash}.${ext}`));
  files[`phone/${rel}`] = { hash, size: bytes.length };
}
const sorted = Object.fromEntries(Object.entries(files).sort(([a], [b]) => a.localeCompare(b)));
writeFileSync(join(root, "plugins/companion/data.json"), JSON.stringify({ poe1: sorted, poe2: sorted }, null, 2) + "\n");
const total = Object.values(sorted).reduce((n, f) => n + f.size, 0);
console.log(`${Object.keys(sorted).length} files, ${(total / 1024).toFixed(0)} KiB`);
