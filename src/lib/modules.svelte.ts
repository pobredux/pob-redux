import { m } from "$lib/paraglide/messages";
import { moduleOf, OPTIMISE_SECTIONS, OVERVIEW_SECTIONS, PAGE_VIEWS, parseId, SIDEBAR_PANEL, SIDEBAR_SECTIONS, viewOf, type ModuleId, type Owner, type PageView } from "$lib/layout";
import { sidebarCardTitle } from "$lib/sidebar-groups";
import { tabList } from "$lib/state/tabs.svelte";
import type { IconName } from "$lib/components/Icon.svelte";

export type ModuleEntry = { id: ModuleId; title: string };
export type ModuleGroup = { key: PageView | "sidebar"; label: string; icon: IconName; whole: ModuleId | null; sections: ModuleEntry[] };

const OVERVIEW_TITLES: Record<(typeof OVERVIEW_SECTIONS)[number], () => string> = {
  hero: () => m.layout_mod_summary(),
  gear: () => m.ov_gear(),
  skills: () => m.ov_skills(),
  health: () => m.ov_health(),
  defences: () => m.ov_defences(),
  passives: () => m.ov_passives(),
};

const OPTIMISE_TITLES: Record<(typeof OPTIMISE_SECTIONS)[number], () => string> = {
  review: () => m.opt_review(),
  gear: () => m.opt_gear(),
  skills: () => m.opt_skills(),
  tree: () => m.opt_tree(),
};

class ModuleRegistry {
  private sections = $state<Partial<Record<Owner, ModuleEntry[]>>>({});

  set(owner: Owner, entries: ModuleEntry[]) {
    const old = this.sections[owner];
    if (old && old.length === entries.length && old.every((e, i) => e.id === entries[i].id && e.title === entries[i].title)) return;
    this.sections[owner] = entries;
  }

  ready(owner: Owner) {
    return owner === "overview" || owner === "optimise" || owner === "sidebar" || owner in this.sections;
  }

  list(owner: Owner): ModuleEntry[] {
    if (owner === "overview") return OVERVIEW_SECTIONS.map((s) => ({ id: `overview.${s}`, title: OVERVIEW_TITLES[s]() }));
    if (owner === "optimise") return OPTIMISE_SECTIONS.map((s) => ({ id: `optimise.${s}`, title: OPTIMISE_TITLES[s]() }));
    if (owner === "sidebar") return SIDEBAR_SECTIONS.map((s) => ({ id: `sidebar.${s}`, title: sidebarCardTitle(s) }));
    return this.sections[owner] ?? [];
  }

  title(id: ModuleId): string {
    const { owner, section } = parseId(id);
    if (owner === "view") return tabList().find((t) => t.id === section)?.label ?? section;
    if (id === SIDEBAR_PANEL) return m.layout_sidebar();
    return this.list(owner).find((e) => e.id === id)?.title ?? section;
  }

  icon(id: ModuleId): IconName {
    if (parseId(id).owner === "sidebar") return "sidebar-simple";
    const view = viewOf(id);
    return (view && tabList().find((t) => t.id === view)?.icon) || "layout";
  }

  fullTitle(id: ModuleId): string {
    const view = viewOf(id);
    const { owner } = parseId(id);
    if (owner === "view" || !view) return this.title(id);
    return `${this.title(moduleOf(view))}: ${this.title(id)}`;
  }

  groups(): ModuleGroup[] {
    const tabs = tabList();
    const out: ModuleGroup[] = PAGE_VIEWS.map((v) => {
      const tab = tabs.find((t) => t.id === v);
      const owner = (["overview", "calcs", "config", "optimise"] as const).find((o) => o === v);
      return { key: v, label: tab?.label ?? v, icon: tab?.icon ?? "layout", whole: moduleOf(v), sections: owner ? this.list(owner) : [] };
    });
    out.push({ key: "sidebar", label: m.layout_sidebar(), icon: "sidebar-simple", whole: SIDEBAR_PANEL, sections: this.list("sidebar") });
    return out;
  }
}

export const moduleRegistry = new ModuleRegistry();
