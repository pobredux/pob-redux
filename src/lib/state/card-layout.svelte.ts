import {
  columnTracks,
  dropEmpty,
  makeColumns,
  minWidth,
  parseColumns,
  placeCard,
  resizePair,
  sameCards,
  splitCard,
  whereIs,
  type CardColumn,
  type CardSpecs,
  type Side,
} from "$lib/card-columns";

type Options<C extends string> = {
  /** Storage key for the columns; collapsed cards go under `<key>-collapsed`. */
  key: string;
  specs: CardSpecs<C>;
  defaults: C[][];
  /** Reads a layout saved by an older version, used until this one saves its own. */
  legacy?: { key: string; read: (saved: unknown) => unknown };
};

function stored(key: string): unknown {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "null");
  } catch {
    return null;
  }
}

function store(key: string, value: unknown) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify(value));
  } catch {}
}

export class CardLayout<C extends string> {
  columns = $state.raw<CardColumn<C>[]>([]);
  dragging = $state<C | null>(null);
  private collapsed = $state.raw<C[]>([]);

  constructor(private readonly options: Options<C>) {
    const { key, specs, defaults, legacy } = options;
    const saved = stored(key) ?? (legacy ? legacy.read(stored(legacy.key)) : null);
    this.columns = parseColumns(saved, specs, defaults);
    const folded = stored(this.collapsedKey);
    this.collapsed = Array.isArray(folded) ? folded.filter((c): c is C => typeof c === "string" && Object.hasOwn(specs, c)) : [];
  }

  private get collapsedKey() {
    return `${this.options.key}-collapsed`;
  }

  get specs() {
    return this.options.specs;
  }

  get changed(): boolean {
    return !sameCards(
      this.columns,
      this.options.defaults.map((cards) => ({ cards })),
    );
  }

  isOpen(card: C): boolean {
    return !this.collapsed.includes(card);
  }

  bodyShown(card: C): boolean {
    return this.isOpen(card) && this.dragging !== card;
  }

  toggle(card: C) {
    this.collapsed = this.isOpen(card) ? [...this.collapsed, card] : this.collapsed.filter((c) => c !== card);
    store(this.collapsedKey, this.collapsed.length ? this.collapsed : null);
  }

  open(card: C) {
    if (!this.isOpen(card)) this.toggle(card);
  }

  columnOf(card: C): string {
    return whereIs(this.columns, card).column;
  }

  place(card: C, to: string, index: number, hidden: C[], keep?: string) {
    this.columns = dropEmpty(placeCard(this.columns, card, to, index, hidden), keep);
  }

  split(card: C, side: Side, keep?: string) {
    this.columns = dropEmpty(splitCard(this.columns, card, side, this.specs), keep);
  }

  tracks(columns: { width: number; cards: C[] }[]): string {
    return columnTracks(columns, this.specs);
  }

  minWidth(cards: C[]): number {
    return minWidth(cards, this.specs);
  }

  resize(measured: Map<string, number>, left: CardColumn<C>, right: CardColumn<C>, dx: number) {
    const mins = { left: this.minWidth(left.cards), right: this.minWidth(right.cards) };
    this.columns = resizePair(this.columns, measured, left.id, right.id, dx, mins, this.specs);
  }

  resetWidths() {
    const fresh = makeColumns(
      this.columns.map((c) => c.cards),
      this.specs,
    );
    this.columns = this.columns.map((c, i) => ({ ...c, width: fresh[i].width }));
    this.save();
  }

  save() {
    this.columns = dropEmpty(this.columns);
    store(
      this.options.key,
      this.columns.map(({ width, cards }) => ({ width: Math.round(width), cards })),
    );
    if (this.options.legacy) store(this.options.legacy.key, null);
  }

  reset() {
    this.columns = makeColumns(this.options.defaults, this.specs);
    store(this.options.key, null);
    if (this.options.legacy) store(this.options.legacy.key, null);
  }
}
