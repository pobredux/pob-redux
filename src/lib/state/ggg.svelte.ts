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

function loadCharLists(): Record<string, CharList> {
  try {
    const saved = JSON.parse(localStorage.getItem(CHARS_KEY) ?? "{}");
    return saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {};
  } catch {
    return {};
  }
}

function charRow(c: GameCharacter): CharRow {
  return { key: `${c.league ?? ""}/${c.name}`, name: c.name, className: c.class, level: c.level, league: c.league ?? "", when: c.current ? 1 : 0 };
}

class GggStore {
  account = $state<GggAccount | null>(null);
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
      this.charLists[key] ={ account, at: Date.now(), rows: characters.map(charRow) };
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
