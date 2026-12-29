import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
const at = args.indexOf("--poe2");
const TABLES = "AlternatePassiveSkills,AlternateTreeVersions,Mods,PassiveJewelSlots,PassiveSkills";
const version = args.find((a) => /^\d+_\d+$/.test(a));
if (at < 0 || !args[at + 1] || !version) {
  throw new Error(`usage: bun run timeless <tree version> --poe2 <dir from ggpk-explorer export-tables --poe2 --only ${TABLES}>`);
}
const dir = args[at + 1];
const treeDir = join(import.meta.dir, "../trees/poe2", version);

type Row = Record<string, any>;
const table = (name: string): Row[] => JSON.parse(readFileSync(join(dir, `${name}.json`), "utf8"));

const JEWELS = { kalguur: "Kalguuran", abyss: "Abyss" } as const;
const RADIUS_MULTIPLIER = 0.84;

const passives = table("PassiveSkills");
const byId = new Map(passives.map((p) => [p.Id as string, p]));
const byGraphId = new Map(passives.map((p) => [p.PassiveSkillGraphId as number, p]));
const versions = table("AlternateTreeVersions");
const pools = table("AlternatePassiveSkills");
const mods = table("Mods");

const statValue = (mod: Row, stat: string): [number, number] => {
  for (let i = 1; i <= 8; i++) if (mod[`Stat${i}`]?.Id === stat) return mod[`Stat${i}Value`];
  throw new Error(`${mod.Id} has no ${stat}`);
};

const jewels = Object.entries(JEWELS).map(([type, conqueror]) => {
  const index = versions.findIndex((v) => v.ConquerorType === conqueror);
  const rules = versions[index];
  if (rules.NotableReplacementSpawnWeight !== 100 || rules.NotableAdditions.some((n: number) => n > 0)) {
    throw new Error(`${conqueror} no longer replaces every notable once; the calculation does not cover that`);
  }
  const matching = mods.filter(
    (m) => m.Id.startsWith("UniqueJewelAlternateTreeInRadius") && statValue(m, "local_unique_jewel_alternate_tree_version")[0] === index,
  );
  if (matching.length !== 1) throw new Error(`${conqueror}: expected one jewel mod, found ${matching.length}`);
  const [mod] = matching;
  const [seedMin, seedMax] = statValue(mod, "local_unique_jewel_alternate_tree_seed");
  const pool = pools.filter(
    (p) => p.AlternateTreeVersion.Id === conqueror && p.PassiveType.includes(3) && !p.PassiveType.includes(4) && p.SpawnWeight > 0,
  );
  return {
    type,
    version: index,
    revision: statValue(mod, "local_unique_jewel_alternate_tree_internal_revision")[0],
    radius: statValue(mod, "local_jewel_effect_base_radius")[0] * RADIUS_MULTIPLIER,
    seedMin,
    seedMax,
    pool: pool.map((p) => ({ id: p.Id as string, name: p.Name as string, weight: p.SpawnWeight as number })),
  };
});
const jewelOf = (type: string) => jewels.find((j) => j.type === type)!;
const abyss = jewelOf("abyss");

const tree = JSON.parse(readFileSync(join(treeDir, "tree.json"), "utf8"));
const slots = table("PassiveJewelSlots").map((s) => byId.get(s.Slot.Id)!.PassiveSkillGraphId as number);
if (JSON.stringify(slots) !== JSON.stringify(tree.jewelSlots)) throw new Error(`the tables and tree ${version} are from different patches`);

type Node = { id: number; name: string; x: number; y: number; group: number; place: number; notable: boolean; socket: boolean };
const nodes = new Map<number, Node>();
for (const n of Object.values<Row>(tree.nodes)) {
  if (n.group == null || n.isMastery || n.isProxy) continue;
  const group = tree.groups[n.group - 1];
  const angle = tree.constants.orbitAnglesByOrbit[n.orbit][n.orbitIndex];
  const orbit = tree.constants.orbitRadii[n.orbit];
  const row = byGraphId.get(n.skill);
  nodes.set(n.skill, {
    id: n.skill,
    name: n.name,
    x: group.x + Math.sin(angle) * orbit,
    y: group.y - Math.cos(angle) * orbit,
    group: n.group,
    place: group.nodes.indexOf(n.skill),
    notable: !!row?.IsNotable && !row.IsJewelSocket && !row.Ascendancy,
    socket: !!n.isJewelSocket && n.name !== "Charm Socket" && !n.noRadius && !n.containJewelSocket,
  });
}

