<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { onMount } from "svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import { mcp, mcpConfigJson } from "$lib/state/mcp.svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { getVersion } from "@tauri-apps/api/app";
  import { appUpdate } from "$lib/state/update.svelte";
  import { AUTO_SAVE_MINUTES, FONTS, ui, type Theme, type UiFont } from "$lib/state/ui.svelte";
  import { CURSORS, cursorImage, cursorValue } from "$lib/cursors";
  import { open as openDialog, save } from "@tauri-apps/plugin-dialog";
  import { exportDiagnostics, linkHandlers, nativeEngineStatus, openUrl, poolStatus, readTextFile, revealLogs, setAutostart, setLinkHandler, setNativeEngine, setTray, telemetry, trayStatus, writeTextFile, type GpuMode, type LinkHandler, type NativeEngineStatus, type PoolStatus, type TrayStatus } from "$lib/engine.svelte";
  import { gpu } from "$lib/state/gpu.svelte";
  import { treeSpeed } from "$lib/state/tree-speed.svelte";
  import { app } from "$lib/state/app.svelte";
  import { build } from "$lib/state/build.svelte";
  import { plugins } from "$lib/state/plugins.svelte";
  import { pluginList } from "$lib/view-registry";
  import { locale, LOCALES, LOCALE_LABEL, type LocalePreference } from "$lib/state/locale.svelte";
  import { decider } from "$lib/state/decide.svelte";
  import { appSpeech, voice, type VoiceModel } from "$lib/state/voice.svelte";
  import { tradeWindow } from "$lib/state/trade.svelte";
  import { DEFAULT_OVERLAY_HOTKEYS, overlays } from "$lib/state/overlays.svelte";
  import { chat } from "$lib/state/chat.svelte";
  import { addAssistantFolder, listAssistantFolders, removeAssistantFolder } from "$lib/ai/providers";
  import AssistantSettings from "$lib/components/AssistantSettings.svelte";
  import SettingsImportDialog from "$lib/components/SettingsImportDialog.svelte";
  import { collectSettings, parseSettingsFile, type SettingsFile } from "$lib/settings-file";
  import HotkeyInput from "$lib/components/HotkeyInput.svelte";
  import Kbd from "$lib/components/Kbd.svelte";
  import WakeSetup from "$lib/components/WakeSetup.svelte";
  import { DEFAULT_SPEECH_SERVER, handsfree, type TtsEngine } from "$lib/state/handsfree.svelte";
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import LocaleFlag from "$lib/components/LocaleFlag.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { isMac, osKeys, shortcutLabel } from "$lib/keys";
  import { ATTRIBUTES, DEFAULT_ATTR_KEYS, TREE_KEYS, attrKeyToken, type Attribute } from "$lib/tree/attr-keys";
  import { engineStateLabel } from "$lib/engine-text";
  import { m } from "$lib/paraglide/messages";
  import { TreeGL } from "$lib/tree/gl";
  import { layout } from "$lib/state/layout.svelte";
  import { tabList } from "$lib/state/tabs.svelte";
  import { confirm } from "$lib/state/confirm.svelte";

  type Tone = "ok" | "warn" | "off" | undefined;

  const gpuSupported = TreeGL.supported();
  const installed = pluginList();

  type BarItem = { id: string; label: string; shown: boolean; locked: boolean };
  const barItems = $derived.by<BarItem[]>(() => {
    if (layout.on) {
      return layout
        .docked()
        .map((p) => ({ id: p.id, label: layout.title(p), shown: !p.hidden, locked: !p.hidden && !layout.canHide(p.id) }));
    }
    const tabs = tabList();
    const shown = tabs.filter((t) => !ui.hiddenTabs.includes(t.id)).length;
    return tabs.map((t) => {
      const on = !ui.hiddenTabs.includes(t.id);
      return { id: t.id, label: t.label, shown: on, locked: on && shown === 1 };
    });
  });

  let assistantFolders = $state<string[]>([]);
  let assistantFolderError = $state("");

  async function refreshAssistantFolders() {
    assistantFolders = await listAssistantFolders().catch(() => []);
  }

  async function pickAssistantFolder() {
    assistantFolderError = "";
    const picked = await openDialog({ directory: true, title: m.assistant_folders_pick_title() }).catch(() => null);
    if (typeof picked !== "string" || !picked) return;
    try {
      assistantFolders = await addAssistantFolder(picked);
    } catch (e) {
      assistantFolderError = String(e);
    }
  }

  async function dropAssistantFolder(path: string) {
    assistantFolderError = "";
    try {
      assistantFolders = await removeAssistantFolder(path);
    } catch (e) {
      assistantFolderError = String(e);
    }
  }

  $effect(() => {
    if (active === "assistant") void refreshAssistantFolders();
  });

  function toggleBarItem(item: BarItem) {
    if (layout.on) layout.setHidden(item.id, item.shown);
    else ui.setTabHidden(item.id, item.shown);
  }

  async function resetPages() {
    const ok = await confirm.ask({ title: m.layout_reset_all_title(), message: m.layout_reset_all_message(), ok: m.settings_custom_layout_reset() });
    if (ok) layout.resetAll();
  }

  let reportNote = $state("");
  async function saveReport() {
    reportNote = "";
    try {
      const path = await save({ defaultPath: "pob-redux-diagnostics.txt", filters: [{ name: m.settings_report_filetype(), extensions: ["txt"] }] });
      if (!path) return;
      await exportDiagnostics(path);
      reportNote = m.settings_report_saved();
    } catch (e) {
      reportNote = m.settings_report_failed({ error: String(e) });
    }
  }

  let exportNote = $state("");
  let importNote = $state("");
  let importing = $state<SettingsFile | null>(null);
  const settingsFilter = () => [{ name: m.settings_file_type(), extensions: ["json"] }];
  async function exportSettings() {
    exportNote = "";
    try {
      const path = await save({ defaultPath: "pob-redux-settings.json", filters: settingsFilter() });
      if (!path) return;
      const file = collectSettings(localStorage, await layout.files(), version || undefined);
      await writeTextFile(path, JSON.stringify(file, null, 2));
      exportNote = m.settings_report_saved();
    } catch (e) {
      exportNote = m.settings_report_failed({ error: String(e) });
    }
  }
  async function importSettings() {
    importNote = "";
    try {
      const path = await openDialog({ multiple: false, directory: false, filters: settingsFilter() });
      if (typeof path !== "string") return;
      const file = parseSettingsFile(await readTextFile(path));
      if (file) importing = file;
      else importNote = m.settings_file_invalid();
    } catch (e) {
      importNote = m.settings_file_read_failed({ error: String(e) });
    }
  }

  let tray = $state<TrayStatus | null>(null);
  let trayBusy = $state(false);
  let trayNote = $state("");
  trayStatus().then((v) => (tray = v)).catch(() => {});
  async function changeTray(change: () => Promise<TrayStatus>) {
    trayBusy = true;
    trayNote = "";
    try {
      tray = await change();
    } catch (e) {
      trayNote = m.settings_tray_failed({ error: String(e) });
      tray = await trayStatus().catch(() => tray);
    } finally {
      trayBusy = false;
    }
  }

  let nativeEngine = $state<NativeEngineStatus | null>(null);
  let nativeEngineBusy = $state(false);
  let nativeEngineNote = $state("");
  nativeEngineStatus().then((v) => (nativeEngine = v)).catch(() => {});
  async function changeNativeEngine(on: boolean) {
    nativeEngineBusy = true;
    nativeEngineNote = "";
    try {
      nativeEngine = await setNativeEngine(on);
      await build.run(async () => {}, { user: false });
    } catch (e) {
      nativeEngineNote = m.settings_tray_failed({ error: String(e) });
      nativeEngine = await nativeEngineStatus().catch(() => nativeEngine);
    } finally {
      nativeEngineBusy = false;
    }
  }

  let links = $state<LinkHandler[]>([]);
  let linkBusy = $state(false);
  let linkNote = $state("");
  linkHandlers().then((v) => (links = v)).catch(() => {});
  async function toggleLink(scheme: LinkHandler["scheme"], on: boolean) {
    linkBusy = true;
    linkNote = "";
    try {
      links = await setLinkHandler(scheme, on);
    } catch (e) {
      linkNote = m.settings_links_failed({ error: String(e) });
      links = await linkHandlers().catch(() => links);
    } finally {
      linkBusy = false;
    }
  }
  const linkHint = (h: LinkHandler) =>
    h.owner === "redux" ? m.settings_links_redux() : h.owner === "other" && h.app ? m.settings_links_other({ app: h.app }) : m.settings_links_none();

  const mcpUrl = $derived(mcp.status?.running ? mcp.status.url : null);
  const mcpToken = $derived(mcp.status?.token ?? "");
  const claudeCmd = $derived(
    mcpUrl ? `claude mcp add --transport http pob-redux ${mcpUrl} --header "Authorization: Bearer ${mcpToken}"` : "",
  );
  const jsonCfg = $derived(mcpUrl ? mcpConfigJson(mcp.status) : "");
  let copied = $state("");
  let checked = $state(false);
  let version = $state("");
  getVersion().then((v) => (version = v)).catch(() => {});
  async function copy(key: string, text: string) {
    try {
      await writeText(text);
      copied = key;
      setTimeout(() => (copied = ""), 1200);
    } catch {}
  }

  const themes = $derived<[Theme, string][]>([
    ["system", m.theme_system()],
    ["dark", m.theme_dark()],
    ["light", m.theme_light()],
    ["wraeclast", m.theme_wraeclast()],
    ["abyss", m.theme_abyss()],
    ["breach", m.theme_breach()],
    ["ritual", m.theme_ritual()],
    ["delirium", m.theme_delirium()],
    ["ezomyr", m.theme_ezomyr()],
    ["harvest", m.theme_harvest()],
    ["wildwood", m.theme_wildwood()],
    ["kingsmarch", m.theme_kingsmarch()],
  ]);
  const SWATCHES = ["--bg-3", "--line-2", "--ramp-2", "--fg-0", "--focus", "--brand"];
  const cursorOptions = $derived.by(() => {
    const named: Record<string, string> = {
      default: m.settings_cursor_default(),
      contrast: m.settings_cursor_contrast(),
      contrastinvert: m.settings_cursor_contrast_inverted(),
      contrastgreenarmour: m.settings_cursor_green(),
      contrastgreenarmourinv: m.settings_cursor_green_inverted(),
      contrastpinkarmour: m.settings_cursor_pink(),
      contrastpinkarmourinv: m.settings_cursor_pink_inverted(),
    };
    const rank = (id: string) => {
      const i = Object.keys(named).indexOf(id);
      return i < 0 ? Infinity : i;
    };
    const skins = [...CURSORS].sort((a, b) => Number(a.startsWith("contrast")) - Number(b.startsWith("contrast")) || rank(a) - rank(b));
    return [
      { id: "system", label: m.settings_cursor_system(), image: undefined, preview: undefined },
      ...skins.map((id) => ({
        id,
        label: named[id] ?? id.charAt(0).toUpperCase() + id.slice(1),
        image: cursorImage(id, "arrow", true),
        preview: cursorValue(id, "hover", "pointer") ?? undefined,
      })),
    ];
  });
  const languages = $derived<[LocalePreference, string][]>([
    ["system", m.settings_language_system({ language: LOCALE_LABEL[locale.system] })],
    ...LOCALES.map((l): [LocalePreference, string] => [l, LOCALE_LABEL[l]]),
  ]);
  const languageNames = $derived.by(() => {
    try {
      return new Intl.DisplayNames([locale.current], { type: "language", languageDisplay: "standard" });
    } catch {
      return null;
    }
  });
  const languageName = (tag: string) => languageNames?.of(tag);
  let wakeSetupOpen = $state(false);

  const SPEEDS = [0.85, 1, 1.15, 1.3, 1.5, 1.75];
  const speedLabel = (s: number) => (s === 1 ? m.tts_speed_normal() : `${new Intl.NumberFormat(locale.current).format(s)}×`);

  async function pickReference() {
    const path = await openDialog({ multiple: false, directory: false, filters: [{ name: "WAV", extensions: ["wav"] }] });
    if (typeof path === "string") handsfree.setServer({ reference: path });
  }
  const FONT_LABELS: Record<UiFont, () => string> = { figtree: m.settings_font_figtree, system: m.settings_font_system, custom: m.settings_font_custom };
  async function pickFont() {
    const path = await openDialog({ multiple: false, directory: false, filters: [{ name: m.settings_font_file(), extensions: ["ttf", "otf", "woff", "woff2"] }] });
    if (typeof path === "string") await ui.importFont(path);
  }
  const WHISPER_NAMES: Record<string, string> = { tiny: "Tiny", base: "Base", small: "Small", "large-v3-turbo": "Large v3 Turbo" };
  const modelSize = (x: VoiceModel | undefined) => m.voice_size({ size: Math.round((x?.bytes ?? 0) / 1e6) });
  const modelLabel = (x: VoiceModel) =>
    [`${WHISPER_NAMES[x.id.replace(/\.en$/, "")] ?? x.id}, ${x.english ? m.voice_english_only() : m.voice_any_language()}`, modelSize(x), x.installed ? m.voice_downloaded() : ""]
      .filter(Boolean)
      .join(", ");
  const speechLanguages = $derived([
    { value: "auto", label: m.voice_language_auto() },
    ...(voice.status?.languages ?? [])
      .map((code) => {
        let label = code;
        try {
          label = languageName(code) ?? code;
        } catch {}
        return { value: code, label, detail: code };
      })
      .sort((a, b) => a.label.localeCompare(b.label, locale.current)),
  ]);
  const scalePresets = [0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];
  const scales = $derived(scalePresets.includes(ui.scale) ? scalePresets : [...scalePresets, ui.scale].sort((a, b) => a - b));
  const pct = (s: number) => `${Math.round(s * 100)}%`;

  const v = $derived(appOptions.values);

  const dm = $derived(decider.current);
  let keyDraft = $state("");
  let baseDraft = $derived(dm && dm.base_url !== dm.default_base ? dm.base_url : "");
  let modelDraft = $derived(dm && dm.model !== dm.default_model ? dm.model : "");
  let accountDraft = $derived(dm?.account ?? "");
  const modelInfo = $derived(dm?.models.find((info) => info.id === dm.model));
  async function saveDecideKey() {
    if (!dm || !keyDraft.trim()) return;
    await decider.saveKey(dm.key_id, keyDraft.trim());
    keyDraft = "";
  }

  const assistantTone = $derived<Tone>(chat.ready ? "ok" : "warn");
  const mcpTone = $derived<Tone>(mcp.status?.running ? "ok" : "off");
  const mcpState = $derived(mcp.status?.running ? m.settings_mcp_running_port({ port: mcp.status.port }) : m.status_off());
  const decideTone = $derived<Tone>(decider.enabled ? (decider.ready ? "ok" : "warn") : "off");
  const decideState = $derived(decider.enabled ? (decider.ready ? m.status_on() : m.status_needs_setup()) : m.status_off());

  const sections = $derived<{ id: string; label: string; tone?: Tone; gap?: boolean }[]>([
    { id: "general", label: m.settings_general() },
    { id: "appearance", label: m.settings_appearance() },
    { id: "build", label: m.settings_build() },
    { id: "audio", label: m.settings_audio() },
    { id: "hotkeys", label: m.settings_hotkeys() },
    { id: "assistant", label: m.settings_assistant(), tone: assistantTone, gap: true },
    { id: "mcp", label: m.settings_mcp(), tone: mcpTone },
    { id: "plugins", label: m.settings_plugins(), gap: true },
    { id: "experimental", label: m.settings_experimental(), tone: decideTone },
    { id: "about", label: m.settings_about() },
  ]);

  const generalShortcuts = $derived<{ label: string; keys: string[] }[]>([
    { label: m.hk_ref_palette(), keys: ["Mod+K"] },
    { label: m.hk_ref_assistant(), keys: ["Mod+L"] },
    { label: m.hk_ref_save(), keys: ["Mod+S"] },
    { label: m.hk_ref_save_as(), keys: ["Mod+Shift+S"] },
    { label: m.hk_ref_sidebar(), keys: ["Mod+B"] },
    { label: m.hk_ref_settings(), keys: ["Mod+,"] },
    { label: m.hk_ref_builds(), keys: ["Mod+O"] },
    { label: m.hk_ref_tabs(), keys: ["Mod+1–9"] },
    { label: m.hk_ref_cycle_tab(), keys: ["Ctrl+Tab", "Ctrl+Shift+Tab"] },
    { label: m.hk_ref_history(), keys: isMac ? ["Mod+[", "Mod+]"] : ["Alt+←", "Alt+→"] },
    { label: m.hk_ref_history_mouse(), keys: [m.hk_mouse_button({ n: 4 }), m.hk_mouse_button({ n: 5 })] },
    { label: m.hk_ref_zoom(), keys: ["Mod+=", "Mod+-", "Mod+0"] },
  ]);

  const treeShortcuts = $derived<{ label: string; keys: string[] }[]>([
    { label: m.hk_ref_tree_search(), keys: ["/", "Mod+F"] },
    { label: m.hk_ref_tree_diff(), keys: ["Mod+D"] },
    { label: m.hk_ref_tree_undo(), keys: ["Mod+Z", "Mod+Y"] },
    { label: m.hk_ref_tree_fit(), keys: ["F"] },
    { label: m.hk_ref_tree_focus(), keys: ["H", "A"] },
    { label: m.hk_ref_tree_power(), keys: ["P", "R"] },
    { label: m.hk_ref_tree_unalloc(), keys: ["U"] },
    { label: m.hk_ref_tree_path(), keys: ["Shift"] },
    { label: m.hk_ref_tree_hold_tip(), keys: ["Alt"] },
  ]);

  const SLOTS = [0, 1] as const;
  const attrLabel: Record<Attribute, () => string> = { str: m.tree_strength, dex: m.tree_dexterity, int: m.tree_intelligence };
  const attrKeysChanged = $derived(ATTRIBUTES.some((a) => ui.treeAttrKeys[a].some((k, i) => k !== DEFAULT_ATTR_KEYS[a][i])));
  function captureTreeKey(e: KeyboardEvent): string | { error: string } {
    const key = attrKeyToken(e);
    if (!key) return { error: m.hotkey_single_key() };
    return TREE_KEYS.has(key) ? { error: m.hotkey_tree_taken() } : key;
  }

  const viewShortcuts = $derived<{ label: string; keys: string[] }[]>([
    { label: m.hk_ref_calcs_filter(), keys: ["Mod+F"] },
    { label: m.hk_ref_new_skill_group(), keys: ["Mod+N"] },
    { label: m.hk_ref_move_panel(), keys: ["Alt+Arrows"] },
    { label: m.hk_ref_scroll_tip(), keys: ["Mod+Scroll"] },
  ]);
  const active = $derived(sections.some((s) => s.id === appOptions.section) ? appOptions.section : "general");
  let pool = $state<PoolStatus | null>(null);
  $effect(() => {
    if (active !== "about") return;
    poolStatus()
      .then((p) => (pool = p))
      .catch(() => (pool = null));
  });
  let scroller = $state<HTMLDivElement | null>(null);

  function go(id: string) {
    appOptions.section = id;
    scroller?.scrollTo({ top: 0 });
  }

  function onNavKey(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const i = sections.findIndex((s) => s.id === active);
    const next = sections[(i + (e.key === "ArrowDown" ? 1 : sections.length - 1)) % sections.length];
    go(next.id);
    (e.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-section="${next.id}"]`)?.focus();
  }

  function close() {
    appOptions.open = false;
  }

  onMount(() => {
    void decider.init();
    void voice.init();
    void handsfree.refresh();
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "Escape" || document.querySelector('[role="alertdialog"], [aria-modal="true"]')) return;
      close();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });
</script>

{#snippet voiceSample(none: string, transcript: boolean)}
  <div class="opt">
    <span>
      {m.tts_server_reference()}
      <span class="hint">{handsfree.server.reference ? handsfree.server.reference.split(/[\\/]/).pop() : none}</span>
    </span>
    <div class="row">
      {#if handsfree.server.reference}
        <button class="btn sm ghost" onclick={() => handsfree.setServer({ reference: "", referenceText: "" })}>{m.provider_remove()}</button>
      {/if}
      <button class="btn sm" onclick={pickReference}>{m.tts_server_reference_pick()}</button>
    </div>
  </div>
  {#if transcript && handsfree.server.reference}
    <div class="opt">
      <span>
        {m.tts_server_reference_text()}
        <span class="hint">{m.tts_server_reference_text_hint()}</span>
      </span>
      <input class="input reftext" value={handsfree.server.referenceText} aria-label={m.tts_server_reference_text()} onchange={(e) => handsfree.setServer({ referenceText: (e.target as HTMLInputElement).value.trim() })} />
    </div>
  {/if}
{/snippet}

{#snippet head(title: string, desc: string, status?: string, tone?: Tone)}
  <header class="phead">
    <div class="ptitle">
      <h1>{title}</h1>
      {#if status}
        <span class={["badge", { num: !tone }]}>
          {#if tone}<span class="bdot {tone}" aria-hidden="true"></span>{/if}
          {status}
        </span>
      {/if}
    </div>
    <p>{desc}</p>
  </header>
{/snippet}

<div class="settings">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <nav class="snav scroll-hint" {@attach scrollHint} aria-label={m.settings_sections()} onkeydown={onNavKey}>
    <div class="label ntitle">{m.settings_title()}</div>
    {#each sections as s (s.id)}
      {#if s.gap}<hr class="nsep" />{/if}
      <button class={["nitem", { on: active === s.id }]} aria-current={active === s.id ? "page" : undefined} data-section={s.id} onclick={() => go(s.id)}>
        <span>{s.label}</span>
        {#if s.tone === "ok" || s.tone === "warn"}<span class="ndot {s.tone}" aria-hidden="true"></span>{/if}
      </button>
    {/each}
  </nav>

  <div class="sbody scroll-hint" {@attach scrollHint} bind:this={scroller}>
    <div class="sinner">
      {#if active === "general"}
        {@render head(m.settings_general(), m.settings_general_desc())}
        <div class="rows">
          <div class="opt">
            <span>
              {m.settings_language()}
              <span class="hint">{m.settings_language_hint()}</span>
            </span>
            <div class="langpick">
              <SearchSelect
                value={locale.preference}
                options={languages.map(([value, label]) => ({ value, label, detail: value === "system" ? undefined : languageName(value) }))}
                label={m.settings_language()}
                onchange={(v) => locale.set(v as LocalePreference)}
              >
                {#snippet lead(id)}
                  {#if id === "system"}<Icon name="globe" size={14} />{:else}<LocaleFlag locale={id} />{/if}
                {/snippet}
              </SearchSelect>
            </div>
          </div>
        </div>
        <h2 class="label ghead">{m.settings_saving()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.settings_autosave()}
              <span class="hint">{m.settings_autosave_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={ui.autoSave} onchange={(e) => ui.setAutoSave((e.target as HTMLInputElement).checked)} />
          </label>
          {#if ui.autoSave}
            <label class="opt">
              <span>{m.settings_autosave_every()}</span>
              <select class="select" value={String(ui.autoSaveMinutes)} onchange={(e) => ui.setAutoSave(true, Number((e.target as HTMLSelectElement).value))}>
                {#each AUTO_SAVE_MINUTES as n (n)}
                  <option value={String(n)}>{m.settings_autosave_minutes({ count: n })}</option>
                {/each}
              </select>
            </label>
          {/if}
        </div>
        <h2 class="label ghead">{m.settings_startup()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.settings_start_empty()}
              <span class="hint">{m.settings_start_empty_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={ui.startEmpty} onchange={(e) => ui.setStartEmpty((e.target as HTMLInputElement).checked)} />
          </label>
          {#if tray}
            <label class="opt">
              <span>
                {m.settings_tray()}
                <span class="hint">{tray.available ? m.settings_tray_hint() : m.settings_tray_unavailable()}</span>
              </span>
              <input
                class="switch"
                type="checkbox"
                role="switch"
                checked={tray.tray}
                disabled={trayBusy || (!tray.available && !tray.tray)}
                onchange={(e) => changeTray(() => setTray((e.target as HTMLInputElement).checked))}
              />
            </label>
            <label class="opt">
              <span>
                {m.settings_autostart()}
                <span class="hint">{m.settings_autostart_hint()}</span>
              </span>
              <input
                class="switch"
                type="checkbox"
                role="switch"
                checked={tray.autostart}
                disabled={trayBusy}
                onchange={(e) => changeTray(() => setAutostart((e.target as HTMLInputElement).checked))}
              />
            </label>
            {#if trayNote}<div class="opt"><span class="hint warn">{trayNote}</span></div>{/if}
          {/if}
        </div>
        {#if gpu.status}
          <h2 class="label ghead">{m.settings_graphics()}</h2>
          <div class="rows">
            <div class="opt">
              <span>
                {m.settings_gpu()}
                <span class="hint">{m.settings_gpu_hint()}</span>
                {#if gpu.status.forced}
                  <span class="hint warn">{m.settings_gpu_forced()}</span>
                {/if}
              </span>
              <select
                class="select"
                value={gpu.status.mode}
                disabled={gpu.status.forced}
                aria-label={m.settings_gpu()}
                onchange={(e) => gpu.set((e.target as HTMLSelectElement).value as GpuMode)}
              >
                <option value="auto">{gpu.status.auto_on ? m.settings_gpu_auto_on() : m.settings_gpu_auto_off()}</option>
                <option value="on">{m.settings_gpu_on()}</option>
                <option value="shm">{m.settings_gpu_shm()}</option>
                <option value="off">{m.settings_gpu_off()}</option>
              </select>
            </div>
            <label class="opt">
              <span>
                {m.settings_gfx_cpu_paint()}
                <span class="hint">{m.settings_gfx_cpu_paint_hint()}</span>
              </span>
              <input
                class="switch"
                type="checkbox"
                role="switch"
                checked={gpu.status.options.cpu_paint}
                disabled={!gpu.drawsOnGpu}
                onchange={(e) => gpu.setOption("cpu_paint", (e.target as HTMLInputElement).checked)}
              />
            </label>
            <label class="opt">
              <span>
                {m.settings_gfx_timer()}
                <span class="hint">{m.settings_gfx_timer_hint()}</span>
              </span>
              <input class="switch" type="checkbox" role="switch" checked={gpu.status.options.timer} onchange={(e) => gpu.setOption("timer", (e.target as HTMLInputElement).checked)} />
            </label>
            {#if gpu.status.wayland || gpu.status.options.x11}
              <label class="opt">
                <span>
                  {m.settings_gfx_x11()}
                  <span class="hint">{m.settings_gfx_x11_hint()}</span>
                </span>
                <input class="switch" type="checkbox" role="switch" checked={gpu.status.options.x11} onchange={(e) => gpu.setOption("x11", (e.target as HTMLInputElement).checked)} />
              </label>
            {/if}
            {#if gpu.status.skia_compositor || gpu.status.options.legacy_compositor}
              <label class="opt">
                <span>
                  {m.settings_gfx_legacy_compositor()}
                  <span class="hint">{m.settings_gfx_legacy_compositor_hint()}</span>
                </span>
                <input
                  class="switch"
                  type="checkbox"
                  role="switch"
                  checked={gpu.status.options.legacy_compositor}
                  onchange={(e) => gpu.setOption("legacy_compositor", (e.target as HTMLInputElement).checked)}
                />
              </label>
            {/if}
            {#if gpu.needsRestart}
              <div class="opt">
                <span class="hint warn">{m.settings_gpu_restart()}</span>
                <button class="btn sm" onclick={() => gpu.restart()}>{m.update_restart()}</button>
              </div>
            {/if}
          </div>
          <p class="note">{m.settings_gfx_note()}</p>
        {/if}
        <h2 class="label ghead">{m.settings_links_trade()}</h2>
        <div class="rows">
          {#each links as h (h.scheme)}
            <label class="opt">
              <span>
                {h.game === "poe1" ? m.settings_links_poe1() : m.settings_links_poe2()}
                <span class="hint">{linkHint(h)}</span>
              </span>
              <input
                class="switch"
                type="checkbox"
                role="switch"
                checked={h.owner === "redux"}
                disabled={linkBusy}
                onchange={(e) => toggleLink(h.scheme, (e.target as HTMLInputElement).checked)}
              />
            </label>
          {/each}
          {#if linkNote}<div class="opt"><span class="hint warn">{linkNote}</span></div>{/if}
          <label class="opt">
            <span>
              {m.tradewin_enable()}
              <span class="hint">{m.tradewin_enable_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={tradeWindow.inApp} onchange={(e) => tradeWindow.setInApp((e.target as HTMLInputElement).checked)} />
          </label>
        </div>
        <h2 class="label ghead">{m.settings_file()}</h2>
        <div class="rows">
          <div class="opt">
            <span>
              {m.settings_export()}
              <span class="hint">{m.settings_export_hint()}</span>
            </span>
            <div class="row">
              {#if exportNote}<span class="dim">{exportNote}</span>{/if}
              <button class="btn sm ghost" onclick={exportSettings}>{m.settings_export_button()}</button>
            </div>
          </div>
          <div class="opt">
            <span>
              {m.settings_import()}
              <span class="hint">{m.settings_import_hint()}</span>
            </span>
            <div class="row">
              {#if importNote}<span class="dim">{importNote}</span>{/if}
              <button class="btn sm ghost" onclick={importSettings}>{m.settings_import_button()}</button>
            </div>
          </div>
        </div>
        {#if importing}<SettingsImportDialog file={importing} onclose={() => (importing = null)} />{/if}
      {:else if active === "appearance"}
        {@render head(m.settings_appearance(), m.settings_appearance_desc())}
        <div class="rows">
          <div class="opt themeopt">
            <span>
              {m.settings_theme()}
              <span class="hint">{m.settings_theme_hint()}</span>
            </span>
            <div class="themes" role="radiogroup" aria-label={m.settings_theme()}>
              {#each themes as [id, label] (id)}
                <button role="radio" aria-checked={ui.theme === id} class={[["tcard", id === "system" ? "system scope-dark" : `scope-${id}`], { on: ui.theme === id }]} onclick={() => ui.setTheme(id)}>
                  {#if id === "system"}<span class="lighthalf scope-light"></span>{/if}
                  <span class="tname">{label}<i class="cursor"></i></span>
                  <span class="sw">
                    {#if id === "system"}
                      <i class="scope-dark" style:background="var(--fg-0)"></i><i class="scope-dark" style:background="var(--bg-3)"></i><i class="scope-light" style:background="var(--fg-0)"></i><i class="scope-light" style:background="var(--bg-3)"></i>
                    {:else}
                      {#each SWATCHES as v (v)}<i style:background={`var(${v})`}></i>{/each}
                    {/if}
                  </span>
                </button>
              {/each}
            </div>
          </div>
          <div class="opt themeopt">
            <span>
              {m.settings_cursor()}
              <span class="hint">{m.settings_cursor_hint()}</span>
            </span>
            <div class="cursors" role="radiogroup" aria-label={m.settings_cursor()}>
              {#each cursorOptions as c (c.id)}
                <button role="radio" aria-checked={ui.cursor === c.id} class={["ccard", { on: ui.cursor === c.id }]} title={c.label} style:cursor={c.preview} onclick={() => ui.setCursor(c.id)}>
                  {#if c.image}
                    <img src={c.image} alt="" />
                  {:else}
                    <svg viewBox="0 0 32 32" width="32" height="32" aria-hidden="true"><path d="M7 4v21l5.5-5.2 3.6 8.2 3.3-1.4-3.5-8.1H23z" fill="var(--fg-0)" stroke="var(--bg-0)" stroke-width="1.4" stroke-linejoin="round" /></svg>
                  {/if}
                  <span class="cname">{c.label}</span>
                </button>
              {/each}
            </div>
          </div>
          <div class="opt">
            <span>
              {m.settings_contrast()}
              <span class="hint">{m.settings_contrast_hint()}</span>
            </span>
            <div class="ctrast">
              <button class={["btn sm", { on: ui.contrastAuto }]} aria-pressed={ui.contrastAuto} onclick={() => ui.setContrastAuto(!ui.contrastAuto)}>{m.common_auto()}</button>
              <input
                class="range"
                type="range"
                min="0"
                max="100"
                step="5"
                value={ui.contrastEffective}
                disabled={ui.contrastAuto}
                aria-label={m.settings_contrast_level()}
                oninput={(e) => ui.setContrastLevel(Number((e.target as HTMLInputElement).value))}
              />
              <span class="num ctval">{ui.contrastEffective}%</span>
            </div>
          </div>
          <label class="opt">
            <span>
              {m.settings_font()}
              <span class="hint">{m.settings_font_hint()}</span>
            </span>
            <select class="select" value={ui.font} onchange={(e) => ui.setFont((e.target as HTMLSelectElement).value as UiFont)}>
              {#each FONTS as f (f)}
                <option value={f}>{FONT_LABELS[f]()}</option>
              {/each}
            </select>
          </label>
          {#if ui.font === "custom"}
            <div class="opt">
              <span>
                {m.settings_font_file()}
                <span class="hint">{ui.fontName ?? m.settings_font_file_none()}</span>
                {#if ui.fontError}<span class="hint bad">{ui.fontError}</span>{/if}
              </span>
              <div class="row">
                {#if ui.fontCopy}
                  <button class="btn sm ghost" onclick={() => ui.removeFont()}>{m.common_remove()}</button>
                {/if}
                <button class="btn sm" onclick={pickFont}>{m.settings_font_file_pick()}</button>
              </div>
            </div>
          {/if}
          <label class="opt">
            <span>
              {m.settings_scale()}
              <span class="hint">{osKeys(m.settings_scale_hint())}</span>
              {#if ui.scaleLimited}
                <span class="hint warn">{m.settings_scale_limited({ applied: pct(ui.scaleApplied), wanted: pct(ui.scale) })}</span>
              {/if}
            </span>
            <select class="select" value={String(ui.scale)} onchange={(e) => ui.setScale(Number((e.target as HTMLSelectElement).value))}>
              {#each scales as s (s)}
                <option value={String(s)}>{pct(s)}</option>
              {/each}
            </select>
          </label>
          <label class="opt">
            <span>
              {m.settings_tab_icons()}
              <span class="hint">{m.settings_tab_icons_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={ui.tabIcons} onchange={(e) => ui.setTabIcons((e.target as HTMLInputElement).checked)} />
          </label>
          <div class="opt themeopt">
            <span>
              {layout.on ? m.settings_pages() : m.settings_tabs()}
              <span class="hint">{layout.on ? m.settings_pages_hint() : m.settings_tabs_hint()}</span>
            </span>
            <div class="chips" role="group" aria-label={layout.on ? m.settings_pages() : m.settings_tabs()}>
              {#each barItems as item (item.id)}
                <button class={["chip", { on: item.shown }]} aria-pressed={item.shown} disabled={item.locked} onclick={() => toggleBarItem(item)}>{item.label}</button>
              {/each}
            </div>
          </div>
          <div class="opt">
            <span>
              {m.settings_custom_layout()}
              <span class="hint">{m.settings_custom_layout_hint()}</span>
            </span>
            <div class="row">
              {#if layout.on}
                <button class="btn sm ghost" onclick={resetPages}>{m.settings_custom_layout_reset()}</button>
              {/if}
              <input
                class="switch"
                type="checkbox"
                role="switch"
                aria-label={m.settings_custom_layout()}
                checked={layout.on}
                onchange={(e) => layout.setOn((e.target as HTMLInputElement).checked)}
              />
            </div>
          </div>
          {#if layout.on}
            <label class="opt">
              <span>
                {m.settings_snap()}
                <span class="hint">{m.settings_snap_hint({ key: shortcutLabel("Mod") })}</span>
              </span>
              <input class="switch" type="checkbox" role="switch" checked={ui.snapDividers} onchange={(e) => ui.setSnapDividers((e.target as HTMLInputElement).checked)} />
            </label>
          {/if}
        </div>
      {:else if active === "build"}
        {@render head(m.settings_build(), m.settings_build_desc())}
        <h2 class="label ghead">{m.settings_tree()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.settings_tree_asc_centre()}
              <span class="hint">{m.settings_tree_asc_centre_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={ui.treeAscCentre} onchange={(e) => ui.setTreeAscCentre((e.target as HTMLInputElement).checked)} />
          </label>
          <label class="opt">
            <span>
              {m.settings_tree_gpu()}
              <span class="hint">{m.settings_tree_gpu_hint()}</span>
              {#if !gpuSupported}
                <span class="hint warn">{m.settings_tree_gpu_unavailable()}</span>
              {/if}
            </span>
            <input class="switch" type="checkbox" role="switch" checked={ui.treeGpu && gpuSupported} disabled={!gpuSupported} onchange={(e) => ui.setTreeGpu((e.target as HTMLInputElement).checked)} />
          </label>
          <div class="opt">
            <span>
              {m.settings_tree_speed()}
              <span class="hint">{build.loaded ? m.settings_tree_speed_hint() : m.settings_tree_speed_no_build()}</span>
            </span>
            <button class="btn sm ghost" disabled={!build.loaded} onclick={() => treeSpeed.request()}>{m.settings_tree_speed_run()}</button>
          </div>
        </div>
        {#if v}
          <div class="cols bcols">
            <div>
              <h2 class="label ghead">{m.settings_numbers_format()}</h2>
              <div class="rows">
                <label class="opt">
                  <span>{m.settings_thousands_show()}</span>
                  <input
                    class="switch"
                    type="checkbox"
                    role="switch"
                    checked={v.showThousandsSeparators}
                    onchange={(e) => appOptions.set({ showThousandsSeparators: (e.target as HTMLInputElement).checked })}
                  />
                </label>
                <label class="opt">
                  <span>{m.settings_thousands_separator()}</span>
                  <input
                    class="input chr"
                    maxlength="1"
                    value={v.thousandsSeparator}
                    onchange={(e) => appOptions.set({ thousandsSeparator: (e.target as HTMLInputElement).value || "," })}
                  />
                </label>
                <label class="opt">
                  <span>{m.settings_decimal_separator()}</span>
                  <input
                    class="input chr"
                    maxlength="1"
                    value={v.decimalSeparator}
                    onchange={(e) => appOptions.set({ decimalSeparator: (e.target as HTMLInputElement).value || "." })}
                  />
                </label>
              </div>
            </div>
            <div>
              <h2 class="label ghead">{m.settings_numbers_defaults()}</h2>
              <div class="rows">
                <label class="opt">
                  <span>{m.settings_gem_quality()}</span>
                  <input
                    class="input num"
                    type="number"
                    min="0"
                    max="20"
                    value={v.defaultGemQuality}
                    onchange={(e) => appOptions.set({ defaultGemQuality: Math.max(0, Math.min(20, Number((e.target as HTMLInputElement).value) || 0)) })}
                  />
                </label>
                <label class="opt">
                  <span>{m.settings_char_level()}</span>
                  <input
                    class="input num"
                    type="number"
                    min="1"
                    max="100"
                    value={v.defaultCharLevel}
                    onchange={(e) => appOptions.set({ defaultCharLevel: Math.max(1, Math.min(100, Number((e.target as HTMLInputElement).value) || 1)) })}
                  />
                </label>
                <label class="opt">
                  <span>{m.settings_affix_quality()}</span>
                  <select class="select" value={String(v.defaultItemAffixQuality)} onchange={(e) => appOptions.set({ defaultItemAffixQuality: Number((e.target as HTMLSelectElement).value) })}>
                    <option value="0">{m.settings_affix_worst()}</option>
                    <option value="0.25">25%</option>
                    <option value="0.5">{m.settings_affix_average()}</option>
                    <option value="0.75">75%</option>
                    <option value="1">{m.settings_affix_best()}</option>
                  </select>
                </label>
              </div>
            </div>
          </div>
          <p class="note">{m.settings_numbers_note()}</p>
        {:else}
          <p class="note">{m.settings_numbers_waiting()}</p>
        {/if}
        {#if nativeEngine}
          <h2 class="label ghead">{m.settings_diag_engine()}</h2>
          <div class="rows">
            <label class="opt">
              <span>
                {m.settings_native_engine()}
                <span class="hint">{m.settings_native_engine_hint()}</span>
                {#if nativeEngineNote}<span class="hint warn">{nativeEngineNote}</span>{/if}
              </span>
              <input
                class="switch"
                type="checkbox"
                role="switch"
                checked={nativeEngine.on}
                disabled={nativeEngineBusy || nativeEngine.forced}
                onchange={(e) => changeNativeEngine((e.target as HTMLInputElement).checked)}
              />
            </label>
          </div>
        {/if}
      {:else if active === "audio"}
        {@render head(m.settings_audio(), m.settings_audio_desc())}
        <h2 class="label ghead">{m.settings_audio_speech()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.voice_enable()}
              <span class="hint">{m.voice_enable_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={voice.enabled} onchange={(e) => voice.setEnabled((e.target as HTMLInputElement).checked)} />
          </label>
          <div class="opt">
            <span>
              {m.voice_model()}
              <span class="hint">
                {m.voice_model_hint()}
                {voice.current?.installed ? m.voice_model_downloaded() : m.voice_model_download({ size: modelSize(voice.current) })}
              </span>
            </span>
            <div class="row">
              <select
                class="select"
                value={voice.model}
                disabled={voice.phase !== "idle" || voice.progress !== null}
                aria-label={m.voice_model()}
                onchange={(e) => voice.setModel((e.target as HTMLSelectElement).value)}
              >
                {#each voice.status?.models ?? [] as x (x.id)}
                  <option value={x.id}>{modelLabel(x)}</option>
                {/each}
              </select>
              {#if voice.progress !== null}
                <span class="dim num">{m.voice_downloading({ pct: voice.progress })}</span>
              {:else if voice.current?.installed}
                <button class="btn sm ghost" disabled={voice.phase !== "idle"} onclick={() => voice.remove()}>{m.provider_remove()}</button>
              {:else}
                <button class="btn sm" disabled={!voice.current} onclick={() => voice.install()}>{m.voice_download()}</button>
              {/if}
            </div>
          </div>
          {#if voice.current && !voice.current.english}
            <div class="opt">
              <span>
                {m.voice_language()}
                <span class="hint">{m.voice_language_hint()}</span>
              </span>
              <div class="langpick">
                <SearchSelect value={voice.language ?? appSpeech()} options={speechLanguages} label={m.voice_language()} onchange={(v) => voice.setLanguage(v)} />
              </div>
            </div>
          {/if}
        </div>
        <h2 class="label ghead">{m.settings_audio_wake()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.wake_enable()}
              <span class="hint">{m.wake_enable_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={handsfree.wake} onchange={(e) => handsfree.setWake((e.target as HTMLInputElement).checked)} />
          </label>
          <div class="opt">
            <span>
              {m.wake_profile()}
              <span class="hint">{handsfree.profile ? m.wake_profile_set({ date: new Date(handsfree.profile * 1000).toLocaleDateString(locale.current) }) : m.wake_profile_none()}</span>
            </span>
            <div class="row">
              {#if handsfree.profile}
                <button class="btn sm ghost" onclick={() => handsfree.resetProfile()}>{m.wake_profile_reset()}</button>
              {/if}
              <button class="btn sm" disabled={!voice.current?.installed} onclick={() => (wakeSetupOpen = true)}>{handsfree.profile ? m.wake_profile_redo() : m.wake_profile_setup()}</button>
            </div>
          </div>
        </div>
        <h2 class="label ghead">{m.settings_audio_tts()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.tts_enable()}
              <span class="hint">{m.tts_enable_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={handsfree.speak} onchange={(e) => handsfree.setSpeak((e.target as HTMLInputElement).checked)} />
          </label>
          <div class="opt">
            <span>
              {m.tts_engine()}
              <span class="hint">{handsfree.engine === "server" ? m.tts_engine_server_hint() : handsfree.engine === "voxcpm" ? m.tts_engine_voxcpm_hint() : m.tts_engine_phonon_hint()}</span>
            </span>
            <select class="select voicepick" value={handsfree.engine} aria-label={m.tts_engine()} onchange={(e) => handsfree.setEngine((e.target as HTMLSelectElement).value as TtsEngine)}>
              <option value="phonon">{m.tts_engine_phonon()}</option>
              <option value="voxcpm">{m.tts_engine_voxcpm()}</option>
              <option value="server">{m.tts_engine_server()}</option>
            </select>
          </div>
          <div class="opt">
            <span>
              {m.tts_speed()}
              <span class="hint">{m.tts_speed_hint()}</span>
            </span>
            <select class="select voicepick" value={String(handsfree.speed)} aria-label={m.tts_speed()} onchange={(e) => handsfree.setSpeed(Number((e.target as HTMLSelectElement).value))}>
              {#each SPEEDS as s (s)}
                <option value={String(s)}>{speedLabel(s)}</option>
              {/each}
            </select>
          </div>
          {#if handsfree.engine === "voxcpm"}
            <div class="opt">
              <span>
                {m.tts_voxcpm()}
                <span class="hint">
                  {handsfree.vox?.installed
                    ? m.tts_voxcpm_ready()
                    : handsfree.vox && !handsfree.vox.supported
                      ? m.tts_voxcpm_unsupported()
                      : m.tts_voxcpm_missing({ size: m.voice_size_gb({ size: new Intl.NumberFormat(locale.current, { minimumFractionDigits: 1, maximumFractionDigits: 1 }).format((handsfree.vox?.bytes ?? 0) / 1e9) }) })}
                </span>
              </span>
              <div class="row">
                <button
                  class="btn sm ghost sq"
                  disabled={!handsfree.vox?.installed}
                  title={handsfree.speaking ? m.chat_stop_reading() : m.tts_test()}
                  aria-label={handsfree.speaking ? m.chat_stop_reading() : m.tts_test()}
                  onclick={() => (handsfree.speaking ? handsfree.stopSpeaking() : handsfree.say(m.tts_test_line()))}
                >
                  <Icon name={handsfree.speaking ? "stop" : "speaker-high"} size={13} />
                </button>
                <span class="ttsact">
                  {#if handsfree.vox?.files}
                    <button class="btn sm ghost" disabled={handsfree.speaking || handsfree.voxProgress !== null} onclick={() => handsfree.removeVox()}>{m.provider_remove()}</button>
                  {/if}
                  {#if handsfree.voxProgress !== null}
                    <span class="dim num">{m.voice_downloading({ pct: handsfree.voxProgress })}</span>
                    <button class="btn sm ghost" onclick={() => handsfree.cancelVox()}>{m.common_cancel()}</button>
                  {:else if !handsfree.vox?.installed && handsfree.vox?.supported !== false}
                    <button class="btn sm" onclick={() => handsfree.installVox()}>{m.voice_download()}</button>
                  {/if}
                </span>
              </div>
            </div>
            {@render voiceSample(m.tts_voxcpm_reference_none(), false)}
          {:else if handsfree.engine === "server"}
            <div class="opt">
              <span>
                {m.tts_server_address()}
                <span class="hint">{m.tts_server_address_hint()}</span>
              </span>
              <div class="row">
                <input class="input mono addr" value={handsfree.server.url} placeholder={DEFAULT_SPEECH_SERVER.url} aria-label={m.tts_server_address()} onchange={(e) => handsfree.setServer({ url: (e.target as HTMLInputElement).value.trim() })} />
                <input class="input mono model" value={handsfree.server.model} placeholder={DEFAULT_SPEECH_SERVER.model} aria-label={m.experimental_model()} onchange={(e) => handsfree.setServer({ model: (e.target as HTMLInputElement).value.trim() })} />
                <button
                  class="btn sm ghost sq"
                  disabled={!handsfree.canSpeak}
                  title={handsfree.speaking ? m.chat_stop_reading() : m.tts_test()}
                  aria-label={handsfree.speaking ? m.chat_stop_reading() : m.tts_test()}
                  onclick={() => (handsfree.speaking ? handsfree.stopSpeaking() : handsfree.say(m.tts_test_line()))}
                >
                  <Icon name={handsfree.speaking ? "stop" : "speaker-high"} size={13} />
                </button>
              </div>
            </div>
            {@render voiceSample(m.tts_server_reference_none(), true)}
          {:else}
            <div class="opt">
              <span>
                {m.tts_voice()}
                <span class="hint">{handsfree.tts?.installed ? m.tts_voice_ready() : m.tts_voice_missing({ size: m.voice_size({ size: Math.round((handsfree.tts?.bytes ?? 0) / 1e6) }) })}</span>
              </span>
              <div class="row">
                <select class="select voicepick" value={handsfree.voiceId} disabled={!handsfree.tts?.installed} aria-label={m.tts_voice()} onchange={(e) => handsfree.setVoice((e.target as HTMLSelectElement).value)}>
                  <option value="default">{m.tts_default_voice()}</option>
                  {#each handsfree.tts?.voices ?? [] as v (v.id)}
                    <option value={v.id}>{v.name}</option>
                  {/each}
                </select>
                <button
                  class="btn sm ghost sq"
                  disabled={!handsfree.tts?.installed || handsfree.switching}
                  title={handsfree.speaking ? m.chat_stop_reading() : m.tts_test()}
                  aria-label={handsfree.speaking ? m.chat_stop_reading() : m.tts_test()}
                  onclick={() => (handsfree.speaking ? handsfree.stopSpeaking() : handsfree.say(m.tts_test_line()))}
                >
                  <Icon name={handsfree.speaking ? "stop" : "speaker-high"} size={13} />
                </button>
                <span class="ttsact">
                  {#if handsfree.tts?.installed}
                    <button class="btn sm ghost" disabled={handsfree.speaking} onclick={() => handsfree.removeTts()}>{m.provider_remove()}</button>
                  {:else if handsfree.progress !== null}
                    <span class="dim num">{m.voice_downloading({ pct: handsfree.progress })}</span>
                  {:else}
                    <button class="btn sm" onclick={() => handsfree.installTts()}>{m.voice_download()}</button>
                  {/if}
                </span>
              </div>
            </div>
          {/if}
          {#if voice.error}
            <div class="opt err mono">{voice.error}</div>
          {/if}
          {#if handsfree.error}
            <div class="opt err mono">{handsfree.error}</div>
          {/if}
        </div>
        <p class="note">{m.voice_privacy()}</p>
        {#if wakeSetupOpen}<WakeSetup onclose={() => (wakeSetupOpen = false)} />{/if}
      {:else if active === "assistant"}
        {@render head(m.settings_assistant(), m.settings_assistant_desc(), chat.current?.label ?? "", assistantTone)}
        <AssistantSettings />
        <h2 class="label ghead">{m.assistant_changes()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.assistant_ask_first()}
              <span class="hint">{m.assistant_ask_first_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={chat.askFirst} onchange={(e) => chat.setAskFirst((e.target as HTMLInputElement).checked)} />
          </label>
        </div>
        <h2 class="label ghead">{m.assistant_folders()}</h2>
        <div class="rows">
          <div class="opt">
            <span>
              {m.assistant_folders_add()}
              <span class="hint">{m.assistant_folders_hint()}</span>
            </span>
            <button class="btn sm" onclick={pickAssistantFolder}>{m.assistant_folders_add()}</button>
          </div>
          {#if assistantFolders.length}
            {#each assistantFolders as dir (dir)}
              <div class="opt">
                <span class="mono path-cell">{dir}</span>
                <button class="btn sm ghost" onclick={() => dropAssistantFolder(dir)}>{m.provider_remove()}</button>
              </div>
            {/each}
          {:else}
            <div class="opt">
              <span class="hint">{m.assistant_folders_empty()}</span>
            </div>
          {/if}
          {#if assistantFolderError}
            <div class="opt err mono">{assistantFolderError}</div>
          {/if}
        </div>
        <p class="note">{m.provider_intro_agents()}</p>
      {:else if active === "mcp"}
        {@render head(m.settings_mcp(), m.settings_mcp_desc(), mcpState, mcpTone)}
        <h2 class="label ghead">{m.settings_mcp_server()}</h2>
        <div class="rows">
          <label class="opt">
            <span>
              {m.settings_mcp_enable()}
              <span class="hint">{m.settings_mcp_enable_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={mcp.enabled} disabled={mcp.busy} onchange={(e) => mcp.setEnabled((e.target as HTMLInputElement).checked)} />
          </label>
          <label class="opt">
            <span>{m.settings_mcp_port()}</span>
            <input
              class="input num"
              type="number"
              min="1024"
              max="65535"
              value={mcp.port}
              disabled={mcp.busy}
              onchange={(e) => mcp.setPort(Number((e.target as HTMLInputElement).value))}
            />
          </label>
          <label class="opt">
            <span>
              {m.settings_mcp_confirm()}
              <span class="hint">{m.settings_mcp_confirm_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={mcp.confirm} onchange={(e) => mcp.setConfirm((e.target as HTMLInputElement).checked)} />
          </label>
          {#if mcp.status?.error}
            <div class="opt err mono">{mcp.status.error}</div>
          {/if}
        </div>
        {#if mcpUrl}
          <h2 class="label ghead">{m.settings_mcp_connect()}</h2>
          <div class="rows">
            <div class="opt col">
              <div class="row">
                <span class="dim">URL</span>
                <code class="mono selectable">{mcpUrl}</code>
                <button class="btn sm ghost" onclick={() => copy("url", mcpUrl)}>{copied === "url" ? m.common_copied() : m.common_copy()}</button>
              </div>
              <div class="row">
                <span class="dim">Token</span>
                <code class="mono selectable">{mcpToken}</code>
                <button class="btn sm ghost" onclick={() => copy("token", mcpToken)}>{copied === "token" ? m.common_copied() : m.common_copy()}</button>
              </div>
              <div class="row">
                <span class="dim">Claude Code</span>
                <code class="mono selectable">{claudeCmd}</code>
                <button class="btn sm ghost" onclick={() => copy("cmd", claudeCmd)}>{copied === "cmd" ? m.common_copied() : m.common_copy()}</button>
              </div>
              <div class="row">
                <span class="dim">JSON</span>
                <code class="mono selectable">{jsonCfg}</code>
                <button class="btn sm ghost" onclick={() => copy("json", jsonCfg)}>{copied === "json" ? m.common_copied() : m.common_copy()}</button>
              </div>
            </div>
          </div>
        {/if}
      {:else if active === "plugins"}
        {@render head(m.settings_plugins(), m.settings_plugins_desc())}
        {#if installed.length}
          <div class="rows">
            {#each installed as p (p.id)}
              {const data = $derived(plugins.on(p.id) ? plugins.data(p.id) : null)}
              <label class="opt">
                <span>
                  {p.name()}
                  <span class="hint">{p.description()}</span>
                  <span class="hint">{p.games.length > 1 ? m.plugin_meta_both({ author: p.author }) : m.plugin_meta_one({ author: p.author, game: p.games[0] === "poe1" ? "PoE1" : "PoE2" })}</span>
                  {#if data?.state === "downloading"}
                    <span class="hint num">{m.plugin_data_downloading({ done: (data.done / 1048576).toFixed(1), total: (data.total / 1048576).toFixed(1) })}</span>
                  {:else if data?.state === "failed"}
                    <span class="hint">{m.plugin_data_failed({ error: data.error ?? "" })}</span>
                  {/if}
                </span>
                <input
                  class="switch"
                  type="checkbox"
                  role="switch"
                  checked={plugins.on(p.id)}
                  onchange={(e) => void plugins.set(p.id, (e.target as HTMLInputElement).checked).catch((err) => (build.error = String(err)))}
                />
              </label>
            {/each}
          </div>
        {:else}
          <div class="rows"><div class="opt"><span class="hint">{m.settings_plugins_none()}</span></div></div>
        {/if}
      {:else if active === "experimental"}
        {@render head(m.settings_experimental(), m.settings_experimental_desc(), decideState, decideTone)}
        <div class={["rows master", { live: decider.enabled }]}>
          <label class="opt">
            <span>
              {m.experimental_enable()}
              <span class="hint">{m.experimental_enable_hint()}</span>
            </span>
            <input class="switch" type="checkbox" role="switch" checked={decider.enabled} onchange={(e) => decider.setEnabled((e.target as HTMLInputElement).checked)} />
          </label>
        </div>
        {#if decider.enabled && dm && decider.status}
          <h2 class="label ghead">{m.experimental_setup()}</h2>
          <div class="rows">
            <div class="opt">
              <span>
                {m.experimental_backend()}
                <span class="hint">{m.experimental_backend_hint()}</span>
              </span>
              <div class="seg" role="radiogroup" aria-label={m.experimental_backend()}>
                {#each decider.status.backends as b (b.id)}
                  <button role="radio" aria-checked={b.id === dm.id} class={{ on: b.id === dm.id }} disabled={decider.busy} onclick={() => decider.select(b.id)}>{b.label}</button>
                {/each}
              </div>
            </div>
            <div class="opt">
              <span>
                {m.experimental_key()}
                {#if dm.has_key}
                  <span class="hint mono">···{dm.hint}</span>
                {/if}
                {#if !dm.has_key && !dm.needs_key}
                  <span class="hint">{dm.id === "openai" ? m.experimental_openai_key_optional() : m.experimental_key_optional()}</span>
                {/if}
                {#if dm.keys_url}
                  <button class="link" onclick={() => openUrl(dm.keys_url!)}>{m.provider_get_key()}</button>
                {/if}
              </span>
              <div class="row">
                <input
                  class="input key"
                  type="password"
                  placeholder={dm.has_key ? m.provider_replace_key() : m.provider_paste_key()}
                  bind:value={keyDraft}
                  onkeydown={(e) => e.key === "Enter" && saveDecideKey()}
                />
                <button class="btn sm" disabled={decider.busy || !keyDraft.trim()} onclick={saveDecideKey}>{m.common_save()}</button>
                {#if dm.has_key}
                  <button class="btn sm ghost" disabled={decider.busy} onclick={() => decider.removeKey(dm.key_id)}>{m.provider_remove()}</button>
                {/if}
              </div>
            </div>
            {#if dm.needs_account}
              <div class="opt">
                <span>
                  {m.experimental_account()}
                  <span class="hint">{m.experimental_account_hint()}</span>
                </span>
                <div class="row">
                  <input
                    class="input mono addr"
                    bind:value={accountDraft}
                    aria-label={m.experimental_account()}
                    onkeydown={(e) => e.key === "Enter" && decider.configure(dm.id, baseDraft, modelDraft, accountDraft)}
                  />
                  <button class="btn sm" disabled={decider.busy || accountDraft.trim() === (dm.account ?? "")} onclick={() => decider.configure(dm.id, baseDraft, modelDraft, accountDraft)}>{m.common_save()}</button>
                </div>
              </div>
            {/if}
            <div class="opt">
              <span>
                {m.experimental_address()}
                {#if modelInfo}
                  <span class="hint">{m.experimental_model_info({ context: modelInfo.context_tokens.toLocaleString("en-US"), price: String(modelInfo.input_usd_per_million) })}</span>
                {:else}
                  <span class="hint">{dm.id === "openrouter" ? m.experimental_openrouter_models() : dm.id === "openai" ? m.experimental_openai_hint() : m.experimental_address_hint()}</span>
                {/if}
              </span>
              <div class="row">
                <input class="input mono addr" bind:value={baseDraft} placeholder={dm.default_base} aria-label={m.experimental_address()} />
                {#if dm.models.length}
                  <select class="select" value={dm.model} disabled={decider.busy} aria-label={m.experimental_model()} onchange={(e) => decider.configure(dm.id, baseDraft, (e.target as HTMLSelectElement).value, accountDraft)}>
                    {#each dm.models as info (info.id)}
                      <option value={info.id}>{info.label}</option>
                    {/each}
                  </select>
                {:else}
                  <input class="input mono model" bind:value={modelDraft} placeholder={dm.default_model} aria-label={m.experimental_model()} />
                {/if}
                <button class="btn sm ghost" disabled={decider.busy} onclick={() => decider.configure(dm.id, baseDraft, modelDraft, accountDraft)}>{m.common_save()}</button>
              </div>
            </div>
            <div class="opt">
              <span>
                {m.experimental_connection()}
                {#if decider.test}
                  <span class="hint mono" style:color={decider.test.ok ? "var(--ok)" : "var(--bad)"}>{decider.test.text}</span>
                {:else if !decider.ready}
                  <span class="hint warn">{dm.needs_account ? m.experimental_not_ready_account() : !dm.model ? m.experimental_not_ready_model() : m.experimental_not_ready()}</span>
                {/if}
              </span>
              <button class="btn sm ghost" disabled={decider.testing || decider.busy || !decider.ready} onclick={() => decider.runTest()}>
                {decider.testing ? m.experimental_testing() : m.experimental_test()}
              </button>
            </div>
            {#if decider.error}
              <div class="opt err mono">{decider.error}</div>
            {/if}
          </div>
          <h2 class="label ghead">{m.experimental_features()}</h2>
          <div class="rows">
            <label class="opt">
              <span>
                {m.experimental_routing()}
                <span class="hint">{m.experimental_routing_hint()}</span>
              </span>
              <input class="switch" type="checkbox" role="switch" checked={decider.routing} onchange={(e) => decider.setRouting((e.target as HTMLInputElement).checked)} />
            </label>
          </div>
          <p class="note">{m.experimental_privacy()}</p>
        {/if}
      {:else if active === "hotkeys"}
        {@render head(m.settings_hotkeys(), m.settings_hotkeys_desc())}
        <div class="ghead-row">
          <h2 class="label ghead">{m.settings_hotkeys_overlays()}</h2>
          {#if overlays.hotkeysChanged}
            <button type="button" class="btn sm ghost" onclick={() => overlays.resetHotkeys()}>{m.hotkey_reset_all()}</button>
          {/if}
        </div>
        <div class="rows">
          <div class="opt">
            <span>
              {m.settings_hk_click_through()}
              <span class="hint">{m.settings_hk_click_through_hint()}</span>
              {#if overlays.hotkeyErrors.clickThrough}
                <span class="hint warn">{overlays.hotkeyErrors.clickThrough}</span>
              {/if}
            </span>
            <HotkeyInput
              label={m.settings_hk_click_through()}
              value={overlays.hotkeys.clickThrough}
              defaultValue={DEFAULT_OVERLAY_HOTKEYS.clickThrough}
              onchange={(v) => overlays.setHotkey("clickThrough", v)}
            />
          </div>
          <div class="opt">
            <span>
              {m.settings_hk_gear()}
              <span class="hint">{m.settings_hk_gear_hint()}</span>
              {#if overlays.hotkeyErrors.toggleGear}
                <span class="hint warn">{overlays.hotkeyErrors.toggleGear}</span>
              {/if}
            </span>
            <HotkeyInput
              label={m.settings_hk_gear()}
              value={overlays.hotkeys.toggleGear}
              defaultValue={DEFAULT_OVERLAY_HOTKEYS.toggleGear}
              onchange={(v) => overlays.setHotkey("toggleGear", v)}
            />
          </div>
          <div class="opt">
            <span>
              {m.settings_hk_skills()}
              <span class="hint">{m.settings_hk_skills_hint()}</span>
              {#if overlays.hotkeyErrors.toggleSkills}
                <span class="hint warn">{overlays.hotkeyErrors.toggleSkills}</span>
              {/if}
            </span>
            <HotkeyInput
              label={m.settings_hk_skills()}
              value={overlays.hotkeys.toggleSkills}
              defaultValue={DEFAULT_OVERLAY_HOTKEYS.toggleSkills}
              onchange={(v) => overlays.setHotkey("toggleSkills", v)}
            />
          </div>
        </div>
        <p class="note">{m.settings_hk_record_hint()}</p>
        <div class="ghead-row">
          <h2 class="label ghead">{m.settings_hk_attributes()}</h2>
          {#if attrKeysChanged}
            <button type="button" class="btn sm ghost" onclick={() => ui.resetTreeAttrKeys()}>{m.hotkey_reset_all()}</button>
          {/if}
        </div>
        <div class="rows">
          {#each ATTRIBUTES as a (a)}
            <div class="opt">
              <span>{attrLabel[a]()}</span>
              <span class="hkpair">
                {#each SLOTS as slot (slot)}
                  {#if slot === 1}<span class="hksep">/</span>{/if}
                  <HotkeyInput
                    label={slot === 0 ? attrLabel[a]() : m.settings_hk_second_key({ name: attrLabel[a]() })}
                    value={ui.treeAttrKeys[a][slot]}
                    onchange={(v) => ui.setTreeAttrKey(a, slot, v)}
                    capture={captureTreeKey}
                    format={(v) => v.toUpperCase()}
                    compact
                  />
                {/each}
              </span>
            </div>
          {/each}
        </div>
        <p class="note">{m.settings_hk_attributes_hint()}</p>
        <div class="cols bcols">
          <div>
            <h2 class="label ghead">{m.settings_hk_group_general()}</h2>
            <div class="rows hkref">
              {#each generalShortcuts as item (item.label)}
                <div class="opt">
                  <span>{item.label}</span>
                  <span class="hkkeys">
                    {#each item.keys as k, i (k)}
                      {#if i > 0}<span class="hksep">/</span>{/if}
                      <Kbd keys={k} />
                    {/each}
                  </span>
                </div>
              {/each}
            </div>
          </div>
          <div>
            <h2 class="label ghead">{m.settings_hk_group_tree()}</h2>
            <div class="rows hkref">
              {#each treeShortcuts as item (item.label)}
                <div class="opt">
                  <span>{item.label}</span>
                  <span class="hkkeys">
                    {#each item.keys as k, i (k)}
                      {#if i > 0}<span class="hksep">/</span>{/if}
                      <Kbd keys={k} />
                    {/each}
                  </span>
                </div>
              {/each}
            </div>
            <h2 class="label ghead">{m.settings_hk_group_views()}</h2>
            <div class="rows hkref">
              {#each viewShortcuts as item (item.label)}
                <div class="opt">
                  <span>{item.label}</span>
                  <span class="hkkeys">
                    {#each item.keys as k, i (k)}
                      {#if i > 0}<span class="hksep">/</span>{/if}
                      <Kbd keys={k} />
                    {/each}
                  </span>
                </div>
              {/each}
            </div>
          </div>
        </div>
      {:else if active === "about"}
        {@render head(m.settings_about(), m.settings_about_desc(), version)}
        <h2 class="label ghead">{m.settings_updates()}</h2>
        <div class="rows">
          <div class="opt">
            <span>
              {m.settings_version()}
              <span class="hint">{m.settings_version_hint()}</span>
            </span>
            <div class="row">
              {#if appUpdate.phase === "available"}
                <span>{m.update_available()} <span class="num" style:color="var(--ok)">{appUpdate.version}</span> {m.update_available_suffix()}</span>
                {#if appUpdate.method === "self"}
                  <button class="btn sm" onclick={() => appUpdate.install()}>{m.update_install()}</button>
                {:else if appUpdate.method === "aur"}
                  <span class="dim">{m.update_aur_before()} <span class="mono">pob-redux-bin</span> {m.update_aur_after()}</span>
                {:else if appUpdate.method === "nix"}
                  <span class="dim">{m.update_nix()}</span>
                {:else}
                  <button class="btn sm" onclick={() => appUpdate.openReleases()} title={m.update_download_title()}>{m.update_download()}</button>
                {/if}
              {:else if appUpdate.phase === "downloading"}
                <span class="dim">
                  {m.update_downloading()} <span class="num">{appUpdate.version}</span>
                  {#if appUpdate.progress !== null}<span class="num">{appUpdate.progress}%</span>{/if}
                </span>
              {:else if appUpdate.phase === "ready"}
                <span style:color="var(--ok)">{m.settings_version_ready({ version: appUpdate.version ?? "" })}</span>
                <button class="btn sm" onclick={() => appUpdate.restart()}>{m.update_restart()}</button>
              {:else}
                {#if appUpdate.phase === "checking"}
                  <span class="dim">{m.settings_version_checking()}</span>
                {:else if appUpdate.phase === "error"}
                  <span style:color="var(--bad)" title={appUpdate.error}>{m.settings_version_failed()}</span>
                {:else if checked}
                  <span class="dim">{m.settings_version_current()}</span>
                {/if}
                <button
                  class="btn sm ghost"
                  onclick={async () => {
                    await appUpdate.check(true);
                    checked = true;
                  }}
                  disabled={appUpdate.phase === "checking"}
                >
                  {m.settings_check_updates()}
                </button>
              {/if}
            </div>
          </div>
        </div>
        <h2 class="label ghead">{m.settings_diagnostics()}</h2>
        <dl class="rows facts">
          <div class="opt">
            <dt>{m.settings_diag_engine()}</dt>
            <dd>{engineStateLabel(app.status?.state)}{#if app.status?.boot_ms != null}<span class="dim">{`, ${m.status_boot_ms({ ms: app.status.boot_ms })}`}</span>{/if}</dd>
          </div>
          {#if pool && pool.size > 0}
            <div class="opt" title={m.status_workers_title()}>
              <dt>{m.settings_diag_workers()}</dt>
              <dd class="num">{pool.ready}/{pool.size}</dd>
            </div>
          {/if}
          {#if app.paths?.sync}
            <div class="opt">
              <dt>{m.settings_diag_pob()}</dt>
              <dd><span class="num">{app.paths.sync.upstream_version}</span> <span class="mono dim selectable">{app.paths.sync.upstream_commit.slice(0, 8)}</span></dd>
            </div>
          {/if}
          {#if mcp.status?.running}
            <div class="opt">
              <dt>{m.settings_diag_mcp()}</dt>
              <dd class="mono selectable">127.0.0.1:{mcp.status.port}</dd>
            </div>
          {/if}
          {#if telemetry.lastMethod}
            <div class="opt">
              <dt>{m.settings_diag_last_call()}</dt>
              <dd><span class="mono">{telemetry.lastMethod}</span> <span class="num dim">{telemetry.lastMs.toFixed(1)} ms</span></dd>
            </div>
          {/if}
          {#if build.info}
            <div class="opt">
              <dt>{m.settings_diag_rev()}</dt>
              <dd class="num">{build.info.rev}</dd>
            </div>
          {/if}
        </dl>
        <div class="rows">
          <div class="opt">
            <span>
              {m.settings_report()}
              <span class="hint">{m.settings_report_hint()}</span>
            </span>
            <div class="row">
              {#if reportNote}<span class="dim">{reportNote}</span>{/if}
              <button class="btn sm ghost" onclick={() => revealLogs().catch((e) => (reportNote = String(e)))}>{m.settings_log_folder()}</button>
              <button class="btn sm ghost" onclick={saveReport}>{m.settings_save_report()}</button>
            </div>
          </div>
        </div>
        <p class="note foot">
          <span>{m.ggg_disclaimer()}</span>
          <button class="subtle-link" onclick={() => openUrl("https://ko-fi.com/ohitsjudd")}>{m.settings_support()}</button>
        </p>
      {/if}
    </div>
  </div>
</div>

<style>
  .settings {
    flex: 1;
    display: flex;
    min-height: 0;
  }
  /* Spare width splits between the nav's left and the body's right (1152px = .sinner's max plus padding), centring the pair. */
  .snav {
    flex: 1 0 210px;
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 2px;
    padding: 14px 10px 10px 14px;
    border-right: 1px solid var(--line-1);
    background-color: var(--bg-1);
    overflow-y: auto;
  }
  .snav > * {
    width: 186px;
    flex: none;
  }
  .ntitle {
    padding: 0 10px 8px;
  }
  .nsep {
    border: 0;
    border-top: 1px solid var(--line-0);
    margin: 6px 8px;
  }
  .nitem {
    position: relative;
    appearance: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-2);
    font-size: var(--fs-md);
    text-align: left;
    padding: 7px 10px;
  }
  .nitem:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .nitem.on {
    color: var(--fg-0);
    background: var(--bg-active);
    font-weight: 500;
  }
  .nitem.on::before {
    content: "";
    position: absolute;
    left: -10px;
    top: 50%;
    transform: translateY(-50%);
    width: 3px;
    height: 16px;
    border-radius: 999px;
    background: var(--focus);
  }
  .ndot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex: none;
  }
  .ndot.ok {
    background: var(--ok);
  }
  .ndot.warn {
    background: var(--warn);
  }
  .sbody {
    position: relative;
    flex: 1 1 1152px;
    min-width: 0;
    overflow-y: auto;
    background-color: var(--bg-0);
  }
  .sinner {
    max-width: 1080px;
    padding: 26px 36px 48px;
  }
  .phead {
    padding-bottom: 16px;
    margin-bottom: 20px;
    border-bottom: 1px solid var(--line-1);
  }
  .ptitle {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .phead h1 {
    margin: 0;
    font-size: var(--fs-xl);
    font-weight: 600;
    color: var(--fg-0);
  }
  .phead p {
    margin: 6px 0 0;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    max-width: 640px;
  }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 9px;
    border: 1px solid var(--line-1);
    border-radius: 999px;
    background: var(--bg-1);
    font-size: var(--fs-xs);
    color: var(--fg-1);
    white-space: nowrap;
  }
  .bdot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--fg-3);
  }
  .bdot.ok {
    background: var(--ok);
  }
  .bdot.warn {
    background: var(--warn);
  }
  .cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(380px, 100%), 1fr));
    gap: 0 20px;
    align-items: start;
  }
  .bcols {
    margin-top: 22px;
  }
  .cols > div > .ghead {
    margin-top: 0;
  }
  .ghead {
    margin: 22px 2px 8px;
  }
  .hkpair {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .ghead-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    margin: 0 2px 8px;
  }
  .ghead-row .ghead {
    margin: 0;
  }
  .note + .ghead-row {
    margin-top: 22px;
  }
  .hkref .opt {
    min-height: 36px;
    padding: 7px 14px;
  }
  .hkkeys {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    flex: none;
  }
  .hksep {
    color: var(--fg-3);
    font-size: var(--fs-2xs);
  }
  .phead + .ghead {
    margin-top: 0;
  }
  .rows {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
  }
  .rows.master {
    border-color: var(--line-2);
  }
  .rows.master .opt {
    padding: 14px 14px;
    font-size: var(--fs-md);
    color: var(--fg-0);
  }
  .rows.master.live {
    border-color: var(--fg-3);
  }
  .opt {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    align-items: center;
    gap: 8px 16px;
    min-height: 48px;
    padding: 11px 14px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .opt:last-child {
    border-bottom: 0;
  }
  .opt > span:first-child {
    flex: 1 1 240px;
    min-width: 0;
  }
  .facts {
    margin: 0 0 12px;
  }
  .facts .opt {
    min-height: 36px;
    padding: 8px 14px;
  }
  .facts dt {
    color: var(--fg-2);
  }
  .facts dd {
    margin: 0;
    color: var(--fg-0);
  }
  .note {
    margin: 10px 2px 0;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .foot {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    flex-wrap: wrap;
    gap: 8px 16px;
  }
  .subtle-link {
    background: none;
    border: 0;
    padding: 0;
    color: var(--fg-2);
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .subtle-link:hover {
    color: var(--fg-1);
    text-decoration: underline;
  }
  .ctrast {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .ctrast .range {
    width: 150px;
    height: 14px;
    accent-color: var(--fg-1);
  }
  .ctrast .range:disabled {
    opacity: var(--fade-off);
  }
  .ctval {
    min-width: 34px;
    text-align: right;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .themeopt {
    flex-direction: column;
    flex-wrap: nowrap;
    align-items: stretch;
    gap: 10px;
  }
  .themeopt > span:first-child {
    flex: none;
  }
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(150px, 1fr));
    gap: 8px;
  }
  .tcard {
    appearance: none;
    position: relative;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 10px 12px 11px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    color: var(--fg-0);
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .tcard:hover {
    background: var(--bg-2);
  }
  .tcard.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .chip {
    appearance: none;
    height: 26px;
    padding: 0 11px;
    border: 1px solid var(--line-1);
    border-radius: 13px;
    background: transparent;
    color: var(--fg-3);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .chip:hover:not(:disabled) {
    color: var(--fg-0);
    border-color: var(--line-2);
  }
  .chip.on {
    border-color: var(--fg-3);
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .chip:disabled {
    cursor: var(--cursor-arrow, default);
  }
  .chip:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: 1px;
  }
  .cursors {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(92px, 1fr));
    gap: 8px;
  }
  .ccard {
    appearance: none;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 10px 6px 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    color: var(--fg-1);
    font: inherit;
  }
  .ccard:hover {
    background: var(--bg-2);
    color: var(--fg-0);
  }
  .ccard.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
    color: var(--fg-0);
  }
  .ccard img,
  .ccard svg {
    width: 32px;
    height: 32px;
  }
  .cname {
    max-width: 100%;
    font-size: var(--fs-xs);
    line-height: 1.25;
    text-align: center;
  }
  .lighthalf {
    position: absolute;
    inset: 0;
    background: var(--bg-1);
    clip-path: polygon(100% 0, 100% 100%, 38% 100%);
  }
  .tname {
    position: relative;
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-sm);
    font-weight: 500;
  }
  .cursor {
    width: 7px;
    height: 13px;
    border-radius: 1px;
    background: var(--accent);
  }
  .sw {
    position: relative;
    display: flex;
    gap: 4px;
  }
  .sw i {
    width: 12px;
    height: 12px;
    border-radius: 2px;
    box-shadow: inset 0 0 0 1px color-mix(in oklab, var(--fg-0) 12%, transparent);
  }
  .seg {
    display: inline-flex;
    flex-wrap: wrap;
    max-width: 100%;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .seg button {
    padding: 3px 10px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--line-1);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button.on {
    color: var(--fg-0);
    background: var(--bg-3);
  }
  .input.chr {
    width: 40px;
    text-align: center;
  }
  .input.num {
    width: 70px;
    text-align: right;
  }
  .input.key,
  .input.addr {
    width: 180px;
  }
  .langpick {
    width: 220px;
  }
  .input.model {
    width: 110px;
  }
  .hint {
    display: block;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    max-width: 600px;
    margin-top: 2px;
  }
  .hint.warn {
    color: var(--warn);
  }
  .hint.bad {
    color: var(--bad);
  }
  .link {
    display: block;
    margin-top: 2px;
    background: none;
    border: 0;
    padding: 0;
    color: var(--focus);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .link:hover {
    text-decoration: underline;
  }
  .opt.err {
    color: var(--bad);
    font-size: var(--fs-xs);
    white-space: pre-wrap;
  }
  .opt.col {
    flex-direction: column;
    flex-wrap: nowrap;
    align-items: stretch;
    gap: 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .row > .dim {
    width: 84px;
    flex: none;
  }
  .voicepick {
    width: 170px;
  }
  .input.reftext {
    width: 260px;
  }
  .sq {
    display: inline-grid;
    place-items: center;
    width: 30px;
    padding: 0;
  }
  .ttsact {
    display: flex;
  }
  .row > code {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .path-cell {
    font-size: var(--fs-xs);
    word-break: break-all;
  }
</style>
