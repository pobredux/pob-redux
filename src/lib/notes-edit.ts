export type Edit = { from: number; to: number; insert: string; select: [number, number] };
export type LineKind = "heading" | "bullet" | "number";

const LEAD = /^(?:\^x[0-9a-fA-F]{6}|\^[0-9])*/;
const CODE = /\^x[0-9a-fA-F]{6}|\^[0-9]/g;
const CODES_BEFORE = /(?:\^x[0-9a-fA-F]{6}|\^[0-9])+$/;
const HEADING = /^(#{1,6})\s+/;
const ITEM = /^(\s*)([-*+•]|\d{1,9}[.)])\s+/;
const INDENT = "  ";

function lineRange(value: string, start: number, end: number): [number, number] {
  const from = value.lastIndexOf("\n", start - 1) + 1;
  const last = end > start && value[end - 1] === "\n" ? end - 1 : end;
  const nl = value.indexOf("\n", last);
  return [from, Math.max(from, nl === -1 ? value.length : nl)];
}

function splitLead(line: string): [string, string] {
  const lead = LEAD.exec(line)?.[0] ?? "";
  return [lead, line.slice(lead.length)];
}

function replaceLines(value: string, start: number, end: number, map: (line: string, index: number) => string): Edit {
  const [from, to] = lineRange(value, start, end);
  const lines = value.slice(from, to).split("\n");
  const out = lines.map(map).join("\n");
  if (start === end && lines.length === 1) {
    const at = Math.max(from, Math.min(from + out.length, start + out.length - (to - from)));
    return { from, to, insert: out, select: [at, at] };
  }
  return { from, to, insert: out, select: [from, from + out.length] };
}

export function toggleMark(value: string, start: number, end: number, mark: string, placeholder: string): Edit {
  const n = mark.length;
  if (start === end) return { from: start, to: end, insert: mark + placeholder + mark, select: [start + n, start + n + placeholder.length] };
  const sel = value.slice(start, end);
  if (value.slice(start - n, start) === mark && value.slice(end, end + n) === mark) {
    return { from: start - n, to: end + n, insert: sel, select: [start - n, end - n] };
  }
  if (sel.length > 2 * n && sel.startsWith(mark) && sel.endsWith(mark)) {
    const inner = sel.slice(n, -n);
    return { from: start, to: end, insert: inner, select: [start, start + inner.length] };
  }
  const lead = sel.length - sel.trimStart().length;
  const tail = sel.length - sel.trimEnd().length;
  if (lead + tail >= sel.length) return { from: start, to: end, insert: sel, select: [start, end] };
  const a = start + lead;
  const b = end - tail;
  return { from: a, to: b, insert: mark + value.slice(a, b) + mark, select: [a + n, b + n] };
}

export function toggleLines(value: string, start: number, end: number, kind: LineKind): Edit {
  const [from, to] = lineRange(value, start, end);
  const lines = value.slice(from, to).split("\n");
  const filled = lines.map((l) => splitLead(l)[1].trim() !== "");
  if (kind === "heading") {
    const levels = lines.map((l) => HEADING.exec(splitLead(l)[1])?.[1].length ?? 0);
    const level = levels.find((n, i) => filled[i]) ?? 0;
    const next = level >= 3 ? 0 : level + 1;
    return replaceLines(value, start, end, (line, i) => {
      if (!filled[i]) return line;
      const [lead, rest] = splitLead(line);
      const body = rest.replace(HEADING, "").trimStart();
      return lead + (next ? "#".repeat(next) + " " : "") + body;
    });
  }
  const marked = lines.every((l, i) => {
    if (!filled[i]) return true;
    const hit = ITEM.exec(splitLead(l)[1]);
    return hit !== null && /\d/.test(hit[2]) === (kind === "number");
  });
  let count = 0;
  return replaceLines(value, start, end, (line, i) => {
    if (!filled[i]) return line;
    const [lead, rest] = splitLead(line);
    const hit = ITEM.exec(rest);
    const indent = hit?.[1] ?? /^\s*/.exec(rest)![0];
    const body = hit ? rest.slice(hit[0].length) : rest.trimStart();
    if (marked) return lead + indent + body;
    return lead + indent + (kind === "number" ? `${++count}. ` : "- ") + body;
  });
}

export function indent(value: string, start: number, end: number, outdent: boolean): Edit {
  const [from, to] = lineRange(value, start, end);
  const single = !value.slice(from, to).includes("\n");
  if (!outdent && single && start === end && !ITEM.test(splitLead(value.slice(from, to))[1])) {
    return { from: start, to: end, insert: INDENT, select: [start + INDENT.length, start + INDENT.length] };
  }
  return replaceLines(value, start, end, (line) => {
    const [lead, rest] = splitLead(line);
    if (!outdent) return rest.trim() ? lead + INDENT + rest : line;
    return lead + rest.replace(/^(?: {1,2}|\t)/, "");
  });
}

/** PoB colours run until the next code, so a coloured selection ends with the colour that was in force after it. */
export function colour(value: string, start: number, end: number, code: string): Edit {
  if (start === end) return { from: start, to: end, insert: code, select: [start + code.length, start + code.length] };
  const from = start - (CODES_BEFORE.exec(value.slice(0, start))?.[0].length ?? 0);
  const before = [...value.slice(0, end).matchAll(CODE)].at(-1)?.[0] ?? "^7";
  const restore = LEAD.exec(value.slice(end))?.[0] ? "" : before;
  const inner = value.slice(start, end).replace(LEAD, "");
  const insert = code + inner + restore;
  return { from, to: end, insert, select: [from + code.length, from + code.length + inner.length] };
}

export function link(value: string, from: number, to: number, placeholder: string): Edit {
  const raw = value.slice(from, to);
  const start = from + (raw.length - raw.trimStart().length);
  const end = Math.max(start, to - (raw.length - raw.trimEnd().length));
  const sel = value.slice(start, end);
  if (/^https?:\/\/\S+$/.test(sel)) {
    return { from: start, to: end, insert: `[${placeholder}](${sel})`, select: [start + 1, start + 1 + placeholder.length] };
  }
  const text = sel || placeholder;
  const url = "https://";
  const at = start + text.length + 3;
  return { from: start, to: end, insert: `[${text}](${url})`, select: sel ? [at, at + url.length] : [start + 1, start + 1 + text.length] };
}

export function block(value: string, start: number, end: number, body: string, selected: string): Edit {
  const lead = start > 0 && value[start - 1] !== "\n" ? "\n" : "";
  const tail = end < value.length && value[end] !== "\n" ? "\n" : "";
  const insert = lead + body + tail;
  const at = start + lead.length + (selected ? Math.max(0, body.indexOf(selected)) : body.length);
  return { from: start, to: end, insert, select: [at, at + selected.length] };
}

export function section(value: string, start: number, end: number, title: string): Edit {
  if (start === end) return block(value, start, end, `::: details ${title}\n\n:::`, title);
  const [from, to] = lineRange(value, start, end);
  const insert = `::: details ${title}\n${value.slice(from, to)}\n:::`;
  const at = from + "::: details ".length;
  return { from, to, insert, select: [at, at + title.length] };
}

export function apply(value: string, e: Edit): string {
  return value.slice(0, e.from) + e.insert + value.slice(e.to);
}
