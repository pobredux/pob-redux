import { paintPobText } from "./pobtext";

export type NoteSpan =
  | { kind: "text" | "bold" | "code"; text: string; color: string | null }
  | { kind: "link"; text: string; href: string }
  | { kind: "reference"; text: string; key: string; index: number; color: null };

export type NoteItem = { marker: string; depth: number; spans: NoteSpan[] };

export type NoteBlock =
  | { kind: "line"; spans: NoteSpan[] }
  | { kind: "h"; level: number; anchor: string; spans: NoteSpan[] }
  | { kind: "list"; items: NoteItem[] }
  | { kind: "table"; head: NoteSpan[][]; rows: NoteSpan[][][] }
  | { kind: "pre"; text: string }
  | { kind: "details"; title: NoteSpan[]; blocks: NoteBlock[] }
  | { kind: "footnotes"; notes: NoteFootnote[] }
  | { kind: "rule" };

type NoteFootnote = { key: string; spans: NoteSpan[]; references: number[] };
type Raw = { kind: "text" | "bold" | "code"; text: string } | { kind: "link"; text: string; href: string } | { kind: "reference"; text: string; key: string };

const CODES = /^(?:\^x[0-9a-fA-F]{6}|\^[0-9])*/;
const FENCE = /^\s*```/;
const HEADING = /^(#{1,6})\s+(.*?)(?:\s+#+)?\s*$/;
const RULE = /^\s*([-*_])(?:\s*\1){2,}\s*$/;
const ITEM = /^(\s*)([-*+•]|\d{1,9}[.)])\s+(.*)$/;
const SEPARATOR = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;
const INLINE = /!?\[([^\]\n]*)\]\((https?:\/\/[^\s)]+|#[^\s)]+)\)|\[\^([a-zA-Z0-9_-]+)\]|\*\*([^*\s](?:.*?[^*\s])?)\*\*|`([^`]+)`|(https?:\/\/[^\s<>"'`^]+)/g;
const SECTION = /^\s*:::\s+details\s+(\S.*)\s*$/;
const END_SECTION = /^\s*:::\s*$/;
const FOOTNOTE = /^\[\^([a-zA-Z0-9_-]+)\]:[ \t]+(\S.*)$/;
const ANCHOR = /\s+\{#([\p{L}\p{N}_-]+)\}$/u;

function inline(text: string): Raw[] {
  const out: Raw[] = [];
  let last = 0;
  for (const hit of text.matchAll(INLINE)) {
    const at = hit.index ?? 0;
    if (at > last) out.push({ kind: "text", text: text.slice(last, at) });
    if (hit[2] !== undefined) out.push({ kind: "link", text: hit[1], href: hit[2] });
    else if (hit[3] !== undefined) out.push({ kind: "reference", text: hit[0], key: hit[3] });
    else if (hit[4] !== undefined) out.push({ kind: "bold", text: hit[4] });
    else if (hit[5] !== undefined) out.push({ kind: "code", text: hit[5] });
    else {
      const href = hit[6].replace(/[.,;:!?)\]]+$/, "");
      out.push({ kind: "link", text: "", href });
      if (href.length < hit[6].length) out.push({ kind: "text", text: hit[6].slice(href.length) });
    }
    last = at + hit[0].length;
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) });
  return out;
}

/** PoB colour codes hold until the next code, across lines and blocks. */
function painter(references: Map<string, number[]>) {
  let color: string | null = null;
  let index = 0;
  return (text: string, referenceList: Map<string, number[]> | null = references): NoteSpan[] => {
    const out: NoteSpan[] = [];
    for (const r of inline(text)) {
      if (r.kind === "reference") {
        if (!referenceList) {
          out.push({ kind: "text", text: r.text, color });
          continue;
        }
        const ids = referenceList.get(r.key) ?? [];
        ids.push(++index);
        referenceList.set(r.key, ids);
        out.push({ ...r, color: null, index });
        continue;
      }
      const painted = paintPobText(r.text, color);
      color = painted.color;
      if (r.kind === "link") out.push({ kind: "link", text: painted.spans.map((s) => s.text).join(""), href: r.href });
      else for (const s of painted.spans) out.push({ kind: r.kind, text: s.text, color: s.color });
    }
    return out;
  };
}

function cells(line: string): string[] {
  return line.trim().replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
}

function split(raw: string): [lead: string, rest: string] {
  const lead = CODES.exec(raw)?.[0] ?? "";
  return [lead, raw.slice(lead.length)];
}

const isTableStart = (line: string, next: string | undefined) =>
  line.includes("|") && next !== undefined && next.includes("|") && SEPARATOR.test(next) && cells(line).length === cells(next).length;

function sectionEnds(lines: string[]) {
  const ends = new Map<number, number>();
  const open: number[] = [];
  let code = false;
  for (const [i, raw] of lines.entries()) {
    if (FENCE.test(split(raw)[1])) {
      code = !code;
      continue;
    }
    if (code) continue;
    if (SECTION.test(raw)) open.push(i);
    else if (END_SECTION.test(raw)) {
      const start = open.pop();
      if (start !== undefined) ends.set(start, i);
    }
  }
  return ends;
}

export function parseNotes(text: string): NoteBlock[] {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const references = new Map<string, number[]>();
  const referencesInNotes = new Map<string, number[]>();
  const paint = painter(references);
  const ends = sectionEnds(lines);
  const anchors = new Set<string>();
  const notes = new Map<string, NoteSpan[]>();

  const root: NoteBlock[] = [];
  const sections: { end: number; parent: NoteBlock[] }[] = [];
  let blocks = root;
  for (let i = 0; i < lines.length; i++) {
    const open = sections.at(-1);
    if (open?.end === i) {
      blocks = open.parent;
      sections.pop();
      continue;
    }
    const close = ends.get(i);
    const section = close !== undefined && sections.length < 12 ? SECTION.exec(lines[i]) : null;
    if (section && close !== undefined) {
      const nested: NoteBlock[] = [];
      blocks.push({ kind: "details", title: paint(section[1].trim(), null), blocks: nested });
      sections.push({ end: close, parent: blocks });
      blocks = nested;
      continue;
    }
    const [lead, line] = split(lines[i]);
    const note = FOOTNOTE.exec(line);
    if (note && !notes.has(note[1])) {
      notes.set(note[1], paint(lead + note[2], referencesInNotes));
      continue;
    }
    if (FENCE.test(line)) {
      paint(lead);
      const body: string[] = [];
      i++;
      while (i < lines.length && !FENCE.test(split(lines[i])[1])) body.push(lines[i++]);
      blocks.push({ kind: "pre", text: body.join("\n") });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      const explicit = ANCHOR.exec(heading[2]);
      const spans = paint(lead + heading[2].slice(0, explicit?.index));
      const title = spans.map((s) => s.text).join("");
      const slug = explicit?.[1] ?? (title.normalize("NFC").toLowerCase().replace(/[^\p{L}\p{N}_-]+/gu, "-").replace(/^-+|-+$/g, "") || "section");
      let anchor = slug;
      for (let n = 2; anchors.has(anchor); n++) anchor = `${slug}-${n}`;
      anchors.add(anchor);
      blocks.push({ kind: "h", level: heading[1].length, anchor, spans });
      continue;
    }
    if (RULE.test(line)) {
      paint(lead);
      blocks.push({ kind: "rule" });
      continue;
    }
    if (isTableStart(line, lines[i + 1])) {
      const row = (lead: string, rest: string, width: number) => {
        const texts = cells(rest);
        texts[0] = lead + texts[0];
        while (texts.length < width) texts.push("");
        return texts.map((c) => paint(c));
      };
      const head = row(lead, line, 0);
      const rows: NoteSpan[][][] = [];
      let j = i + 2;
      while (j < lines.length && lines[j].includes("|") && !ends.has(j) && !FOOTNOTE.test(split(lines[j])[1])) {
        const [l, rest] = split(lines[j]);
        rows.push(row(l, rest, head.length));
        j++;
      }
      blocks.push({ kind: "table", head, rows });
      i = j - 1;
      continue;
    }
    if (ITEM.test(line)) {
      const items: NoteItem[] = [];
      let j = i;
      for (; j < lines.length; j++) {
        const [l, rest] = split(lines[j]);
        const hit = ITEM.exec(rest);
        if (!hit || RULE.test(rest)) break;
        const indent = hit[1].replace(/\t/g, "    ").length;
        items.push({ marker: /\d/.test(hit[2]) ? hit[2] : "•", depth: Math.min(Math.floor(indent / 2), 6), spans: paint(l + hit[3]) });
      }
      blocks.push({ kind: "list", items });
      i = j - 1;
      continue;
    }
    blocks.push({ kind: "line", spans: paint(lines[i]) });
  }
  if (notes.size) {
    const keys = new Set([...references.keys(), ...notes.keys()]);
    const footnotes: NoteFootnote[] = [];
    for (const key of keys) {
      const spans = notes.get(key);
      if (spans) footnotes.push({ key, spans, references: [...(references.get(key) ?? []), ...(referencesInNotes.get(key) ?? [])] });
    }
    root.push({ kind: "footnotes", notes: footnotes });
  }
  return root;
}
