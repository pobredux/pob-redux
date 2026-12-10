import { paintPobText } from "./pobtext";

export type NoteSpan =
  | { kind: "text" | "bold" | "code"; text: string; color: string | null }
  | { kind: "link"; text: string; href: string };

export type NoteItem = { marker: string; depth: number; spans: NoteSpan[] };

export type NoteBlock =
  | { kind: "line"; spans: NoteSpan[] }
  | { kind: "h"; level: number; spans: NoteSpan[] }
  | { kind: "list"; items: NoteItem[] }
  | { kind: "table"; head: NoteSpan[][]; rows: NoteSpan[][][] }
  | { kind: "pre"; text: string }
  | { kind: "rule" };

type Raw = { kind: "text" | "bold" | "code"; text: string } | { kind: "link"; text: string; href: string };

const CODES = /^(?:\^x[0-9a-fA-F]{6}|\^[0-9])*/;
const FENCE = /^\s*```/;
const HEADING = /^(#{1,6})\s+(.*?)(?:\s+#+)?\s*$/;
const RULE = /^\s*([-*_])(?:\s*\1){2,}\s*$/;
const ITEM = /^(\s*)([-*+•]|\d{1,9}[.)])\s+(.*)$/;
const SEPARATOR = /^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$/;
const INLINE = /!?\[([^\]\n]*)\]\((https?:\/\/[^\s)]+)\)|\*\*([^*\s](?:.*?[^*\s])?)\*\*|`([^`]+)`|(https?:\/\/[^\s<>"'`^]+)/g;

function inline(text: string): Raw[] {
  const out: Raw[] = [];
  let last = 0;
  for (const hit of text.matchAll(INLINE)) {
    const at = hit.index ?? 0;
    if (at > last) out.push({ kind: "text", text: text.slice(last, at) });
    if (hit[2] !== undefined) out.push({ kind: "link", text: hit[1], href: hit[2] });
    else if (hit[3] !== undefined) out.push({ kind: "bold", text: hit[3] });
    else if (hit[4] !== undefined) out.push({ kind: "code", text: hit[4] });
    else {
      const href = hit[5].replace(/[.,;:!?)\]]+$/, "");
      out.push({ kind: "link", text: "", href });
      if (href.length < hit[5].length) out.push({ kind: "text", text: hit[5].slice(href.length) });
    }
    last = at + hit[0].length;
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) });
  return out;
}

/** PoB colour codes hold until the next code, across lines and blocks. */
function painter() {
  let color: string | null = null;
  return (text: string): NoteSpan[] => {
    const out: NoteSpan[] = [];
    for (const r of inline(text)) {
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

export function parseNotes(text: string): NoteBlock[] {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const paint = painter();
  const blocks: NoteBlock[] = [];
  for (let i = 0; i < lines.length; i++) {
    const [lead, line] = split(lines[i]);
    if (FENCE.test(line)) {
      paint(lead);
      const body: string[] = [];
      i++;
      while (i < lines.length && !FENCE.test(lines[i])) body.push(lines[i++]);
      blocks.push({ kind: "pre", text: body.join("\n") });
      continue;
    }
    const heading = HEADING.exec(line);
    if (heading) {
      blocks.push({ kind: "h", level: heading[1].length, spans: paint(lead + heading[2]) });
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
      while (j < lines.length && lines[j].includes("|") && lines[j].trim() !== "") {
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
  return blocks;
}