// The client sorts by 32-bit distance and falls back to the order in the tree file.
function candidatesOf(socket: Node): Node[] {
  const distance = (n: Node) => Math.hypot(n.x - socket.x, n.y - socket.y);
  return [...nodes.values()]
    .filter((n) => n !== socket && n.notable && (n.x - socket.x) ** 2 + (n.y - socket.y) ** 2 <= abyss.radius ** 2)
    .sort((a, b) => Math.fround(distance(a)) - Math.fround(distance(b)) || a.group - b.group || a.place - b.place);
}

function placementHash(socketId: number, candidates: Node[]): number {
  let hash = 0;
  candidates.forEach(({ id }, i) => {
    const row = byGraphId.get(id)!;
    const stats = row.Stats.Ids.length;
    hash += row.Stat3Value;
    if (id % 2 === 0) hash += stats;
    if (id % 3 === 0) hash += Math.floor(id / 1000);
    if ((stats + id) % 5 < 2) hash += (socketId % 47) + abyss.version;
    if ((id + row.Stat5Value) % 7 === 6) hash += i + 1 + row.Stat2Value;
  });
  return hash >>> 0;
}

const sockets = slots
  .map((id, slot) => ({ id, slot, node: nodes.get(id) }))
  .filter((s) => s.node?.socket)
  .map(({ id, slot, node }) => {
    const candidates = candidatesOf(node!);
    const ids = candidates.map((n) => n.id);
    return { id, slot, candidates: ids, hash: placementHash(id, candidates), key: ids.length && ids[0] % 2 === 1 ? ids.at(-1)! : id };
  })
  .filter((s) => s.candidates.length);

const overrides = passives
  .filter((p) => p.Id.startsWith("AbyssJewelHistoricOverrideNotable"))
  .map((p) => ({
    id: p.Id as string,
    name: p.Name as string,
    hash: p.PassiveSkillGraphId as number,
    icon: p.Icon_DDSFile as string,
    stats: (p.Stats.Ids as string[]).map((id, i) => [id, p[`Stat${i + 1}Value`]] as const),
  }));

const rolls = mods
  .filter((x) => x.Id.startsWith("HistoricAbyssJewel") && x.Stat1?.Id.startsWith("local_") && x.Stat1Value[1] > 0)
  .map((x) => ({ stat: x.Stat1.Id as string, max: x.Stat1Value[1] as number }));

const q = (s: string) => JSON.stringify(s);
const lines = ["-- Generated by scripts/timeless.ts, do not edit", "return {", "\tjewels = {"];
for (const j of jewels) {
  lines.push(`\t\t${j.type} = {`, `\t\t\tversion = ${j.version}, revision = ${j.revision}, seedMin = ${j.seedMin}, seedMax = ${j.seedMax},`, "\t\t\tpool = {");
  for (const p of j.pool) lines.push(`\t\t\t\t{ id = ${q(p.id)}, weight = ${p.weight} },`);
  lines.push("\t\t\t},", "\t\t},");
}
lines.push("\t},", "\tsockets = {");
for (const s of sockets) lines.push(`\t\t[${s.id}] = { slot = ${s.slot}, hash = ${s.hash}, key = ${s.key}, candidates = { ${s.candidates.join(", ")} } },`);
lines.push("\t},", "\toverrides = {");
for (const o of overrides) {
  lines.push(
    `\t\t{ id = ${q(o.id)}, hash = ${o.hash}, dn = ${q(o.name)}, icon = ${q(o.icon)}, stats = { ${o.stats.map(([id, v]) => `[${q(id)}] = ${v}`).join(", ")} } },`,
  );
}
lines.push("\t},", "\trolls = {");
for (const r of rolls) lines.push(`\t\t{ stat = ${q(r.stat)}, max = ${r.max} },`);
lines.push("\t},", "}", "");
writeFileSync(join(treeDir, "timeless.lua"), lines.join("\n"));
console.log(`${version}: ${jewels.map((j) => `${j.type} ${j.seedMin}-${j.seedMax}, ${j.pool.length} notables`).join("; ")}; ${sockets.length} sockets, ${overrides.length} desecrated notables`);
console.log("next: bun run sync:poe2, then cargo test -p pob-engine --test timeless_jewels");
