export type SourceCredit = { title: string; author: string; site: string; url: string; buildUrl: string };

// The build's notes carry the source, so PoB saves it with the build and Share finds it after reopening.
const MARK = "== Based on ==";
// src-tauri/src/tools.rs `with_credit` writes the same block for the assistant's load_build.
const FIELDS = [["Title", "title"], ["Author", "author"], ["Site", "site"], ["Page", "url"], ["Build", "buildUrl"]] as const;

export function withAttribution(notes: string, source: SourceCredit): string {
  if (readAttribution(notes)) return notes;
  const lines = FIELDS.map(([label, key]) => [label, source[key].replace(/\s+/g, " ").trim()]).filter(([, value]) => value);
  const block = [MARK, ...lines.map(([label, value]) => `${label}: ${value}`)].join("\n");
  const kept = notes.trimEnd();
  return kept ? `${kept}\n\n${block}` : block;
}

export function readAttribution(notes: string): SourceCredit | null {
  const at = notes.lastIndexOf(MARK);
  if (at < 0) return null;
  const lines = notes.slice(at + MARK.length).split("\n").slice(1, FIELDS.length + 1);
  const source = { title: "", author: "", site: "", url: "", buildUrl: "" };
  for (const [label, key] of FIELDS) source[key] = lines.find((l) => l.startsWith(`${label}: `))?.slice(label.length + 2).trim() ?? "";
  return source.buildUrl || source.site ? source : null;
}

export function sourceAttribution(source: SourceCredit, by = (title: string, author: string) => `${title} by ${author}`): string {
  const name = source.title && source.author ? by(source.title, source.author) : source.title || source.author;
  const head = name && source.site ? `${name} (${source.site})` : name || source.site;
  return [head, source.url || source.buildUrl].filter(Boolean).join(" · ");
}

export function shareAllowed(credit: SourceCredit | null, rights: boolean): boolean {
  return !credit || rights;
}

export function creditedNotes(notes: string, credit: SourceCredit, line: string): string {
  if (notes.includes(credit.url || credit.buildUrl || line)) return notes;
  return (notes.trim() ? `${line}\n\n${notes}` : line).slice(0, 2000);
}

const link = (s: string | null | undefined) => (s && /^https?:\/\/\S+$/i.test(s.trim()) ? s.trim().replace(/#.*$/, "") : "");

export function creditFor(page: string, found: { site: string; title?: string; author?: string; buildUrl?: string | null }): SourceCredit | null {
  const url = link(page);
  if (!url) return null;
  return { title: found.title ?? "", author: found.author ?? "", site: found.site, url, buildUrl: found.buildUrl === undefined ? url : link(found.buildUrl) };
}
