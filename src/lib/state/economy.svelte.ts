import { invoke } from "@tauri-apps/api/core";

export type PriceKind = "beasts" | "cards" | "tattoos" | "runegrafts";
export type EconomyLeague = { id: string; name: string };
export type LeaguePrices = {
  league: string;
  updated: string;
  divine: number | null;
  prices: Partial<Record<PriceKind, Record<string, number>>>;
};

const LEAGUE_KEY = "pob-redux:economy-league";

class EconomyStore {
  leagues = $state.raw<EconomyLeague[]>([]);
  data = $state.raw<LeaguePrices | null>(null);
  error = $state<string | null>(null);
  loading = $state(false);
  league = $state(localStorage.getItem(LEAGUE_KEY) ?? "");
  private pending: Promise<void> | null = null;

  load(): Promise<void> {
    this.pending ??= this.fetch().finally(() => (this.pending = null));
    return this.pending;
  }

  setLeague(id: string) {
    this.league = id;
    localStorage.setItem(LEAGUE_KEY, id);
    void (this.pending ? this.pending.then(() => this.load()) : this.load());
  }

  private async fetch() {
    this.loading = true;
    try {
      const r = await invoke<{ leagues: EconomyLeague[]; prices: LeaguePrices | null; error: string | null }>("economy_prices", {
        league: this.league || null,
      });
      this.leagues = r.leagues;
      this.data = r.prices;
      this.error = r.error;
    } catch (e) {
      this.error = String(e);
    } finally {
      this.loading = false;
    }
  }
}

export const economy = new EconomyStore();
