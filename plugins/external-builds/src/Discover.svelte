<script lang="ts">
  import { onMount } from "svelte";
  import { ClassIcon, currentGame, Icon, m, openUrl, pluginHost, sourceMessage } from "$lib/plugin-api";
  import { fromSite, manualBuild } from "./catalogue";
  import { cached, classify, mergeFeeds, names, searchWords, pageCards, save, ttl, updateFeed, type Card, type Entry, type Feed } from "./feeds";
  import Catalogue from "./Catalogue.svelte";

  let { source }: { source: string } = $props();
  const host = pluginHost("external-builds");
  // Mobalytics answers its index with a bot check; its guides stay available through links.
  const providers = $derived(currentGame.id === "poe2" ? ["poe2brain", "app2", "vault2"] : ["pohx", "app1", "vault1", "quantrik"]);
  const links = $derived(currentGame.id === "poe2" ? [
    { id: "archives", url: "https://pobarchives.com/" },
    { id: "infinity", url: "https://poe2.infinitybuilds.gg/en" },
    { id: "finder", url: "https://www.buildfinder.online/poe2/builds" },
    { id: "lootkeeper", url: "https://guides.lootkeeper.com/" },
    { id: "buildsnet", url: "https://www.poebuilds.net/" },
    { id: "maxroll", url: "https://maxroll.gg/poe2/build-guides" },
    { id: "mobalytics", url: "https://mobalytics.gg/poe-2/builds" },
    { id: "ninja", url: "https://poe.ninja/poe2/builds" },
  ] : [
    { id: "archives", url: "https://pobarchives.com/" },
    { id: "maxroll", url: "https://maxroll.gg/poe" },
    { id: "ninja", url: "https://poe.ninja/poe1/builds" },
  ]);
  let feeds = $state<Record<string, Feed>>({});
  let errors = $state<Record<string, string>>({});
  let loading = $state<Record<string, boolean>>({});
  let selected = $state<Card | null>(null);
  let provider = $state("");
  let query = $state("");
  let order = $state("");
  let manual = $state("");
  let invalid = $state("");
  const fields = ["className", "ascendancy", "patch", "league"] as const;
  let filters = $state({ className: "", ascendancy: "", patch: "", league: "" });
  const labels = $derived({ className: m.external_builds_class(), ascendancy: m.external_builds_ascendancy(), patch: m.external_builds_patch(), league: m.external_builds_league() });
  const classes = $derived(currentGame.classes);
  const all = $derived(mergeFeeds(feeds, providers));
  const pool = $derived((provider ? mergeFeeds(feeds, [provider]) : all).map(b => ({ ...b, ...classify(b, classes), patch: (b.patch || (b.provider === "quantrik" ? "3.19" : "")).replace(/^(\d+\.\d+)\.0$/, "$1") })));
  const shown = $derived.by(() => {
    const result = pool.filter(b => fields.every(k => !filters[k] || b[k] === filters[k]) &&
      searchWords([b.title, b.author, names[b.provider], b.skill, currentGame.gem(b.skill), currentGame.className(b.className), currentGame.className(b.ascendancy), ...fields.map(k => b[k])], query));
    if (order === "az") result.sort((a,b) => a.title.localeCompare(b.title));
    if (order === "changes") result.sort((a,b) => Number(!!b.change) - Number(!!a.change));
    return result;
  });
  let page = $state(0);
  const slice = $derived(pageCards(shown, page));
  function navigate(to: number) {
    page = to;
    selected = null;
  }
  const pending = $derived(Object.values(loading).some(Boolean));
  let live = true;
  async function refresh(id: string, force = false) {
    if (loading[id] || (!force && feeds[id] && Date.now() - feeds[id].fetched < ttl)) return;
    loading[id] = true;
    try {
      const result = await host.invoke<{ builds: Entry[]; snapshot?: boolean; unavailable?: string }>("catalogue", { source: id });
      if (!live) return;
      if (result.snapshot || !result.builds.length) throw new Error(result.unavailable || "source_unavailable");
      const feed = updateFeed(feeds[id], result.builds, Date.now());
      save(id, feed);
      feeds[id] = feed;
      errors[id] = "";
    } catch (e) { errors[id] = failure(e); }
    finally { loading[id] = false; }
  }
  onMount(() => {
    for (const id of providers) {
      const saved = cached(id);
      if (saved) feeds[id] = saved;
      void refresh(id);
    }
    const timer = setInterval(() => providers.forEach(id => void refresh(id)), ttl);
    return () => { live = false; clearInterval(timer); };
  });
  function reset(id = "") {
    provider = id; navigate(0); manual = invalid = query = "";
    for (const k of fields) filters[k] = "";
  }
  function fromLink() {
    invalid = "";
    for (const id of currentGame.id === "poe2" ? ["ninja", "maxroll", "mobalytics"] : []) {
      try { selected = { ...manualBuild(id, manual), provider: id }; return; }
      catch { /* Check the next supported URL format. */ }
    }
    try { selected = fromSite(manual); }
    catch { invalid = sourceMessage("source_invalid_url"); }
  }
  function failure(e: unknown) {
    if (String(e).includes("external_builds_unavailable")) return m.external_builds_index_unavailable();
    if (String(e).includes("external_builds_invalid_catalogue")) return m.external_builds_invalid_catalogue();
    return sourceMessage(e);
  }
  function title(b: Card) {
    if (b.guideOnly) return b.title;
    return b.title.replace(/ build guide$/i, "").replace(/\b[a-z]/g, c => c.toUpperCase());
  }
