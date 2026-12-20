import type { BuildSource } from "$lib/plugin-api";

export type Entry = BuildSource & {
  guideOnly?: boolean;
  change?: string; className?: string; ascendancy?: string; patch?: string; league?: string; skill?: string;
};
export type Feed = { items: Entry[]; fetched: number };
export type Card = Entry & { provider: string };
export const names: Record<string, string> = {
  app1: "PoEBuilds.app", app2: "PoEBuilds.app", vault1: "PoE Vault", vault2: "PoE2 Vault",
  archives: "PoB Archives", infinity: "InfinityBuilds", finder: "BuildFinder", lootkeeper: "LootKeeper", buildsnet: "PoE Builds",
  pohx: "Pohx", quantrik: "Quantrik", maxroll: "Maxroll", mobalytics: "Mobalytics", poe2brain: "PoE2Brain", ninja: "poe.ninja",
};
export function searchWords(labels: (string | undefined)[], query: string) {
  const fold = (value: string) => value.normalize("NFC").replace(/[İı]/g, "i").toLowerCase();
  const text = fold(labels.join(" "));
  return fold(query.trim()).split(/\s+/).every(term => text.includes(term));
}

export function pageCards(cards: Card[], index: number) {
  const size = 36;
  const pages = Math.max(1, Math.ceil(cards.length / size));
  const page = Math.max(0, Math.min(index, pages - 1));
  return { page, pages, items: cards.slice(page * size, (page + 1) * size) };
}

export const ttl = 30 * 60_000;
const key = (b: Entry) => b.buildUrl.split("#")[0].replace(/\/$/, "");

export function updateFeed(old: Feed | undefined, entries: Entry[], fetched: number): Feed {
  const previous = new Map(old?.items.map(b => [key(b), b]));
  const items = entries.map(b => {
    const before = previous.get(key(b));
    const changed = before && (Object.keys({ ...before, ...b }) as (keyof Entry)[]).some(k => k !== "change" && before[k] !== b[k]);
    return { ...b, change: !old ? undefined : !before ? "new" : changed ? "updated" : undefined };
  });
  return { items, fetched };
}

export function mergeFeeds(feeds: Record<string, Feed>, providers = Object.keys(feeds)): Card[] {
  const seen = new Map<string, Card>();
  for (const provider of providers) {
    const feed = feeds[provider];
    if (!feed) continue;
    for (const b of feed.items) if (!seen.has(key(b))) seen.set(key(b), { ...b, provider });
  }
  return [...seen.values()];
}

export function classify(b: Entry, classes: { name: string; ascendancies: string[] }[]) {
  if (b.ascendancy) {
    const parent = classes.find(c => c.ascendancies.includes(b.ascendancy!));
    return { className: b.className || parent?.name, ascendancy: b.ascendancy };
  }
  const words = ` ${[b.ascendancy, b.className, b.title].join(" ").toLowerCase().replace(/[^a-z]+/g, " ")} `;
  const match = (name: string) => !!name && words.includes(` ${name.toLowerCase()} `);
  for (const c of classes) {
    const asc = c.ascendancies.find(match);
    if (asc) return { className: c.name, ascendancy: asc };
  }
  return { className: b.className || classes.find(c => match(c.name))?.name, ascendancy: b.ascendancy };
}

const release = "https://github.com/lifan-builds/poe2brain/releases/tag/build-index";
const share = /^https:\/\/pobb\.in\/[A-Za-z0-9_-]{1,128}$/;
const routes: Record<string, { catalogue: string; build: RegExp; guide?: boolean }> = {
  pohx: { catalogue: "https://pohx.net/", build: share },
  quantrik: { catalogue: "https://gist.github.com/Quantrik/fa28c91162b907b74951d359b8aba307", build: share },
  poe2brain: { catalogue: release, build: /^https:\/\/poe2brain\.clifan\.com\/guides\/[a-z0-9-]{1,128}\/PoB2_ShareCode\.txt$/ },
  app1: { catalogue: "https://poebuilds.app/sitemap.xml", guide: true, build: /^https:\/\/poebuilds\.app\/poe1\/builds\/[a-z0-9]+(?:-[a-z0-9]+)*\/$/ },
  app2: { catalogue: "https://poebuilds.app/sitemap.xml", guide: true, build: /^https:\/\/poebuilds\.app\/builds\/[a-z0-9]+(?:-[a-z0-9]+)*\/$/ },
  vault1: { catalogue: "https://www.poe-vault.com/guides/builds-for-path-of-exile", guide: true, build: /^https:\/\/www\.poe-vault\.com\/guides\/[a-z0-9]+(?:-[a-z0-9]+)*-build-?guide$/ },
  vault2: { catalogue: "https://www.poe2vault.com/sitemaps/builds.xml", guide: true, build: /^https:\/\/www\.poe2vault\.com\/builds\/[a-z0-9]+(?:-[a-z0-9]+)*$/ },
};

function validEntry(b: Entry, route: typeof routes[string]) {
  return b && typeof b === "object" && !Array.isArray(b) &&
    typeof b.title === "string" && typeof b.author === "string" &&
    b.catalogue === route.catalogue && typeof b.buildUrl === "string" && b.buildUrl.length <= 220 && route.build.test(b.buildUrl) &&
    b.url === (route.guide ? b.buildUrl : route.catalogue) && (b.guideOnly === undefined ? false : b.guideOnly) === !!route.guide &&
    (b.change === undefined || b.change === "new" || b.change === "updated") &&
    [b.className, b.ascendancy, b.patch, b.league, b.skill].every(v => v === undefined || typeof v === "string");
}

export function cached(id: string): Feed | undefined {
  if (!Object.hasOwn(routes, id)) return;
  try {
    const f: Feed = JSON.parse(localStorage.getItem(`external-builds:1:${id}`) ?? "null");
    if (f && Number.isSafeInteger(f.fetched) && f.fetched >= 0 && f.fetched <= Date.now() &&
      Array.isArray(f.items) && f.items.length && f.items.length <= 1000 && f.items.every(b => validEntry(b, routes[id]))) return f;
  } catch { /* Corrupt or unavailable storage: refresh from the provider. */ }
}

export function save(id: string, feed: Feed) {
  try { localStorage.setItem(`external-builds:1:${id}`, JSON.stringify(feed)); }
  catch { /* The in-memory catalogue remains usable. */ }
}
