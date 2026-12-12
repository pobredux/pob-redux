import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const BUNDLES = [
  { suffix: "_amd64.AppImage", keys: ["linux-x86_64", "linux-x86_64-appimage"] },
  { suffix: "_amd64.deb", keys: ["linux-x86_64-deb"] },
  { suffix: ".x86_64.rpm", keys: ["linux-x86_64-rpm"] },
  { suffix: "_aarch64.AppImage", keys: ["linux-aarch64", "linux-aarch64-appimage"] },
  { suffix: "_arm64.deb", keys: ["linux-aarch64-deb"] },
  { suffix: ".aarch64.rpm", keys: ["linux-aarch64-rpm"] },
];

const args = process.argv.slice(2);
const dryRun = args.includes("--dry-run");
const [tag, repo, feed] = args.filter((a) => !a.startsWith("--"));
if (!tag || !repo || !feed) {
  console.error("usage: beta-feed.mjs <tag> <owner/repo> <feed-tag> [--dry-run]");
  process.exit(2);
}

const gh = (...a) => execFileSync("gh", a, { encoding: "utf8" });

const release = JSON.parse(gh("release", "view", tag, "-R", repo, "--json", "assets,body,publishedAt,isDraft"));
if (release.isDraft && !dryRun) {
  console.error(`::error::${tag} is still a draft, so the feed would point at files nobody can download`);
  process.exit(1);
}
const dir = mkdtempSync(join(tmpdir(), "beta-feed-"));
gh("release", "download", tag, "-R", repo, "-p", "*.sig", "-D", dir);

const platforms = {};
const missing = [];
for (const { suffix, keys } of BUNDLES) {
  const bundle = release.assets.find((a) => a.name.endsWith(suffix));
  const sig = bundle && release.assets.find((a) => a.name === `${bundle.name}.sig`);
  if (!sig) {
    missing.push(...keys);
    continue;
  }
  const entry = { signature: readFileSync(join(dir, sig.name), "utf8"), url: bundle.apiUrl };
  for (const key of keys) platforms[key] = entry;
}
if (missing.length) {
  console.error(`::error::no signed bundle on ${tag} for: ${missing.join(" ")}`);
  process.exit(1);
}

const manifest = {
  version: tag.replace(/^v/, ""),
  notes: release.body,
  pub_date: release.publishedAt ?? new Date().toISOString(),
  platforms,
};
const path = join(dir, "latest.json");
writeFileSync(path, JSON.stringify(manifest, null, 2));

if (dryRun) {
  console.log(JSON.stringify(manifest, null, 2));
  process.exit(0);
}

let feedExists = true;
try {
  gh("release", "view", feed, "-R", repo, "--json", "id");
} catch {
  feedExists = false;
}
if (!feedExists) {
  const sha = gh("api", `repos/${repo}/commits/${tag}`, "--jq", ".sha").trim();
  gh(
    "api", "-X", "POST", `repos/${repo}/releases`,
    "-f", `tag_name=${feed}`, "-f", `target_commitish=${sha}`, "-f", "name=Linux beta update feed",
    "-f", "body=The in-app updater of the Linux beta reads latest.json here. Download the beta itself from the newest v*-beta.* release.",
    "-F", "prerelease=true", "-f", "make_latest=false",
  );
}
gh("release", "upload", feed, path, "-R", repo, "--clobber");
console.log(`${feed} now offers ${manifest.version}: ${Object.keys(platforms).join(" ")}`);