</script>

<div class="hub" data-source={source} class:inspecting={!!selected}>
  <aside>
    <h3>{m.external_builds_sources()}</h3>
    <button class:active={!provider} onclick={() => reset()}><Icon name="squares-four" size={16}/>{m.external_builds_all()}<b>{all.length}</b></button>
    {#each providers as id}
      <button class:active={provider === id} onclick={() => reset(id)} title={errors[id] || (feeds[id] ? new Date(feeds[id].fetched).toLocaleString() : "")}>
        <i class:offline={!!errors[id]} class:pending={loading[id]}></i>{names[id]}<b>{loading[id] ? "…" : feeds[id]?.items.length ?? "–"}</b>
      </button>
      {#if errors[id]}<small>{feeds[id] ? m.external_builds_cached() : m.external_builds_failed()}</small>{/if}
    {/each}
    <button class:active={provider === "ninja"} onclick={() => reset("ninja")}><Icon name="link" size={15}/>{m.external_builds_link()}</button>
    <small>pobb.in · pob.codes · Maxroll</small>
    {#if provider !== "ninja"}
      {#each fields as k}
        {@const options = [...new Set(pool.filter(b => k !== "ascendancy" || !filters.className || b.className === filters.className).map(b => b[k]).filter(Boolean))].sort()}
        {#if options.length}
          <label>{labels[k]}
            <select class="select" bind:value={filters[k]} onchange={() => { navigate(0); if (k === "className") filters.ascendancy = ""; }}>
              <option value="">—</option>
              {#each options as v}<option value={v}>{k === "className" || k === "ascendancy" ? currentGame.className(v) : v}</option>{/each}
            </select>
          </label>
        {/if}
      {/each}
      <button class="clear" onclick={() => reset()}>{m.external_builds_clear()}</button>
    {/if}
  </aside>
  <section>
    {#if provider !== "ninja"}
      <header>
        <div class="search"><Icon name="magnifying-glass" size={17}/><input type="search" placeholder={m.external_builds_filter()} aria-label={m.external_builds_filter()} bind:value={query} oninput={() => navigate(0)}/></div>
        <select class="select" bind:value={order} onchange={() => navigate(0)} aria-label={m.external_builds_default()}><option value="">{m.external_builds_default()}</option><option value="changes">{m.external_builds_changes()}</option><option value="az">A → Z</option></select>
        <button class="btn" disabled={pending} title={m.external_builds_refresh()} onclick={() => providers.forEach(id => void refresh(id, true))}><Icon name="arrows-clockwise" size={16}/></button>
      </header>
      <div class="line"><strong>{provider ? names[provider] : m.external_builds_discover()} · {shown.length}</strong>
        {#if slice.pages > 1}
          <div class="pages">
            <button class="btn sm" title={m.external_builds_prev()} aria-label={m.external_builds_prev()} disabled={!slice.page} onclick={() => navigate(slice.page - 1)}>‹</button>
            <span aria-live="polite">{slice.page + 1} / {slice.pages}</span>
            <button class="btn sm" title={m.external_builds_next()} aria-label={m.external_builds_next()} disabled={slice.page + 1 === slice.pages} onclick={() => navigate(slice.page + 1)}>›</button>
          </div>
        {/if}
        {#if pending}<span>{m.external_builds_loading()}</span>{/if}
        <button class="btn sm ghost" onclick={() => reset("ninja")}><Icon name="link" size={14}/>{m.external_builds_link()}</button>
      </div>
      <p class="hint">{m.external_builds_hint()}</p>
      {#if errors[provider]}<p role="status">{errors[provider]}</p>{/if}
      {#if provider === "quantrik"}<p>{m.external_builds_archive_hint()}</p>{/if}
      <div class="grid">
        {#each slice.items as b (b.buildUrl)}
          {@const guide = b.guideOnly}
          <button class="tile" class:chosen={selected?.buildUrl === b.buildUrl} class:guide aria-pressed={selected?.buildUrl === b.buildUrl} onclick={() => selected = b}>
            <span class="portrait">
              {#if b.className && currentGame.treeVersion}<ClassIcon game={currentGame.id} version={currentGame.treeVersion} className={b.className} ascendancy={b.ascendancy} size={48}/>
              {:else}<Icon name="sword" size={26}/>{/if}
            </span>
            <span class="copy"><small>{names[b.provider]} · {guide ? m.external_builds_guide() : "PoB"}{b.patch ? ` · ${b.patch}` : ""}</small>
              <strong title={b.title}>{title(b)}</strong>
              <span>{[currentGame.className(b.ascendancy || b.className), b.author.toLowerCase() !== names[b.provider].toLowerCase() ? b.author : "", b.league].filter(Boolean).join(" · ")}</span>
            </span>
            {#if b.change}<em>{b.change === "new" ? m.external_builds_new() : m.external_builds_updated()}</em>{/if}
          </button>
        {:else}<p>{pending ? m.external_builds_loading() : m.external_builds_no_results()}</p>{/each}
      </div>
    {:else}
      <div class="manual">
        <Icon name="link" size={32}/><h2>{m.external_builds_link()}</h2>
        <div class="links">{#each links as link}<button class="btn sm" onclick={() => openUrl(link.url)}>{names[link.id]} ↗</button>{/each}</div>
        <form onsubmit={e => { e.preventDefault(); fromLink(); }}>
          <input class="input" aria-label={m.external_builds_manual()} placeholder={m.external_builds_manual()} bind:value={manual} oninput={() => { selected = null; invalid = ""; }}/>
          <button class="btn primary" disabled={!manual.trim()}>{m.external_builds_select()}</button>
        </form>
        {#if invalid}<p role="alert">{invalid}</p>{/if}
        <p>{m.external_builds_any_site()}</p>
      </div>
    {/if}
  </section>
  {#if selected}
    {#key selected.buildUrl}<Catalogue entry={selected} close={() => selected = null}/>{/key}
  {/if}
</div>

<style>
  .hub { display:grid; grid-template-columns: 190px minmax(0,1fr); height:100%; min-height:0; color:var(--fg-1); background:var(--bg-0); font-size:var(--fs-sm); }
  .inspecting { grid-template-columns:190px minmax(0,1fr) clamp(340px,32cqw,490px); }
  aside,section { overflow:auto; padding:18px; min-width:0; }
  aside { padding:18px 12px; background:var(--bg-1); border-right:1px solid var(--line-1); }
  h3,label { display:block; font-size:var(--fs-xs); font-weight:600; color:var(--fg-2); margin:0 7px 12px; }
  aside button,.search,header,.line,form { display:flex; align-items:center; gap:9px; }
  aside button { appearance:none; width:100%; padding:9px 8px; border:1px solid transparent; border-radius:var(--r-1); background:transparent; color:var(--fg-1); font-size:var(--fs-sm); text-align:left; }
  aside button:hover,.tile:hover { background-color:var(--bg-hover); }
  aside button.active { color:var(--fg-0); background:var(--bg-active); border-color:color-mix(in oklab,var(--focus) 45%,var(--line-2)); }
  aside small { display:block; margin:0 0 6px 23px; color:var(--fg-2); }
  b { margin-left:auto; font-variant-numeric:tabular-nums; }
  i { width:7px; height:7px; border-radius:50%; margin:0 4px; background:var(--ok); }
  .offline { background:var(--bad); } .pending { background:var(--accent); }
  label { margin-top:20px; } label select { margin-top:6px; width:100%; }
  .clear { color:var(--fg-2); justify-content:center; }
  header,form { flex-wrap:wrap; }
  .search,.manual input { flex:1; min-width:130px; }
  .search { padding:0 10px; border:1px solid var(--line-1); background:var(--bg-1); border-radius:var(--r-1); }
  .search:focus-within { border-color:var(--accent); }
  .search input { width:100%; min-width:0; height:34px; background:none; border:none; outline:none; color:var(--fg-0); }
  .line { min-height:46px; flex-wrap:wrap; } .line button { margin-left:auto; }
  .pages { display:flex; gap:9px; align-items:center; font-variant-numeric:tabular-nums; }
  .pages button { font-size:18px; min-width:30px; }
  .hint { margin:0 0 12px; }
  .links { display:flex; gap:8px; flex-wrap:wrap; margin:18px 0; }
  .grid { display:grid; gap:10px; grid-template-columns:repeat(auto-fill,minmax(min(100%,262px),1fr)); }
  .grid:has(.tile:nth-child(2):last-child) { grid-template-columns:repeat(auto-fit,minmax(min(100%,290px),1fr)); max-width:920px; }
  .grid:has(.tile:nth-child(2):last-child) .tile { min-height:148px; padding:22px; border-top:2px solid var(--tone); }
  .grid:has(.tile:nth-child(2):last-child) strong { font-size:18px; }
  .tile { --tone:var(--ok); appearance:none; display:flex; align-items:center; position:relative; gap:13px; padding:16px 12px; min-height:112px; color:inherit; text-align:left; border:1px solid var(--line-1); border-radius:8px; background:linear-gradient(115deg,color-mix(in srgb,var(--tone) 10%,transparent),transparent 65%),var(--bg-1); }
  .guide { --tone:var(--accent); }
  .tile:hover,.chosen { border-color:var(--accent); } .chosen { box-shadow:inset 3px 0 var(--accent); }
  .portrait { flex:none; display:grid; place-items:center; width:50px; height:50px; border-radius:50%; background:var(--bg-0); color:var(--tone); border:1px solid var(--tone); }
  .copy { display:grid; gap:6px; overflow-wrap:anywhere; }
  .copy small { font-size:var(--fs-xs); color:var(--tone); font-weight:600; }
  strong { font-size:var(--fs-md,14px); color:var(--fg-0); line-height:1.3; }
  .copy span,p { color:var(--fg-2); line-height:1.5; }
  em { position:absolute; right:6px; top:2px; font-size:10px; color:var(--ok); }
  .manual { max-width:560px; margin:6vh auto; background:var(--bg-1); border:1px solid var(--line-1); border-radius:10px; padding:26px; }
  .manual p { margin:14px 0; }
  @container (max-width:880px) { .inspecting { grid-template-columns:1fr; } .inspecting aside,.inspecting section { display:none; } }
  @container (max-width:550px) { .hub { display:block; } aside { display:flex; flex-wrap:wrap; padding:6px; } aside button { width:auto; } label { margin:6px; } section { padding:10px; } }
</style>
