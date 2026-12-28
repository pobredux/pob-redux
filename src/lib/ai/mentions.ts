export type MentionKind = "unique" | "keystone" | "notable" | "skill" | "support";

/** Something a message can name with @. */
export interface MentionName {
  name: string;
  kind: MentionKind;
  /** The unique's base, or the passive's stats. */
  detail?: string | null;
  /** The passive's node id. */
  node?: number | null;
}

/** `label` is the name in the interface language; `name` stays English for the tools. */
export interface Mention extends MentionName {
  label: string;
}

const RANK: Record<MentionKind, number> = { skill: 0, unique: 1, keystone: 2, notable: 3, support: 4 };
const WORD = /[\p{L}\p{N}]/u;
const TOOL: Record<MentionKind, string> = { unique: "search_item_db", keystone: "node_info", notable: "node_info", skill: "list_gems", support: "list_gems" };

/** What is being typed after an @, up to the caret; null when the caret is not in a mention. */
export function mentionQuery(text: string, caret: number): { start: number; query: string } | null {
  const before = text.slice(0, caret);
  const start = before.lastIndexOf("@");
  if (start < 0 || (start > 0 && WORD.test(before[start - 1]))) return null;
  const query = before.slice(start + 1);
  return query.length > 48 || /\n/.test(query) || /^\s/.test(query) ? null : { start, query };
}

export function searchMentions(all: Mention[], query: string, limit = 8): Mention[] {
  const q = query.toLowerCase();
  if (!q.trim()) return [];
  const finished = q.endsWith(" ") ? q.trimEnd() : null;
  const hits: { m: Mention; score: number }[] = [];
  for (const m of all) {
    let best = Infinity;
    for (const s of new Set([m.label.toLowerCase(), m.name.toLowerCase()])) {
      if (s === finished) return [];
      const at = s.indexOf(q);
      if (at < 0) continue;
      best = Math.min(best, s === q ? 0 : at === 0 ? 1 : WORD.test(s[at - 1]) ? 3 : 2);
    }
    if (best < Infinity) hits.push({ m, score: best });
  }
  return hits
    .sort((a, b) => a.score - b.score || RANK[a.m.kind] - RANK[b.m.kind] || a.m.label.length - b.m.label.length || a.m.label.localeCompare(b.m.label))
    .slice(0, limit)
    .map((h) => h.m);
}

export type Segment = { text: string; mention?: Mention };

/** The text split at each @name, taking the longest name that fits. */
export function splitMentions(text: string, all: Mention[]): Segment[] {
  if (!text.includes("@") || !all.length) return [{ text }];
  const lower = text.toLowerCase();
  const out: Segment[] = [];
  let from = 0;
  for (let at = text.indexOf("@"); at >= 0; at = text.indexOf("@", at + 1)) {
    if (at < from || (at > 0 && WORD.test(text[at - 1]))) continue;
    let found: Mention | undefined;
    let length = 0;
    for (const m of all) {
      for (const s of [m.label, m.name]) {
        if (s.length <= length || !lower.startsWith(s.toLowerCase(), at + 1) || WORD.test(text[at + 1 + s.length] ?? "")) continue;
        found = m;
        length = s.length;
      }
    }
    if (!found) continue;
    if (at > from) out.push({ text: text.slice(from, at) });
    out.push({ text: text.slice(at, at + 1 + length), mention: found });
    from = at + 1 + length;
  }
  if (from < text.length) out.push({ text: text.slice(from) });
  return out;
}

/** What the model is told about the names tagged in a message, and the tools that read them. */
export function describeMentions(text: string, all: Mention[]): { note: string; tools: string[] } {
  const names = new Set(splitMentions(text, all).flatMap((s) => (s.mention ? [s.mention.name] : [])));
  const tagged = all.filter((m) => names.has(m.name));
  if (!tagged.length) return { note: "", tools: [] };
  const lines = tagged.map((m) => {
    const what = { unique: "unique item", keystone: "keystone passive", notable: "notable passive", skill: "skill gem", support: "support gem" }[m.kind];
    const id = m.node ? `, node ${m.node}` : "";
    return `- "${m.name}": ${what}${id}${m.detail ? `, ${m.detail}` : ""}. Details: ${TOOL[m.kind]}.`;
  });
  return { note: `\n\nThe user tagged these with @:\n${lines.join("\n")}`, tools: [...new Set(tagged.map((m) => TOOL[m.kind]))] };
}
