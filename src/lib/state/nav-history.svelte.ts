import { untrack } from "svelte";
import { isMac, isTextField, shortcutKey } from "$lib/keys";
import { app } from "$lib/state/app.svelte";
import { build, type ViewId } from "$lib/state/build.svelte";
import { layout } from "$lib/state/layout.svelte";
import { appOptions } from "$lib/state/options.svelte";
import { goTo, tabs } from "$lib/state/tabs.svelte";
import { viewUsable } from "$lib/state/plugins.svelte";
import { tools, type ToolTab } from "$lib/state/tools.svelte";

type Place =
  | { kind: "settings" }
  | { kind: "builds" }
  | { kind: "page"; id: string }
  | { kind: "view"; view: ViewId; tool: ToolTab | null };

const LIMIT = 50;
const BACK = 3;
const FORWARD = 4;

function here(): Place {
  if (appOptions.open) return { kind: "settings" };
  if (build.view === "import") return { kind: "builds" };
  if (layout.on) return { kind: "page", id: layout.pageId };
  return { kind: "view", view: build.view, tool: build.view === "tools" ? tools.tab : null };
}

const BUILDS: Place = { kind: "builds" };
const same = (a: Place, b: Place) => JSON.stringify(a) === JSON.stringify(b);
const modalOpen = () => !!document.querySelector('[aria-modal="true"]');

function reachable(place: Place): boolean {
  if (place.kind === "settings" || place.kind === "builds") return true;
  if (place.kind === "view") return viewUsable(place.view) && !layout.on && !tabs.isTorn(place.view);
  return build.loaded && layout.on && layout.shown().some((p) => p.id === place.id);
}

function restore(place: Place) {
  if (place.kind === "settings") appOptions.open = true;
  else if (place.kind === "builds") goTo("import");
  else if (place.kind === "page") layout.openPage(place.id);
  else {
    if (place.tool) tools.open(place.tool);
    goTo(place.view);
  }
}

function keyStep(e: KeyboardEvent): -1 | 1 | 0 {
  const key = shortcutKey(e);
  if (isMac) {
    if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return 0;
    return key === "[" ? -1 : key === "]" ? 1 : 0;
  }
  if (!e.altKey || e.ctrlKey || e.metaKey || e.shiftKey) return 0;
  return key === "ArrowLeft" ? -1 : key === "ArrowRight" ? 1 : 0;
}

class NavHistory {
  private places: Place[] = [];
  private at = -1;
  private generation: number | null | undefined;
  private restartPending = false;

  init() {
    const stop = $effect.root(() => {
      $effect(() => {
        if (!app.ready) return;
        const place = here();
        const generation = build.info?.generation ?? null;
        const idle = build.busy === 0;
        untrack(() => {
          this.visit(place);
          if (this.generation !== undefined && generation !== this.generation) this.restartPending = true;
          this.generation = generation;
          // A load switches the view just after the engine goes idle, so the restart waits for that.
          if (this.restartPending && idle) {
            this.restartPending = false;
            setTimeout(() => this.restart());
          }
        });
      });
    });
    let pressedOverModal = false;
    // Search closes on any pointerdown outside it, so the modal is gone before mouseup.
    const onDown = (e: PointerEvent) => {
      if (e.button === BACK || e.button === FORWARD) pressedOverModal = modalOpen();
    };
    // The webview runs its own history navigation on the side buttons unless the page cancels them.
    const onUp = (e: MouseEvent) => {
      if (e.button !== BACK && e.button !== FORWARD) return;
      e.preventDefault();
      if (!pressedOverModal) this.step(e.button === BACK ? -1 : 1);
      pressedOverModal = false;
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.defaultPrevented || isTextField(e.target)) return;
      const step = keyStep(e);
      if (!step) return;
      e.preventDefault();
      this.step(step);
    };
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("mouseup", onUp);
    window.addEventListener("keydown", onKey);
    return () => {
      stop();
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("mouseup", onUp);
      window.removeEventListener("keydown", onKey);
    };
  }

  private visit(place: Place) {
    if (this.at >= 0 && same(this.places[this.at], place)) return;
    this.places = [...this.places.slice(0, this.at + 1), place].slice(-LIMIT);
    this.at = this.places.length - 1;
  }

  /** A different build is open: Back leads to Builds and no further. */
  private restart() {
    const place = here();
    this.places = same(place, BUILDS) ? [BUILDS] : [BUILDS, place];
    this.at = this.places.length - 1;
  }

  step(dir: -1 | 1) {
    if (modalOpen()) return;
    const current = here();
    for (let i = this.at + dir; i >= 0 && i < this.places.length; i += dir) {
      if (!reachable(this.places[i]) || same(this.places[i], current)) continue;
      this.at = i;
      restore(this.places[i]);
      return;
    }
  }
}

export const navHistory = new NavHistory();
