import { m } from "$lib/paraglide/messages";
import { ITEM_SECTIONS, moduleOf, OPTIMISE_SECTIONS, OVERVIEW_SECTIONS, parseId, SIDEBAR_PANEL, SIDEBAR_SECTIONS, TOOLS_SECTIONS, viewOf, type ModuleId, type Owner, type PageView } from "$lib/layout";
import { sidebarCardTitle } from "$lib/sidebar-groups";
import { tabList } from "$lib/state/tabs.svelte";
import { viewDef } from "$lib/view-registry";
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
  regex: () => m.ov_regex(),
};

const ITEM_TITLES: Record<(typeof ITEM_SECTIONS)[number], () => string> = {
  controls: () => m.layout_mod_item_tools(),
  equipment: () => m.items_equipment(),
  slots: () => m.items_slots(),
  list: () => m.items_in_build(),
  jewels: () => m.items_jewel_sockets(),
  database: () => m.items_database(),
};

const OPTIMISE_TITLES: Record<(typeof OPTIMISE_SECTIONS)[number], () => string> = {
  review: () => m.opt_review(),
  gear: () => m.opt_gear(),
  skills: () => m.opt_skills(),
  tree: () => m.opt_tree(),
};

const TOOLS_TITLES: Record<(typeof TOOLS_SECTIONS)[number], () => string> = {
  optimise: () => m.view_optimise(),
  regex: () => m.tools_regex(),
};

const FIXED_OWNERS: Owner[] = ["overview", "items", "optimise", "tools", "sidebar"];

class ModuleRegistry {
  private sections = $state<Partial<Record<Owner, ModuleEntry[]>>>({});

  set(owner: Owner, entries: ModuleEntry[]) {
    const old = this.sections[owner];
    if (old && old.length === entries.length && old.every((e, i) => e.id === entries[i].id && e.title === entries[i].title)) return;
    this.sections[owner] = entries;
  }

  ready(owner: Owner) {
    return FIXED_OWNERS.includes(owner) || owner in this.sections;
  }

  list(owner: Owner): ModuleEntry[] {
    if (owner === "overview") return OVERVIEW_SECTIONS.map((s) => ({ id: `overview.${s}`, title: OVERVIEW_TITLES[s]() }));
    if (owner === "items") return ITEM_SECTIONS.map((s) => ({ id: `items.${s}`, title: ITEM_TITLES[s]() }));
    if (owner === "optimise") return OPTIMISE_SECTIONS.map((s) => ({ id: `optimise.${s}`, title: OPTIMISE_TITLES[s]() }));
    if (owner === "tools") return TOOLS_SECTIONS.map((s) => ({ id: `tools.${s}`, title: TOOLS_TITLES[s]() }));
    if (owner === "sidebar") return SIDEBAR_SECTIONS.map((s) => ({ id: `sidebar.${s}`, title: sidebarCardTitle(s) }));
    return this.sections[owner] ?? [];
  }

  title(id: ModuleId): string {
    const { owner, section } = parseId(id);
    if (owner === "view") return viewDef(section)?.label() ?? section;
    if (id === SIDEBAR_PANEL) return m.layout_sidebar();
    return this.list(owner).find((e) => e.id === id)?.title ?? section;
  }

  icon(id: ModuleId): IconName {
    if (parseId(id).owner === "sidebar") return "sidebar-simple";
    const view = viewOf(id);
    return (view && viewDef(view)?.icon) || "layout";
  }

  fullTitle(id: ModuleId): string {
    const view = viewOf(id);
    const { owner } = parseId(id);
    if (owner === "view" || owner === "tools" || !view) return this.title(id);
    if (owner === "optimise") return `${m.view_optimise()}: ${this.title(id)}`;
    return `${this.title(moduleOf(view))}: ${this.title(id)}`;
  }

  groups(): ModuleGroup[] {
    const out: ModuleGroup[] = tabList().map((tab) => {
      const v = tab.id;
      const owner = (["overview", "items", "calcs", "config"] as const).find((o) => o === v);
      const sections =
        v === "tools" ? [...this.list("tools"), ...this.list("optimise").map((e) => ({ ...e, title: this.fullTitle(e.id) }))] : owner ? this.list(owner) : [];
      return { key: v, label: tab.label, icon: tab.icon, whole: moduleOf(v), sections };
    });
    out.push({ key: "sidebar", label: m.layout_sidebar(), icon: "sidebar-simple", whole: SIDEBAR_PANEL, sections: this.list("sidebar") });
    return out;
  }
}

export const moduleRegistry = new ModuleRegistry();
