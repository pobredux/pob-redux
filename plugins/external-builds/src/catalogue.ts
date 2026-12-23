import type { BuildSource } from "$lib/plugin-api";
import type { Card } from "./feeds";

// Only direct share routes may fetch; other links are attribution only.
export function fromSite(raw: string): Card {
  const u = new URL(raw.trim());
  if (u.protocol !== "https:" || u.username || u.password || u.port || u.search || u.href.length > 2048 ||
      !/^(?:[a-z0-9-]+\.)+[a-z]{2,63}$/.test(u.hostname) || /\.(local|internal|localhost)$/.test(u.hostname)) throw new Error("source_invalid_url");
  u.hash = "";
  const share = /^(?:(?:pobb\.in|pastebinp?\.com|rentry\.co)\/|pob\.codes\/b\/|poe2?db\.tw\/pob\/|maxroll\.gg\/poe2?\/pob\/|poe\.ninja\/(?:poe[12]\/)?pob\/|poe2\.ninja\/pob\/)[a-zA-Z0-9_-]{1,128}\/?$/.test(u.hostname + u.pathname);
  return { provider: share ? "share" : "browser", title: u.hostname, author: u.hostname, url: u.href, buildUrl: u.href, catalogue: u.href };
}

export function manualBuild(source: string, raw: string): BuildSource {
  let u: URL;
  try { u = new URL(raw.trim()); }
  catch { throw new Error("source_invalid_url"); }
  if (u.protocol !== "https:" || u.username || u.password || u.port || u.search) throw new Error("source_invalid_url");
  const paths: Record<string, RegExp> = {
    maxroll: /^\/poe2\/(?:build-guides|planner)\/[a-zA-Z0-9_-]{1,180}\/?$/,
    mobalytics: /^\/poe-2\/builds\/[a-zA-Z0-9_-]{1,180}\/?$/,
    ninja: /^\/poe2\/profile\/[^/]+\/[a-z0-9-]+\/character\/[^/]+\/?$/,
  };
  const hosts: Record<string, string> = { maxroll: "maxroll.gg", mobalytics: "mobalytics.gg", ninja: "poe.ninja" };
  if (u.hostname !== hosts[source] || !paths[source]?.test(u.pathname)) throw new Error("source_invalid_guide");
  u.hash = "";
  return { title: decodeURIComponent(u.pathname.split("/").filter(Boolean).at(-1)!).replaceAll("-", " "), author: u.hostname, url: u.href, buildUrl: u.href, catalogue: u.href };
}
