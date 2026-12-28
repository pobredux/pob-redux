import { mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const GAMES = {
  poe1: { root: "src-tauri/resources/pob1", trees: ["3_27", "3_28", "3_29"] },
  poe2: { root: "src-tauri/resources/pob", trees: ["0_5"] },
};
const POBCTL = resolve("target/release/pobctl.exe");
const EXAMPLES_PER_WORDING = 2;

const CLUSTER_PREFIX = "Added Small Passive Skills also grant: ";

const wording = (line: string) => line.trim().toLowerCase().replace(/\.+$/, "").replace(/[+-]?\d+(?:\.\d+)?/g, "#");
const readJson = (path: string) => JSON.parse(readFileSync(path, "utf8"));
const unescapeXml = (text: string) =>
  text.replaceAll("&apos;", "'").replaceAll("&#39;", "'").replaceAll("&quot;", '"').replaceAll("&amp;", "&");

function cachedWordings(root: string): Set<string> {
  const lines = readFileSync(`${root}/Data/ModCache.lua`, "utf8").split("\n");
  return new Set(
    lines
      .filter((line) => line.startsWith('c["'))
      .map((line) => wording(line.slice(3).split('"]=')[0].replaceAll("\\n", "\n").replaceAll('\\"', '"'))),
  );
}

function nodeLines(value: unknown, out: Set<string>): void {
  if (Array.isArray(value)) {
    for (const child of value) nodeLines(child, out);
    return;
  }
  if (value === null || typeof value !== "object") return;
  for (const [key, child] of Object.entries(value)) {
    if ((key !== "stats" && key !== "sd") || !Array.isArray(child)) {
      nodeLines(child, out);
      continue;
    }
    for (const stat of child) {
      if (typeof stat !== "string") continue;
      if (stat.trim().endsWith(":")) break;
      for (const line of [stat, ...stat.split("\n")]) out.add(line);
    }
    for (let i = 1; i < child.length; i++) out.add(`${child[i - 1]} ${child[i]}`);
  }
}

function itemLines(game: string): Map<string, number> {
  const counts = new Map<string, number>();
  for (const stage of readJson(`corpus/${game}/index.json`).stages) {
    const xml = readFileSync(`corpus/${game}/${stage.xml}`, "utf8");
    const seen = new Set<string>();
    for (const [, item] of xml.matchAll(/<Item [^>]*>(.*?)<\/Item>/gs)) {
      for (const raw of item.split("\n").slice(3)) {
        const line = raw.replace(/^\s*(\{[^}]*\})+/, "").trim().replace(/^Bonded: /, "");
        const isField = line.slice(0, 22).includes(": ");
        if (isField || line.length < 8 || line.includes("<") || /\(\d.*?-.*?\d\)/.test(line) || !/[a-z]/.test(line)) continue;
        seen.add(unescapeXml(line));
      }
    }
    for (const line of seen) counts.set(line, (counts.get(line) ?? 0) + 1);
  }
  return counts;
}

function customLines(game: string): Set<string> {
  const found = new Set<string>();
  for (const stage of readJson(`corpus/${game}/index.json`).stages) {
    const xml = readFileSync(`corpus/${game}/${stage.xml}`, "utf8");
    const blocks = [
      ...xml.matchAll(/<CustomModifierBlock[^>]*>(.*?)<\/CustomModifierBlock>/gs),
      ...xml.matchAll(/<Input name="customMods" string="([^"]*)"/gs),
    ];
    for (const [, text] of blocks) for (const line of text.split("\n")) if (/[a-z]/i.test(line)) found.add(unescapeXml(line).trim());
  }
  return found;
}

function clusterGrants(root: string, used: Iterable<string>): string[] {
  const cached = readFileSync(`${root}/Data/ModCache.lua`, "utf8").matchAll(/name="AddToClusterJewelNode",type="LIST",value="(.*?)"/g);
  const worn = [...used].filter((line) => line.startsWith(CLUSTER_PREFIX)).map((line) => line.slice(CLUSTER_PREFIX.length));
  return [...[...cached].map(([, line]) => line), ...worn];
}

async function generate(game: keyof typeof GAMES): Promise<string> {
  const { root, trees } = GAMES[game];
  const known = cachedWordings(root);
  const fromTrees = new Set<string>();
  for (const tree of trees) nodeLines(readJson(`${root}/TreeData/${tree}/tree.json`), fromTrees);
  const wanted = new Set([...fromTrees].filter((line) => !known.has(wording(line))));
  const worn = itemLines(game);
  for (const line of clusterGrants(root, worn.keys())) if (!known.has(wording(line))) wanted.add(line);
  for (const line of customLines(game)) if (!known.has(wording(line))) wanted.add(line);
  const examples = new Map<string, number>();
  const byUse = [...worn].sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1));
  for (const [line] of byUse) {
    const key = wording(line);
    const used = examples.get(key) ?? 0;
    if (known.has(key) || used >= EXAMPLES_PER_WORDING) continue;
    examples.set(key, used + 1);
    wanted.add(line);
  }
  const candidates = [...wanted].filter((line) => !line.startsWith("Allocates ")).sort();

  const scratch = mkdtempSync(join(tmpdir(), "older-mod-lines-"));
  try {
    const input = join(scratch, "lines.txt").replaceAll("\\", "/");
    const output = join(scratch, "parsed.lua").replaceAll("\\", "/");
    writeFileSync(input, candidates.map((line) => line.replaceAll("\n", "\\n")).join("\n"));
    const lua = `local f = assert(io.open("${input}", "r")); local o = assert(io.open("${output}", "w"))
for raw in f:lines() do
  local line = raw:gsub("\\\\n", "\\n")
  local ok, list, extra = pcall(modLib.parseMod, line)
  if ok and list and list[1] and not extra and list[1].name ~= "JewelFunc" and list[1].name ~= "ExtraJewelFunc" then
    o:write('c["', (line:gsub("\\n", "\\\\n")), '"]={'); writeLuaTable(o, list); o:write(',nil}\\n')
  end
end
f:close(); o:close(); return true`;
    const run = Bun.spawn([POBCTL, "--pob-root", resolve(root), "eval", lua], { stdout: "ignore", stderr: "pipe" });
    const errors = await new Response(run.stderr).text();
    if ((await run.exited) !== 0) throw new Error(`${game}: ${errors.slice(-500)}`);
    const parsed = readFileSync(output, "utf8").replaceAll("\r\n", "\n");
    writeFileSync(`crates/redux-data/data/mod_cache_${game}.lua`, parsed);
    return `${game}: ${candidates.length} unknown lines, ${parsed.split("\n").length - 1} read by PoB`;
  } finally {
    for (const file of readdirSync(scratch)) rmSync(join(scratch, file));
    rmSync(scratch, { recursive: true });
  }
}

console.log((await Promise.all([generate("poe1"), generate("poe2")])).join("\n"));
