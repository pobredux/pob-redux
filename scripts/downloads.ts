// Uploading needs R2_ACCOUNT_ID, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY and R2_BUCKET; checking needs nothing.
import { S3Client } from "bun";

const BASE = "https://art.pobredux.com";
const mode = process.argv[2];
if (mode !== "check" && mode !== "upload") {
  console.error("usage: bun scripts/downloads.ts check | upload");
  process.exit(2);
}

/** R2 key -> where the file is on disk here, and its type. */
const files = new Map<string, { source: string; type: string }>();
for (const game of ["poe1", "poe2"]) {
  const art = Bun.file(`trees/${game}/art.json`);
  if (!(await art.exists())) continue;
  for (const [rel, { hash }] of Object.entries(((await art.json()) as { files: Record<string, { hash: string }> }).files)) {
    const ext = rel.slice(rel.lastIndexOf(".") + 1);
    files.set(`tree/${hash}.${ext}`, { source: `target/tree-art/store/${hash}.${ext}`, type: ext === "png" ? "image/png" : "image/webp" });
  }
}
for (const root of ["pob", "pob1"]) {
  const list = Bun.file(`src-tauri/resources/${root}/downloads.json`);
  if (!(await list.exists())) continue;
  for (const [rel, { hash }] of Object.entries(((await list.json()) as { files: Record<string, { hash: string }> }).files)) {
    files.set(`data/${hash}`, { source: `src-tauri/resources/${root}-data/${rel}`, type: "application/octet-stream" });
  }
}
for (const game of ["poe1", "poe2"]) {
  const manifest = Bun.file(`locales/${game}.json`);
  if (!(await manifest.exists())) continue;
  for (const [loc, { hash }] of Object.entries(((await manifest.json()) as { files: Record<string, { hash: string }> }).files)) {
    files.set(`locales/${hash}.json.zst`, { source: `target/locales/${game}/${loc}.json.zst`, type: "application/zstd" });
  }
}
const TYPES: Record<string, string> = { json: "application/json", webp: "image/webp", png: "image/png" };
for await (const manifest of new Bun.Glob("plugins/*/data.json").scan(".")) {
  const id = manifest.split(/[\\/]/)[1]!;
  const data = (await Bun.file(manifest).json()) as Record<string, Record<string, { hash: string }>>;
  for (const list of Object.values(data)) {
    for (const [rel, { hash }] of Object.entries(list)) {
      const dot = rel.lastIndexOf(".");
      const ext = dot < 0 ? "bin" : rel.slice(dot + 1);
      files.set(`plugin/${hash}.${ext}`, { source: `target/plugin-data/${id}/store/${hash}.${ext}`, type: TYPES[ext] ?? "application/octet-stream" });
    }
  }
}

async function pool<T>(items: T[], work: (item: T) => Promise<void>, size = 16) {
  let next = 0;
  await Promise.all(Array.from({ length: size }, async () => {
    while (next < items.length) await work(items[next++]!);
  }));
}

if (mode === "check") {
  const missing: string[] = [];
  await pool([...files.keys()], async (key) => {
    let status = 0;
    for (let attempt = 0; attempt < 4; attempt++) {
      if (attempt) await Bun.sleep(1000 * 2 ** attempt);
      status = (await fetch(`${BASE}/${key}`, { method: "HEAD" }).catch(() => null))?.status ?? 0;
      // A CI runner sometimes gets a refusal or a timeout for a file that is there; only a 404 means missing.
      if ((status >= 200 && status < 300) || status === 404) break;
    }
    if (status < 200 || status >= 300) missing.push(`${key} (${status || "no response"})`);
  });
  console.log(`${files.size - missing.length} of ${files.size} downloadable files are on R2`);
  if (missing.length) {
    console.error(`missing: ${missing.slice(0, 10).join(", ")}${missing.length > 10 ? ", ..." : ""}`);
    console.error("run `bun scripts/downloads.ts upload` after `bun run sync`");
    process.exit(1);
  }
} else {
  const env = (name: string) => process.env[name] || (() => { throw new Error(`${name} is not set`); })();
  const s3 = new S3Client({
    accessKeyId: env("R2_ACCESS_KEY_ID"),
    secretAccessKey: env("R2_SECRET_ACCESS_KEY"),
    bucket: env("R2_BUCKET"),
    endpoint: `https://${env("R2_ACCOUNT_ID")}.r2.cloudflarestorage.com`,
  });
  const existing = new Set<string>();
  for (const prefix of ["tree/", "data/", "locales/", "plugin/"]) {
    let continuationToken: string | undefined;
    do {
      const page = await s3.list({ prefix, continuationToken });
      for (const item of page.contents ?? []) existing.add(item.key);
      continuationToken = page.isTruncated ? page.nextContinuationToken : undefined;
    } while (continuationToken);
  }
  const todo = [...files].filter(([key]) => !existing.has(key));
  let bytes = 0;
  await pool(todo, async ([key, { source, type }]) => {
    const file = Bun.file(source);
    if (!(await file.exists())) throw new Error(`${source} is missing; run \`bun run sync\` first`);
    bytes += file.size;
    await s3.write(key, file, { type });
  });
  console.log(`uploaded ${todo.length} files (${(bytes / 1048576).toFixed(1)} MB), ${files.size - todo.length} already on R2`);
}
