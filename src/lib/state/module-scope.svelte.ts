import { getContext, setContext, untrack } from "svelte";
import type { Attachment } from "svelte/attachments";

export interface ModuleScope {
  owns(): boolean;
}

const KEY = Symbol("module-scope");
const ALWAYS: ModuleScope = { owns: () => true };

class ModuleFocus {
  mounted = $state<symbol[]>([]);
  active = $state<symbol | null>(null);

  owns(token: symbol) {
    if (this.mounted.length <= 1) return true;
    return (this.active ?? this.mounted[0]) === token;
  }

  attach(token: symbol): Attachment<HTMLElement> {
    return (node) => {
      untrack(() => this.mounted.push(token));
      const claim = () => (this.active = token);
      node.addEventListener("pointerdown", claim, true);
      node.addEventListener("focusin", claim);
      return () => {
        node.removeEventListener("pointerdown", claim, true);
        node.removeEventListener("focusin", claim);
        untrack(() => {
          this.mounted = this.mounted.filter((t) => t !== token);
          if (this.active === token) this.active = null;
        });
      };
    };
  }
}

export const moduleFocus = new ModuleFocus();

export function provideModuleScope(): ModuleScope & { attach: Attachment<HTMLElement> } {
  const token = Symbol("module");
  const scope = { owns: () => moduleFocus.owns(token), attach: moduleFocus.attach(token) };
  setContext(KEY, scope);
  return scope;
}

export function moduleScope(): ModuleScope {
  return getContext<ModuleScope | undefined>(KEY) ?? ALWAYS;
}
