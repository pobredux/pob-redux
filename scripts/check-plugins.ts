import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative, resolve, sep } from "node:path";

const root = resolve(import.meta.dir, "..");
const pluginsDir = join(root, "plugins");
const ALLOWED_IMPORTS = [/^\$lib\/plugin-api$/, /^svelte(\/[a-z-]+)?$/, /^@tauri-apps\/plugin-dialog$/];

let failed = 0;
const fail = (id: string, message: string) => {
  console.log(`FAIL ${id}: ${message}`);
  failed++;
};

const validId = (id: string) => /^[a-z][a-z0-9-]{1,39}$/.test(id) && !id.startsWith("page-") && id !== "sidebar" && id !== "import";

function files(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    return statSync(path).isDirectory() ? files(path) : [path];
  });
}

function imports(source: string): string[] {
  const found = [...source.matchAll(/\bimport\s+(?:type\s+)?(?:[\w*{}\s,$]+\s+from\s+)?["']([^"']+)["']/g)].map((m) => m[1]);
  found.push(...[...source.matchAll(/\bimport\(\s*["']([^"']+)["']\s*\)/g)].map((m) => m[1]));
  found.push(...[...source.matchAll(/\bexport\s+(?:type\s+)?[\w*{}\s,$]+\s+from\s+["']([^"']+)["']/g)].map((m) => m[1]));
  return found;
}

const ids = existsSync(pluginsDir) ? readdirSync(pluginsDir).filter((n) => statSync(join(pluginsDir, n)).isDirectory()) : [];
const inlang = JSON.parse(readFileSync(join(root, "project.inlang/settings.json"), "utf8"));
const patterns: string[] = [inlang["plugin.inlang.messageFormat"]?.pathPattern ?? []].flat();
const workspace = readFileSync(join(root, "Cargo.toml"), "utf8");
const appCargo = readFileSync(join(root, "src-tauri/Cargo.toml"), "utf8");
const registry = readFileSync(join(root, "src-tauri/src/plugins.rs"), "utf8");

for (const id of ids) {
  const dir = join(pluginsDir, id);
  if (!validId(id)) fail(id, "the folder name is not a valid plugin id (lowercase letters, digits and dashes)");
  if (!existsSync(join(dir, "src/index.ts"))) fail(id, "src/index.ts is missing");

  for (const file of files(join(dir, "src")).filter((f) => /\.(ts|svelte)$/.test(f))) {
    const rel = relative(root, file);
    for (const spec of imports(readFileSync(file, "utf8"))) {
      if (spec.startsWith(".")) {
        const target = resolve(file, "..", spec);
        if (!target.startsWith(dir + sep)) fail(id, `${rel} imports ${spec}, outside the plugin`);
      } else if (!ALLOWED_IMPORTS.some((re) => re.test(spec)) && !(/^node:(test|assert\/strict)$/.test(spec) && file.endsWith(".test.ts"))) {
        fail(id, `${rel} imports ${spec}; plugins import the app only through $lib/plugin-api`);
      }
    }
  }

  const messages = join(dir, "messages");
  if (existsSync(messages)) {
    const prefix = `${id.replace(/-/g, "_")}_`;
    for (const file of files(messages).filter((f) => f.endsWith(".json"))) {
      const keys = Object.keys(JSON.parse(readFileSync(file, "utf8"))).filter((k) => k !== "$schema");
      const bad = keys.filter((k) => !k.startsWith(prefix));
      if (bad.length) fail(id, `${relative(root, file)}: keys must start with ${prefix}: ${bad.slice(0, 5).join(", ")}`);
    }
    if (!patterns.includes(`./plugins/${id}/messages/{locale}.json`)) fail(id, `project.inlang/settings.json pathPattern lacks ./plugins/${id}/messages/{locale}.json`);
  }

  const data = join(dir, "data.json");
  if (existsSync(data)) {
    const manifest = JSON.parse(readFileSync(data, "utf8")) as Record<string, Record<string, { hash?: unknown; size?: unknown }>>;
    for (const [game, list] of Object.entries(manifest)) {
      if (game !== "poe1" && game !== "poe2") fail(id, `data.json: "${game}" is not poe1 or poe2`);
      for (const [rel, f] of Object.entries(list)) {
        const ext = rel.includes(".") ? rel.slice(rel.lastIndexOf(".") + 1) : "bin";
        if (typeof f.hash !== "string" || !/^[0-9a-f]{64}$/.test(f.hash)) fail(id, `data.json: ${rel} needs a lowercase SHA-256 hash`);
        if (typeof f.size !== "number" || !Number.isInteger(f.size) || f.size <= 0) fail(id, `data.json: ${rel} needs a size in bytes`);
        if (!/^[a-z0-9]{1,8}$/.test(ext)) fail(id, `data.json: ${rel} needs a short lowercase extension`);
      }
    }
  }

  const cargo = join(dir, "native/Cargo.toml");
  if (existsSync(cargo)) {
    const manifest = readFileSync(cargo, "utf8");
    const crate = `pobredux-plugin-${id}`;
    if (!new RegExp(`^name\\s*=\\s*"${crate}"`, "m").test(manifest)) fail(id, `native/Cargo.toml must name the crate ${crate}`);
    if (/src-tauri|name\s*=\s*"pob-redux"|^pob-redux\s*=/m.test(manifest)) fail(id, "native/Cargo.toml depends on the app; depend on pobredux-plugin-api only");
    if (!/^pobredux-plugin-api\s*=/m.test(manifest)) fail(id, "native/Cargo.toml does not depend on pobredux-plugin-api");
    if (!workspace.includes(`"plugins/${id}/native"`)) fail(id, `Cargo.toml workspace members lack "plugins/${id}/native"`);
    if (!new RegExp(`^${crate}\\s*=`, "m").test(appCargo)) fail(id, `src-tauri/Cargo.toml does not depend on ${crate}`);
    if (!registry.includes(`${crate.replace(/-/g, "_")}::PLUGIN`)) fail(id, `src-tauri/src/plugins.rs does not list ${crate.replace(/-/g, "_")}::PLUGIN`);
  }
}

console.log(failed ? `${failed} problem(s) in ${ids.length} plugin(s)` : `ok   ${ids.length} plugin(s)`);
process.exit(failed ? 1 : 0);
