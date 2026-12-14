import { cpus } from "node:os";

const args = process.argv.slice(2);
const flag = (name: string) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : undefined;
};
const games = flag("--game") ? [flag("--game")!] : ["poe2", "poe1"];
const pool = Number(flag("--pool") ?? Math.max(1, Math.min(4, Math.floor(cpus().length / 2))));
const tolerance = Number(flag("--tolerance") ?? 3);
const ROOTS: Record<string, string> = { poe2: "src-tauri/resources/pob", poe1: "src-tauri/resources/pob1" };
const RANGES = { evade: [10, 70], armour: [20, 85] } as const;

const LUA = `
local B = __bridge
local rows = {}
for path in io.lines(os.getenv("POB_IDENTITY_LIST")) do
	local ok, i = pcall(function()
		local f = assert(io.open(path, "rb"))
		local x = f:read("*a")
		f:close()
		B.load_build_xml({ xml = x, name = "identity" })
		return B.build_summary({ identity = true }).identity
	end)
	rows[#rows + 1] = ok and { evade = i.evadeChance, armour = i.armourReduction } or { err = tostring(i):sub(1, 200) }
end
return rows
`;

const bridge = await Bun.file("crates/pob-engine/lua/bridge.lua").text();
const cutsLine = bridge.match(/^identityUtil\.CUTS = .*$/m)?.[0];
if (!cutsLine) throw new Error("identityUtil.CUTS not found in bridge.lua");
const current = (game: string, layer: string) => Number(cutsLine.match(new RegExp(`${game} = \\{[^}]*${layer} = (\\d+)`))?.[1]);

const versionKey = (v: string) => v.split("_").map((p) => p.padStart(4, "0")).join("_");
const HOURS: Record<string, number> = { hour: 1, day: 24, week: 168 };
const snapshotOrder = (path: string) => {
  const snapshot = path.split("/")[1] ?? "";
  const relative = snapshot.match(/^(hour|day|week)-(\d+)$/);
  if (relative) return HOURS[relative[1]] * Number(relative[2]);
  const date = Date.parse(snapshot);
  return Number.isNaN(date) ? 0 : date;
};

const otsu = (values: number[], lo: number, hi: number) => {
  let best = lo;
  let bestVar = -1;
  for (let t = lo; t <= hi; t++) {
    const a = values.filter((v) => v < t);
    const b = values.filter((v) => v >= t);
    if (!a.length || !b.length) continue;
    const ma = a.reduce((s, v) => s + v, 0) / a.length;
    const mb = b.reduce((s, v) => s + v, 0) / b.length;
    const between = a.length * b.length * (ma - mb) ** 2;
    if (between > bestVar) {
      bestVar = between;
      best = t;
    }
  }
  return best;
};

const build = Bun.spawnSync(["cargo", "build", "--release", "-p", "pob-engine", "--bin", "pobctl"], { stdout: "inherit", stderr: "inherit" });
if (build.exitCode !== 0) process.exit(build.exitCode ?? 1);
const pobctl = `target/release/pobctl${process.platform === "win32" ? ".exe" : ""}`;
const tmp = `${process.cwd()}/target/identity-cuts`.replace(/\\/g, "/");
await Bun.$`mkdir -p ${tmp}`.quiet();

let moved = false;
const proposed: Record<string, Record<string, number>> = {};

for (const game of games) {
  const indexFile = Bun.file(`corpus/${game}/index.json`);
  if (!(await indexFile.exists())) throw new Error(`corpus/${game}/index.json missing: clone or link pobredux/corpus at corpus/`);
  const index = await indexFile.json();
  const latest = new Map<string, any>();
  for (const s of index.stages) {
    if (s.kind !== "ladder" || s.gear !== "full" || s.duplicateOf || !s.xml) continue;
    const key = `${s.path.split("/")[0]}/${s.path.split("/").pop()}`;
    const prev = latest.get(key);
    if (!prev || snapshotOrder(s.path) > snapshotOrder(prev.path)) latest.set(key, s);
  }
  const files: { path: string; version: string }[] = [];
  for (const s of latest.values()) {
    const path = `corpus/${game}/${s.xml}`;
    const version = (await Bun.file(path).text()).match(/treeVersion="([^"]+)"/)?.[1] ?? "";
    files.push({ path, version });
  }
  const newest = files.map((f) => f.version).sort((a, b) => versionKey(b).localeCompare(versionKey(a)))[0];
  const paths = files.filter((f) => f.version === newest).map((f) => `${process.cwd()}/${f.path}`.replace(/\\/g, "/"));

  const chunks = Array.from({ length: pool }, (_, c) => paths.filter((_, i) => i % pool === c)).filter((c) => c.length);
  const results = await Promise.all(
    chunks.map(async (chunk, c) => {
      const list = `${tmp}/${game}-${c}.txt`;
      await Bun.write(list, chunk.join("\n"));
      const proc = Bun.spawn([pobctl, "--pob-root", ROOTS[game], "eval", LUA], {
        env: { ...process.env, POB_IDENTITY_LIST: list },
        stdout: "pipe",
        stderr: "pipe",
      });
      const [out, err] = await Promise.all([new Response(proc.stdout).text(), new Response(proc.stderr).text()]);
      await proc.exited;
      const start = out.search(/^\[/m);
      if (start < 0) throw new Error(`${game} chunk ${c}: no result from pobctl\n${(out + err).slice(-1500)}`);
      return JSON.parse(out.slice(start)) as { evade?: number; armour?: number; err?: string }[];
    }),
  );
  const rows = results.flat();
  const ok = rows.filter((r) => r.err === undefined);
  console.log(`\n${game}: ${ok.length} ladder characters on tree ${newest} (latest snapshot each), ${rows.length - ok.length} failed to load`);
  proposed[game] = {};
  for (const layer of ["evade", "armour"] as const) {
    const values = ok.map((r) => r[layer] ?? 0);
    const gap = otsu(values, ...RANGES[layer]);
    const cut = current(game, layer);
    const above = values.filter((v) => v >= gap).length;
    const shift = Math.abs(gap - cut);
    if (shift > tolerance) moved = true;
    proposed[game][layer] = gap;
    console.log(`  ${layer.padEnd(6)} cut ${String(cut).padStart(3)}  gap ${String(gap).padStart(3)}  ${shift > tolerance ? "MOVED" : "ok   "}  ${above} of ${values.length} at or above the gap`);
  }
}

if (moved) {
  const p = (g: string, l: string) => proposed[g]?.[l] ?? current(g, l);
  console.log(`\nA gap moved by more than ${tolerance}. Review it, then set in crates/pob-engine/lua/bridge.lua:`);
  console.log(`identityUtil.CUTS = { poe2 = { evade = ${p("poe2", "evade")}, armour = ${p("poe2", "armour")} }, poe1 = { evade = ${p("poe1", "evade")}, armour = ${p("poe1", "armour")} } }`);
  process.exit(1);
}
console.log("\nEvery cut sits in its gap.");
