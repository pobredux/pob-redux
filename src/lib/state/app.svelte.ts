import { engine, status as engineStatus, appPaths, sessionInfo, writeTextFile, type EngineStatus, type AppPaths } from "$lib/engine.svelte";
import { build, readSnapshot } from "$lib/state/build.svelte";
import { confirm } from "$lib/state/confirm.svelte";
import { appOptions } from "$lib/state/options.svelte";
import { mcp } from "$lib/state/mcp.svelte";
import { chat } from "$lib/state/chat.svelte";
import { appUpdate } from "$lib/state/update.svelte";
import { game, type Game } from "$lib/state/game.svelte";
import { plugins } from "$lib/state/plugins.svelte";
import { links } from "$lib/state/links.svelte";
import { ui } from "$lib/state/ui.svelte";
import { webview } from "$lib/state/webview.svelte";
import { SHARED_ITEMS_KEY } from "$lib/shared-items";
import { m } from "$lib/paraglide/messages";

const RELOAD_KEY = "pob-redux:reload";

function takeReload(): { view: string; notice: string } | null {
  const raw = sessionStorage.getItem(RELOAD_KEY);
  sessionStorage.removeItem(RELOAD_KEY);
  try {
    const saved: unknown = raw ? JSON.parse(raw) : null;
    if (!saved || typeof saved !== "object") return null;
    const { view, notice } = saved as Record<string, unknown>;
    return typeof view === "string" ? { view, notice: typeof notice === "string" ? notice : "" } : null;
  } catch {
    return null;
  }
}

/**
 * The engine's boot state and the app's boot sequence. `boot()` runs once at
 * start and again after every game switch, since a switch replaces the
 * engine: it waits for the engine, then brings every store in line with it.
 */
class AppStore {
  status = $state<EngineStatus | null>(null);
  paths = $state<AppPaths | null>(null);
  /** False until boot has opened a build and picked the view, so the window never shows a view it is about to leave. */
  ready = $state(false);
  /** Set when boot had no build to reopen; the Builds tab greets the user until another build loads. */
  welcome = $state<{ firstRun: boolean; generation: number | undefined } | null>(null);
  private timer = 0;
  private booted = false;
  private bootedGame: Game | null = null;

  /** Reloads the window on the build the engine holds, as after a renderer crash. */
  reload(notice = "") {
    sessionStorage.setItem(RELOAD_KEY, JSON.stringify({ view: build.view, notice }));
    location.reload();
  }

  async refreshPaths() {
    this.paths = await appPaths().catch(() => this.paths);
  }

