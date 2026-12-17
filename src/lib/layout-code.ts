import { isStack, parseRoot, type Node } from "$lib/layout";

export type SharedPage = { title: string; root: Node };

const PREFIX = "pobredux-layout:";
const CODE = /pobredux-layout:([zj])([A-Za-z0-9_-]{4,16384})(?![A-Za-z0-9_-])/;

function rounded(node: Node): Node {
  if (isStack(node)) return { stack: node.stack, active: node.active };
  return { split: node.split, sizes: node.sizes.map((s) => Math.round(s * 1000) / 1000), children: node.children.map(rounded) };
}

function toBase64Url(bytes: Uint8Array) {
  let text = "";
  for (const b of bytes) text += String.fromCharCode(b);
  return btoa(text).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function fromBase64Url(text: string): Uint8Array<ArrayBuffer> {
  const padded = text.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (text.length % 4)) % 4);
  return Uint8Array.from(atob(padded), (c) => c.charCodeAt(0));
}

async function pipe(bytes: Uint8Array<ArrayBuffer>, stream: CompressionStream | DecompressionStream) {
  return new Uint8Array(await new Response(new Blob([bytes]).stream().pipeThrough(stream)).arrayBuffer());
}

export async function layoutCode(page: SharedPage): Promise<string> {
  const json = new TextEncoder().encode(JSON.stringify({ v: 1, t: page.title, r: rounded(page.root) }));
  if (typeof CompressionStream === "undefined") return `${PREFIX}j${toBase64Url(json)}`;
  return `${PREFIX}z${toBase64Url(await pipe(json, new CompressionStream("deflate-raw")))}`;
}

export async function readLayoutCode(text: string): Promise<SharedPage | null> {
  const match = CODE.exec(text);
  if (!match) return null;
  try {
    let bytes: Uint8Array<ArrayBuffer> = fromBase64Url(match[2]);
    if (match[1] === "z") bytes = await pipe(bytes, new DecompressionStream("deflate-raw"));
    const raw = JSON.parse(new TextDecoder().decode(bytes));
    if (!raw || typeof raw !== "object" || raw.v !== 1) return null;
    const root = parseRoot(raw.r);
    if (!root) return null;
    return { title: typeof raw.t === "string" ? raw.t.trim().slice(0, 40) : "", root };
  } catch {
    return null;
  }
}
