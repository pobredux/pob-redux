/** `content` shows all of itself, `list` scrolls once its column runs out of room, `fill` takes what is left. */
export type CardSize = "content" | "list" | "fill";
export type CardSpec = { size: CardSize; width: number; min: number };
export type CardSpecs<C extends string> = Record<C, CardSpec>;
export type CardColumn<C extends string> = { id: string; width: number; cards: C[] };
export type Side = "left" | "right";

let nextId = 0;

const naturalWidth = <C extends string>(cards: C[], specs: CardSpecs<C>) => Math.max(...cards.map((c) => specs[c].width));

export const flexes = <C extends string>(cards: C[], specs: CardSpecs<C>) => cards.some((c) => specs[c].size !== "content");

export const minWidth = <C extends string>(cards: C[], specs: CardSpecs<C>) => Math.max(0, ...cards.map((c) => specs[c].min));

function column<C extends string>(cards: C[], width: number): CardColumn<C> {
  return { id: `c${nextId++}`, width, cards };
}

export function makeColumns<C extends string>(groups: C[][], specs: CardSpecs<C>): CardColumn<C>[] {
  return groups.map((cards) => column([...cards], naturalWidth(cards, specs)));
}

export function sameCards<C extends string>(a: { cards: C[] }[], b: { cards: C[] }[]) {
  return a.length === b.length && a.every((col, i) => col.cards.join() === b[i].cards.join());
}

/** Drops unknown and repeated cards, and puts a card the saved layout lacks beside its default neighbour. */
export function parseColumns<C extends string>(raw: unknown, specs: CardSpecs<C>, defaults: C[][]): CardColumn<C>[] {
  const seen = new Set<C>();
  const out: CardColumn<C>[] = [];
  for (const col of Array.isArray(raw) ? raw : []) {
    if (!col || !Array.isArray(col.cards)) continue;
    const cards = (col.cards as unknown[]).filter((c): c is C => {
      if (typeof c !== "string" || !Object.hasOwn(specs, c) || seen.has(c as C)) return false;
      seen.add(c as C);
      return true;
    });
    if (cards.length) out.push(column(cards, Number.isFinite(col.width) && col.width > 0 ? col.width : naturalWidth(cards, specs)));
  }
  if (!out.length) return makeColumns(defaults, specs);
  for (const group of defaults) {
    for (const card of group) {
      if (seen.has(card)) continue;
      const home = out.find((col) => col.cards.some((c) => group.includes(c))) ?? out[out.length - 1];
      home.cards.push(card);
      seen.add(card);
    }
  }
  return out;
}

export function whereIs<C extends string>(cols: CardColumn<C>[], card: C) {
  const col = cols.find((c) => c.cards.includes(card))!;
  return { column: col.id, index: col.cards.indexOf(card) };
}

/** `index` counts only the shown cards, so hidden ones keep their place. Returns `cols` itself when nothing moves. */
export function placeCard<C extends string>(cols: CardColumn<C>[], card: C, to: string, index: number, hidden: C[] = []): CardColumn<C>[] {
  const target = cols.find((c) => c.id === to);
  if (!target) return cols;
  const from = whereIs(cols, card);
  const rest = target.cards.filter((c) => c !== card);
  const shown = rest.filter((c) => !hidden.includes(c));
  const before = shown[Math.max(0, index)];
  const at = before ? rest.indexOf(before) : shown.length ? rest.indexOf(shown[shown.length - 1]) + 1 : 0;
  if (from.column === to && from.index === at) return cols;
  return cols.map((c) => {
    if (c.id === to) return { ...c, cards: [...rest.slice(0, at), card, ...rest.slice(at)] };
    return c.id === from.column ? { ...c, cards: c.cards.filter((x) => x !== card) } : c;
  });
}

export function splitCard<C extends string>(cols: CardColumn<C>[], card: C, side: Side, specs: CardSpecs<C>): CardColumn<C>[] {
  const rest = cols.map((c) => (c.cards.includes(card) ? { ...c, cards: c.cards.filter((x) => x !== card) } : c));
  const fresh = column([card], specs[card].width);
  return side === "left" ? [fresh, ...rest] : [...rest, fresh];
}

export function dropEmpty<C extends string>(cols: CardColumn<C>[], keep?: string): CardColumn<C>[] {
  return cols.every((c) => c.cards.length || c.id === keep) ? cols : cols.filter((c) => c.cards.length || c.id === keep);
}

/** The CSS grid tracks: content columns shrink before anything scrolls sideways, the rest share by weight. */
export function columnTracks<C extends string>(cols: { width: number; cards: C[] }[], specs: CardSpecs<C>): string {
  const anyFlex = cols.some((c) => flexes(c.cards, specs));
  return cols
    .map((c) => {
      const min = minWidth(c.cards, specs);
      const width = Math.max(min, Math.round(c.width));
      return !anyFlex || flexes(c.cards, specs) ? `minmax(${min}px, ${width}fr)` : `minmax(${min}px, ${width}px)`;
    })
    .join(" ");
}

/** Moves the divider between two neighbours. `measured` holds every shown column's width when the drag began. */
export function resizePair<C extends string>(
  cols: CardColumn<C>[],
  measured: Map<string, number>,
  left: string,
  right: string,
  dx: number,
  mins: { left: number; right: number },
  specs: CardSpecs<C>,
): CardColumn<C>[] {
  const a = measured.get(left);
  const b = measured.get(right);
  if (a === undefined || b === undefined) return cols;
  const next = Math.max(mins.left, Math.min(a + dx, a + b - mins.right));
  return cols.map((c) => {
    if (c.id === left) return { ...c, width: next };
    if (c.id === right) return { ...c, width: a + b - next };
    // Weights only compare with each other, so all of them move to measured pixels together.
    const px = measured.get(c.id);
    return px !== undefined && flexes(c.cards, specs) ? { ...c, width: px } : c;
  });
}