  async boot(stay = false) {
    clearTimeout(this.timer);
    this.status = null;
    this.ready = false;
    await game.init().catch(() => {});
    await plugins.init().catch(() => {});
    const st = await new Promise<EngineStatus>((resolve) => {
      const poll = async () => {
        let s: EngineStatus;
        try {
          s = await engineStatus();
        } catch (e) {
          s = { state: "error", message: String(e), boot_ms: null, pob_root: "", user_dir: "" };
        }
        if (s.state !== "booting" || this.status?.state !== "booting") this.status = s;
        if (s.state === "booting") this.timer = window.setTimeout(poll, 25);
        else resolve(s);
      };
      poll();
    });
    if (st.state !== "ready") return;

    const first = !this.booted;
    this.booted = true;
    const crash = first ? await webview.takeCrash() : null;
    const reloaded = first && !crash ? takeReload() : null;
    const kept = !!crash || !!reloaded;
    if (first) void webview.checkRuntime();
    this.paths = await appPaths().catch(() => null);
    await appOptions.init().catch(() => {});
    // A conversation about the other game's build does not carry over.
    if (this.bootedGame && this.bootedGame !== game.current) await chat.switchGame();
    this.bootedGame = game.current;
    await mcp.init().catch(() => {});
    // Checking the agent CLIs takes seconds; the build must not wait for it.
    const chatReady = this.initChat(first);
    if (first) appUpdate.init();
    // shared items added in this app are ours to restore (PoB's own
    // settings file, which also holds shared items, is never written)
    if (!kept) {
      try {
        const raws: string[] = JSON.parse(localStorage.getItem(SHARED_ITEMS_KEY) ?? "[]");
        for (const raw of raws) await engine.addSharedItem({ raw }).catch(() => {});
      } catch {}
    }
    const session = first ? await sessionInfo().catch(() => null) : null;
    const linked = first ? await links.init().catch(() => false) : false;
    let opened = true;
    let nothingSaved = false;
    const blank = () =>
      build.run(
        async () => {
          if (appOptions.values?.campaignRewards) await engine.newBuild();
        },
        { sync: true },
      );
    if (kept) {
      await build.run(async () => {}, { sync: true });
      build.resumeBlank();
      opened = !build.blank;
    } else if (linked) {
      // the build from the link the app was opened with is loaded
    } else if (first && this.paths?.open_on_start) {
      await build.loadFile(this.paths.open_on_start);
    } else if (session?.safeMode) {
      await blank();
      build.say(m.app_safe_mode());
      opened = false;
    } else if (session?.uncleanExit && (await this.declineRecovery())) {
      await blank();
      opened = false;
    } else if (first && ui.startEmpty && !session?.uncleanExit) {
      // The untouched blank is not autosaved, so the Builds tab can still offer the last session.
      await blank();
      opened = false;
      nothingSaved = true;
    } else if (!(await build.reopenLast())) {
      await blank();
      opened = false;
      nothingSaved = true;
    }
    if (!kept) build.markBlank(nothingSaved);
    this.welcome = opened
      ? null
      : { firstRun: game.firstRun || !!this.welcome?.firstRun, generation: build.info?.generation };
    build.view = stay ? "import" : ((reloaded?.view ?? (first && this.paths?.initial_view)) as typeof build.view) || (opened ? "overview" : "import");
    if (reloaded?.notice) build.say(reloaded.notice);
    this.ready = true;
    if (first) {
      if (this.paths?.chat_allow) chat.allowWrites = true;
      if (this.paths?.chat_log) chat.logPath = this.paths.chat_log;
      if (this.paths?.chat_ask && !kept) {
        const ask = this.paths.chat_ask;
        void chatReady.then(async () => {
          // A fresh thread, not the one reopened from last time.
          await chat.startThread();
          chat.input = ask;
          // A value starting with "/" only fills the box, so the tool menu can
          // be inspected without spending a request.
          if (!ask.startsWith("/")) await chat.send();
        });
      }
    }
  }

  private async initChat(first: boolean) {
    await chat.init(this.paths?.chat_open).catch(() => {});
    if (!first) return;
    if (this.paths?.chat_provider) await chat.setProvider(this.paths.chat_provider).catch(() => {});
    if (this.paths?.chat_model) chat.setModel(this.paths.chat_model);
  }

  /** Close the open build, asking first if it has unsaved changes; the Builds tab then greets the user. */
  async closeBuild(): Promise<boolean> {
    const info = build.info;
    if (!info || build.blank) return false;
    const ok = await build.confirmLoss(
      info.unsaved
        ? {
            title: m.build_close_title(),
            message: m.build_close_message({ build: `"${info.name}"` }),
            ok: m.build_close_ok(),
            cancel: m.build_close_cancel(),
          }
        : null,
    );
    if (!ok || build.info?.generation !== info.generation) return false;
    if (!(await build.close())) return false;
    this.welcome = { firstRun: false, generation: build.info?.generation };
    build.view = "import";
    return true;
  }

  /** True when the user chose Start empty, after a recovered copy is saved. */
  private async declineRecovery(): Promise<boolean> {
    const saved = readSnapshot();
    if (!saved?.xml || saved.closed) return false;
    const name = saved.name || "build";
    const reopen = await confirm.ask({
      title: m.app_recover_title(),
      message: m.app_recover_message({ build: saved.name ? `"${saved.name}"` : m.app_recover_build_fallback() }),
      ok: m.app_recover_ok(),
      cancel: m.app_recover_cancel(),
    });
    if (reopen) return false;
    const dir = this.paths?.builds_dir;
    if (dir) {
      const d = new Date();
      const two = (n: number) => String(n).padStart(2, "0");
      const stamp = `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())} ${two(d.getHours())}-${two(d.getMinutes())}`;
      const file = `${m.app_recovered_prefix({ name: name.replace(/[\\/:*?"<>|]/g, ""), stamp })}.xml`;
      await writeTextFile(`${dir}/${file}`, saved.xml)
        .then(() => build.say(m.app_recovered_saved({ file })))
        .catch((e) => (build.error = m.app_recovered_failed({ error: String(e) })));
    }
    return true;
  }
}

export const app = new AppStore();
