<script lang="ts">
  import DialogPortal from "$lib/components/DialogPortal.svelte";
  import { app } from "$lib/state/app.svelte";
  import { build } from "$lib/state/build.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { applySettings, groupsIn, type GroupId, type SettingsFile } from "$lib/settings-file";
  import { m } from "$lib/paraglide/messages";

  let { file, onclose }: { file: SettingsFile; onclose: () => void } = $props();

  const LABELS: Record<GroupId, () => { name: string; detail: string }> = {
    layouts: () => ({ name: m.settings_group_layouts(), detail: m.settings_group_layouts_detail() }),
    appearance: () => ({ name: m.settings_group_appearance(), detail: m.settings_group_appearance_detail() }),
    panels: () => ({ name: m.settings_group_panels(), detail: m.settings_group_panels_detail() }),
    build: () => ({ name: m.settings_group_build(), detail: m.settings_group_build_detail() }),
    hotkeys: () => ({ name: m.settings_group_hotkeys(), detail: m.settings_group_hotkeys_detail() }),
    regex: () => ({ name: m.settings_group_regex(), detail: m.settings_group_regex_detail() }),
  };

  const present = $derived(groupsIn(file));
  let skipped = $state<GroupId[]>([]);
  const chosen = $derived(present.filter((id) => !skipped.includes(id)));
  const font = $derived(file.groups.appearance?.customFont);
  const fontMissing = $derived(!!font && !(ui.font === "custom" && ui.fontName === font));
  const exported = $derived.by(() => {
    const at = file.exported ? new Date(file.exported) : null;
    return at && !Number.isNaN(at.getTime()) ? at.toLocaleDateString(undefined, { dateStyle: "medium" }) : null;
  });
  let busy = $state(false);
  let error = $state("");

  function toggle(id: GroupId, on: boolean) {
    skipped = on ? skipped.filter((s) => s !== id) : [...skipped, id];
  }

  async function run() {
    busy = true;
    error = "";
    try {
      const layouts = applySettings(file, chosen, localStorage);
      if (chosen.includes("layouts")) await layout.replaceFiles(layouts);
      await build.flushAutosave();
      app.reload(m.settings_imported());
    } catch (e) {
      error = String(e);
      busy = false;
    }
  }
</script>

<DialogPortal>
  <div class="overlay" role="presentation" onclick={() => !busy && onclose()}>
    <div
      class="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-import-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && !busy && onclose()}
    >
      <div class="mhead"><span class="label" id="settings-import-title">{m.settings_import_title()}</span></div>
      <div class="body">
        <p class="lead">
          {m.settings_import_body()}
          {#if exported}<span class="dim">{file.app ? m.settings_import_from_version({ date: exported, version: file.app }) : m.settings_import_from({ date: exported })}</span>{/if}
        </p>
        <div class="groups">
          {#each present as id (id)}
            {const label = $derived(LABELS[id]())}
            <label class="group">
              <input type="checkbox" checked={!skipped.includes(id)} disabled={busy} onchange={(e) => toggle(id, (e.target as HTMLInputElement).checked)} />
              <span>
                {label.name}
                <span class="detail">{label.detail}</span>
                {#if id === "appearance" && fontMissing && chosen.includes(id)}<span class="detail warn">{m.settings_import_font({ font: font ?? "" })}</span>{/if}
              </span>
            </label>
          {/each}
        </div>
        {#if error}<p class="err">{error}</p>{/if}
      </div>
      <div class="foot">
        <button class="btn sm ghost" disabled={busy} onclick={onclose}>{m.common_cancel()}</button>
        <button class="btn sm primary" disabled={busy || !chosen.length} onclick={run}>{m.settings_import_ok()}</button>
      </div>
    </div>
  </div>
</DialogPortal>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 130;
  }
  .modal {
    width: 460px;
    max-width: 92vw;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
  }
  .mhead {
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .body {
    padding: 12px;
    font-size: var(--fs-sm);
    color: var(--fg-1);
    line-height: 1.45;
  }
  .lead {
    margin: 0 0 10px;
  }
  .lead .dim {
    display: block;
    margin-top: 2px;
  }
  .groups {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .group {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line-0);
    cursor: pointer;
  }
  .group:last-child {
    border-bottom: 0;
  }
  .group input {
    margin-top: 3px;
  }
  .detail {
    display: block;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .detail.warn {
    color: var(--warn);
  }
  .err {
    margin: 10px 0 0;
    color: var(--bad);
    white-space: pre-wrap;
  }
  .foot {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 8px 12px 10px;
    border-top: 1px solid var(--line-0);
  }
</style>
