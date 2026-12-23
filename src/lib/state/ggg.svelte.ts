import { listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import { gggAccount, gggCharacters, gggSignIn, gggSignInCancel, gggSignOut, type GameCharacter, type GggAccount } from "$lib/engine.svelte";

const DAY_MS = 86_400_000;
const CHARS_KEY = "pob-redux:characters";
export const CHARS_FRESH_MS = 5 * 60_000;

export interface CharRow {
  key: string;
  name: string;
  className: string;
  level: number;
  league: string;
  when: number;
}
export interface CharList {
  account: string;
  at: number;
  rows: CharRow[];
}

const hasRepeats = (list: CharList) => new Set(list.rows.map((r) => r.key)).size !== list.rows.length;

function loadCharLists(): Record<string, CharList> {
  try {
    const saved = JSON.parse(localStorage.getItem(CHARS_KEY) ?? "{}");
    if (!saved || typeof saved !== "object" || Array.isArray(saved)) return {};
    // A repeated key throws in the Builds page's keyed list, so such a list is fetched again.
    return Object.fromEntries(Object.entries(saved as Record<string, CharList>).filter(([, l]) => Array.isArray(l?.rows) && !hasRepeats(l)));
  } catch {
    return {};
  }
}

function charRow(c: GameCharacter): CharRow {
  return { key: `${c.league ?? ""}/${c.name}`, name: c.name, className: c.class, level: c.level, league: c.league ?? "", when: c.current ? 1 : 0 };
}

function charRows(characters: GameCharacter[]): CharRow[] {
  const rows = new Map<string, CharRow>();
  for (const row of characters.filter((c) => !c.deleted).map(charRow)) {
    const old = rows.get(row.key);
    if (!old || row.when > old.when || (row.when === old.when && row.level > old.level)) rows.set(row.key, row);
  }
  return [...rows.values()];
}

class GggStore {
  account = $state<GggAccount | null>(null);
  ready = $state(false);
  signingIn = $state(false);
  link = $state<string | null>(null);
  linkCopied = $state(false);
  charLists = $state<Record<string, CharList>>(loadCharLists());
  listing = $state(false);

  get daysLeft(): number {
    return this.account ? Math.ceil((this.account.endsAt * 1000 - Date.now()) / DAY_MS) : 0;
  }

  async sync() {
    this.account = await gggAccount().catch(() => null);
    this.ready = true;
  }

  /** Resolves to false when the user cancelled. */
  async signIn(): Promise<boolean> {
    if (this.signingIn) return false;
    this.signingIn = true;
    let unlisten = () => {};
    try {
      unlisten = await listen<string>("ggg:sign-in", (e) => (this.link = e.payload));
      const account = await gggSignIn();
      if (account) {
        this.account = account;
        this.keepCharLists((l) => l.account === account.name);
      }
      return account !== null;
    } finally {
      unlisten();
      this.link = null;
      this.linkCopied = false;
      this.signingIn = false;
    }
  }

  async copyLink() {
    if (!this.link) return;
    await writeText(this.link);
    this.linkCopied = true;
  }

  cancel() {
    void gggSignInCancel();
  }

  async signOut() {
    await gggSignOut();
    this.account = null;
    this.keepCharLists(() => false);
  }

  private charKey(game: string, realm: string): string | null {
    // PoE2 has one realm; the PoE1 realm choice must not split its saved list.
    return this.account ? `${game}:${this.account.name}:${game === "poe2" ? "pc" : realm}` : null;
  }

  characters(game: string, realm: string): CharList | null {
    const key = this.charKey(game, realm);
    return key ? (this.charLists[key] ?? null) : null;
  }

  async listCharacters(game: string, realm: string, maxAge = 0) {
    const key = this.charKey(game, realm);
    if (!key || !this.account || this.listing) return;
    const saved = this.charLists[key];
    if (saved && Date.now() - saved.at < maxAge) return;
    const account = this.account.name;
    this.listing = true;
    try {
      const characters = await gggCharacters(realm);
      if (this.account?.name !== account) return;
      this.charLists[key] = { account, at: Date.now(), rows: charRows(characters) };
      this.saveCharLists();
    } finally {
      this.listing = false;
    }
  }

  private keepCharLists(keep: (list: CharList) => boolean) {
    this.charLists = Object.fromEntries(Object.entries(this.charLists).filter(([, l]) => keep(l)));
    this.saveCharLists();
  }

  private saveCharLists() {
    try {
      localStorage.setItem(CHARS_KEY, JSON.stringify(this.charLists));
    } catch {}
  }
}

export const ggg = new GggStore();
