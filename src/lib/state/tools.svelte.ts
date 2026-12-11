export type ToolTab = "optimise" | "regex";

const KEY = "pob-redux:tools-tab";

class ToolsStore {
  tab = $state<ToolTab>(localStorage.getItem(KEY) === "regex" ? "regex" : "optimise");

  open(tab: ToolTab) {
    this.tab = tab;
    try {
      localStorage.setItem(KEY, tab);
    } catch {}
  }
}

export const tools = new ToolsStore();
