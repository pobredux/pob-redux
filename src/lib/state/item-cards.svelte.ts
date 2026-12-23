import { untrack, type Snippet } from "svelte";
import type { ItemSection } from "$lib/layout";
import type { ModuleScope } from "$lib/state/module-scope.svelte";

/** The Items cards placed on a custom page: one hidden Items view owns their state and draws each of them. */
class ItemCards {
  body = $state.raw<Snippet<[ItemSection]> | null>(null);
  private placed = $state.raw<{ section: ItemSection; scope: ModuleScope }[]>([]);

  has(section: ItemSection) {
    return this.placed.some((p) => p.section === section);
  }

  owns() {
    return this.placed.some((p) => p.scope.owns());
  }

  place(section: ItemSection, scope: ModuleScope) {
    const entry = { section, scope };
    untrack(() => (this.placed = [...this.placed, entry]));
    return () => untrack(() => (this.placed = this.placed.filter((p) => p !== entry)));
  }

  draw(body: Snippet<[ItemSection]>) {
    this.body = body;
    return () => {
      if (this.body === body) this.body = null;
    };
  }
}

export const itemCards = new ItemCards();
