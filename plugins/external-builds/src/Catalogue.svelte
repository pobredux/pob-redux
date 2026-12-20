<script lang="ts">
  import { onMount } from "svelte";
  import { currentGame, externalBuild, Icon, m, openUrl, pluginHost, skillArtUrls, sourceMessage, type SourcePreview } from "$lib/plugin-api";
  import { names, type Card } from "./feeds";

  let { entry, close }: { entry: Card; close: () => void } = $props();
  let preview = $state<SourcePreview | null>(null);
  let variants = $state<{ id: string; name: string }[]>([]);
  let variant = $state("");
  let code = $state("");
  let busy = $state(false);
  let error = $state("");
  let art = $state<Record<string, string>>({});
  const manual = $derived(entry.guideOnly || entry.provider === "ninja" || entry.provider === "browser");
  const resolveGuide = $derived(entry.provider === "app1" || entry.provider === "app2");
  const stats = $derived([[m.external_builds_level(), preview?.character?.level], [m.external_builds_class(), preview?.character?.className], [m.external_builds_ascendancy(), preview?.character?.ascendClassName]]
    .filter(([, value]) => value != null && String(value).trim() !== "" && String(value) !== "None"));
  const trees = $derived([...new Set((preview?.trees ?? []).map(t => [t.version.replaceAll("_", "."), ...t.keystones.map(currentGame.passive)].filter(Boolean).join(" · ")))]);
  async function read() {
    if (busy || (manual && !resolveGuide && !code.trim())) return;
    busy = true; error = ""; preview = null; art = {};
    try {
      const host = pluginHost("external-builds");
      const input = code.trim() ? { code }
        : resolveGuide ? { share: await host.invoke<string>("guide_export", { url: entry.buildUrl }) }
        : entry.provider === "poe2brain" ? { code: await host.invoke<string>("export", { url: entry.buildUrl }) }
        : { variant: variant || undefined };
      const result = await externalBuild.preview(entry, input);
      if (result.variants) variants = result.variants;
      preview = result;
      if (result.skills?.length) art = await skillArtUrls(currentGame.id, result.skills).catch(() => ({}));
    } catch (e) { error = resolveGuide && String(e).includes("source_no_export") ? m.external_builds_no_single() : sourceMessage(e); }
    finally { busy = false; }
  }
  async function importBuild() {
    if (!preview?.payload || busy) return;
    busy = true; error = "";
    try { await externalBuild.import(entry, preview); }
    catch (e) { error = sourceMessage(e); }
    finally { busy = false; }
  }
  onMount(() => { if (!manual) void read(); });
</script>

<article>
  <header><b>{names[entry.provider] ?? m.external_builds_link()}</b><button class="btn sm ghost" onclick={close}>{m.external_builds_close()} ×</button></header>
  <h2>{entry.title}</h2>
  {#if entry.author !== entry.title}<span>{entry.author}</span>{/if}
  {#if manual && !preview}<p>{entry.provider === "ninja" ? m.external_builds_ninja_hint() : m.external_builds_guide_help()}</p>{/if}
  <div class="actions">
    <button class="btn sm" onclick={() => openUrl(entry.url)}>{m.external_builds_original()} <Icon name="arrow-square-out" size={14}/></button>
    {#if entry.url !== entry.buildUrl}<button class="btn sm" onclick={() => openUrl(entry.buildUrl)}>{m.external_builds_export_page()}</button>{/if}
  </div>
  {#if variants.length}
    <select class="select" aria-label={m.external_builds_variant()} disabled={busy} value={variant} onchange={e => { variant = e.currentTarget.value; preview = null; if (variant) void read(); }}>
      <option value="">{m.external_builds_choose_variant()}</option>
      {#each variants as v (v.id)}<option value={v.id}>{v.name.startsWith("Variant ") ? `${m.external_builds_variant()} ${v.name.slice(8)}` : v.name}</option>{/each}
    </select>
  {/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if busy}<p role="status">{m.external_builds_loading()}</p>{/if}
  {#if preview?.payload}
    <div class="stats">
      {#each stats as [label, value]}{#if value != null}<div><small>{label}</small><strong>{currentGame.className(String(value))}</strong></div>{/if}{/each}
    </div>
    {#if preview.kind === "planner_export"}<p>{m.external_builds_planner_summary({ passives: preview.passive_count ?? 0, skills: preview.skill_count ?? 0 })}</p>{/if}
    {#if trees.length}
      <h3>{m.external_builds_tree()} · {trees.length}</h3>
      <div class="skills">{#each trees as summary}<span>{summary}</span>{/each}</div>
    {/if}
    {#if preview.skills?.length}
      <h3>{m.external_builds_skills()} · {preview.skills.length}</h3>
      <div class="skills">{#each preview.skills as skill}
        <span>{#if art[skill]}<img src={art[skill]} alt="" width="20" height="20"/>{/if}{currentGame.gem(skill)}</span>
      {/each}</div>
    {/if}
    <p>{m.external_builds_source_values()}</p>
  {/if}
  <details open={manual}>
    <summary>{m.external_builds_browser_code()}</summary>
    <textarea class="textarea" rows="3" bind:value={code} oninput={() => { preview = null; error = ""; }} disabled={busy} aria-label={m.external_builds_browser_code()} placeholder={m.external_builds_browser_hint()}></textarea>
  </details>
  <footer>
    {#if preview?.payload}<button class="btn primary" title={m.external_builds_import_hint()} disabled={busy} onclick={importBuild}>{m.external_builds_import()}</button>
    {:else}<button class="btn primary" disabled={busy || (manual && !resolveGuide && !code.trim())} onclick={read}>{resolveGuide && !code.trim() ? m.external_builds_find_pob() : m.external_builds_preview()}</button>{/if}
  </footer>
</article>

<style>
  article { background:var(--bg-1); border-left:1px solid var(--line-1); padding:16px 18px 0; min-width:0; overflow:auto; overflow-wrap:anywhere; }
  header,.actions,.skills,.stats { display:flex; align-items:center; flex-wrap:wrap; gap:7px; }
  header { justify-content:space-between; color:var(--accent); }
  h2 { font-size:19px; margin:16px 0 4px; color:var(--fg-0); line-height:1.25; }
  h3 { font-size:var(--fs-sm); color:var(--fg-0); margin:20px 0 9px; }
  .actions,details,p { margin:14px 0; line-height:1.5; }
  p,small { color:var(--fg-2); }
  .stats div { display:grid; gap:5px; background:var(--bg-0); padding:11px; flex:1; border-radius:6px; }
  strong { font-size:15px; color:var(--fg-0); }
  .skills span { display:flex; align-items:center; gap:5px; background:var(--bg-2); border:1px solid var(--line-0); padding:3px 6px; border-radius:5px; min-height:22px; }
  footer { position:sticky; bottom:0; background:var(--bg-1); padding:12px 0; border-top:1px solid var(--line-1); }
  footer button,select,textarea { width:100%; margin-top:6px; }
  summary { cursor:pointer; }
</style>
