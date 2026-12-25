import type { Game } from "$lib/state/game.svelte";

export type ImportCheck =
  | { kind: "build"; game: Game; cls: string | null; asc: string | null; level: number | null }
  | { kind: "link"; site: string }
  | { kind: "bad"; why: "unknown" | "damaged" | "site" | "copyCode" | "notBuild" };

const MAX_XML = 32 * 1024 * 1024;
const SOLVED_EXILE = /^https?:\/\/(app\.|www\.)?solvedexile\.com(\/|$)/i;
const bad = (why: Extract<ImportCheck, { kind: "bad" }>["why"]): ImportCheck => ({ kind: "bad", why });

function readXml(xml: string): ImportCheck {
  const root = /<PathOfBuilding(2?)[\s>]/.exec(xml);
  const attrs = root && /<Build\s([^>]*)>/.exec(xml.slice(root.index))?.[1];
  if (!root || attrs == null) return bad("notBuild");
  const attr = (name: string) => new RegExp(`(?:^|\\s)${name}="([^"]*)"`).exec(attrs)?.[1] || null;
  const named = (name: string) => (attr(name) === "None" ? null : attr(name));
  return { kind: "build", game: root[1] ? "poe2" : "poe1", cls: named("className"), asc: named("ascendClassName"), level: Number(attr("level")) || null };
}

async function inflate(bytes: Uint8Array<ArrayBuffer>): Promise<string> {
  const reader = new Blob([bytes]).stream().pipeThrough(new DecompressionStream("deflate")).getReader();
  const decoder = new TextDecoder();
  let xml = "";
  for (let size = 0; size < MAX_XML; ) {
    const { done, value } = await reader.read();
    if (done) return xml;
    size += value.length;
    xml += decoder.decode(value, { stream: true });
  }
  await reader.cancel();
  return xml;
}

/** What the Import box holds, told from the text alone; `siteOf` names the site of a link the app can read. */
export async function checkImport(input: string, siteOf: (url: string) => Promise<string | null>): Promise<ImportCheck | null> {
  const text = input.trim();
  if (!text) return null;
  if (/^https?:\/\//i.test(text)) {
    if (SOLVED_EXILE.test(text)) return bad("copyCode");
    const site = await siteOf(text);
    return site ? { kind: "link", site } : bad("site");
  }
  if (text.startsWith("<")) return readXml(text);
  const code = text.replace(/\s+/g, "").replace(/-/g, "+").replace(/_/g, "/").replace(/=+$/, "");
  if (code.length < 40 || /[^A-Za-z0-9+/]/.test(code)) return bad("unknown");
  try {
    const bytes = Uint8Array.from(atob(code), (c) => c.charCodeAt(0));
    if ((bytes[0] & 15) !== 8 || ((bytes[0] << 8) | bytes[1]) % 31 !== 0) return bad("unknown");
    return readXml(await inflate(bytes));
  } catch {
    return bad("damaged");
  }
}
