import { spawnSync } from "node:child_process";
import { existsSync, readdirSync } from "node:fs";
import { basename, join } from "node:path";

// tauri-bundler 3.0.0-alpha.5 copies these, but CEF 154 links ANGLE into libcef.so and ships neither; drop with tauri-apps/tauri#16702.
const STUBS = ["libEGL.so", "libGLESv2.so"];

if (process.platform !== "linux") process.exit(0);

const children = (dir: string) => (existsSync(dir) ? readdirSync(dir).map((name) => join(dir, name)) : []);

const cefPath = process.env.CEF_PATH;
const target = process.env.CARGO_TARGET_DIR ?? "target";
const candidates = [
  ...(cefPath ? [cefPath, ...children(cefPath).flatMap(children)] : []),
  ...children(target)
    .flatMap((profile) => children(join(profile, "build")))
    .filter((dir) => basename(dir).startsWith("cef-dll-sys-"))
    .flatMap((dir) => children(join(dir, "out"))),
];
const distributions = candidates.filter((dir) => existsSync(join(dir, "libcef.so")));

if (!distributions.length) {
  console.warn("cef-stubs: no CEF distribution found under CEF_PATH or the cargo target dir");
}
for (const dir of distributions) {
  for (const name of STUBS) {
    const path = join(dir, name);
    if (existsSync(path)) continue;
    const cc = spawnSync("cc", ["-shared", "-o", path, "-x", "c", "/dev/null"], { stdio: "inherit" });
    if (cc.status !== 0) process.exit(cc.status ?? 1);
    console.log(`cef-stubs: wrote ${path}`);
  }
}
