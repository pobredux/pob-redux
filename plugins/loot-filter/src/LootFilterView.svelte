<script lang="ts">
  import { onMount, tick } from "svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { assistant, currentGame, Icon, MoreMenu, m, openBuild, openUrl, pluginHost } from "$lib/plugin-api";
  import FilterLook from "./FilterLook.svelte";
  import FilterPreview from "./FilterPreview.svelte";
  import FilterPopover from "./FilterPopover.svelte";
  import FilterRuleEditor from "./FilterRuleEditor.svelte";
  import {
    changedTierKeys, filterSections, previewStyle, previewText, rulePreview, searchTiers,
    tagLabel, tierFamilies, tierKey, tierRowLabel,
    type FilterState, type Fit, type Look, type Rule, type Settings, type Tier,
  } from "./loot-filter";

  const host = pluginHost("loot-filter");

  let data = $state<FilterState | null>(null);
  let busy = $state(false);
  let error = $state("");
  let status = $state("");
  let chosenClass = $state("");
  let fileName = $state("PoB Redux.filter");
  let sectionId = $state("currency");
  let selectedKey = $state("");
  let onlyChanged = $state(false);
  let query = $state("");
  let highlightedItem = $state("");
  let inspectorWidth = $state(320);
  let workspaceHeight = $state(0);
  let editingName = $state<string | null>(null);
  let draft = $state<Rule | null>(null);
  let list = $state<HTMLDivElement>();
  let inspector = $state<HTMLElement>();
  let request = 0;
  let flashTimer: ReturnType<typeof setTimeout> | undefined;
  let lookTimer: ReturnType<typeof setTimeout> | undefined;
  let lookWork: Promise<void> | null = null;
  let pendingLooks: Record<string, Look & { show?: boolean }> = {};

  const buildOpen = $derived(openBuild.loaded && !openBuild.blank);
  const levels = $derived([
    m.loot_filter_soft(), m.loot_filter_regular(), m.loot_filter_semi(), m.loot_filter_strict(), m.loot_filter_very(), m.loot_filter_uber(), m.loot_filter_uber_plus(),
  ]);
  const shortLevels = $derived([
    m.loot_filter_level_short_soft(), m.loot_filter_level_short_regular(), m.loot_filter_level_short_semi(), m.loot_filter_level_short_strict(),
    m.loot_filter_level_short_very(), m.loot_filter_level_short_uber(), m.loot_filter_level_short_plus(),
  ]);
  const styles = $derived([
    ["default", m.loot_filter_default()], ["darkmode", m.loot_filter_darkmode()], ["vaal", "Vaal"],
    ["aura", "Aura"], ["cobalt", "Cobalt"], ["mythic", "Mythic"], ["zen", "Zen"], ["nebula", "Nebula"], ["sunprism", "Sunprism"],
  ]);
  const sections = $derived(filterSections(data?.groups ?? []));
  const changed = $derived(data ? changedTierKeys(data) : new Set<string>());
  const navigation = $derived([
    ...sections.slice(0, -1).map((section) => ({
      ...section,
      count: section.tiers.length,
      changes: section.tiers.filter((tier) => changed.has(tierKey(tier))).length,
    })),
    { id: "rules", label: m.loot_filter_rules(), count: data?.settings.rules.length ?? 0, changes: data?.settings.rules.length ?? 0 },
    { ...sections[sections.length - 1], count: sections.at(-1)?.tiers.length ?? 0,
      changes: sections.at(-1)?.tiers.filter((tier) => changed.has(tierKey(tier))).length ?? 0 },
  ]);
  const active = $derived(navigation.find((section) => section.id === sectionId) ?? navigation[0]);
  const families = $derived(tierFamilies(
    (sections.find((section) => section.id === sectionId)?.tiers ?? [])
      .filter((tier) => !onlyChanged || changed.has(tierKey(tier))),
  ));
  const visibleTiers = $derived(families.flatMap((family) => family.tiers));
  const selected = $derived(data?.groups.find((tier) => tierKey(tier) === selectedKey));
  const results = $derived(searchTiers(data?.groups ?? [], query));
  const fit = $derived.by(() => {
    if (!data) return null;
    const saved = data.settings.build_fit;
    if (!saved.enabled && !saved.weapons.length && !saved.armours.length) return data.detected.build_fit;
    return saved;
  });
  const fitSummary = $derived([
    chosenClass || m.loot_filter_choose_class(),
    fit?.weapons.map(tagLabel).join(", "), fit?.armours.map(tagLabel).join(", "),
  ].filter(Boolean).join(" · "));

  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem("pob-redux:loot-filter-view") ?? "{}");
      if (navigation.some((section) => section.id === saved.section)) sectionId = saved.section;
      selectedKey = typeof saved.tier === "string" ? saved.tier : "";
      inspectorWidth = Math.max(280, Math.min(420, Number(saved.width) || 320));
    } catch {}
    const off = host.listen("changed", () => {
      if (!lookTimer && !lookWork) void refresh();
    });
    return () => {
      request++;
      clearTimeout(flashTimer);
      void flushLooks(false).catch((cause) => error = String(cause));
      void off.then((stop) => stop());
    };
  });

  $effect(() => {
    openBuild.rev;
    buildOpen;
    if (currentGame.id === "poe2") void refresh();
  });

  function remember() {
    localStorage.setItem("pob-redux:loot-filter-view", JSON.stringify({ section: sectionId, tier: selectedKey, width: inspectorWidth }));
  }

  function chooseSection(id: string) {
    sectionId = id;
    selectedKey = "";
    draft = null;
    remember();
    if (list) list.scrollTop = 0;
  }

  function selectTier(tier: Tier) {
    selectedKey = tierKey(tier);
    draft = null;
    remember();
    if (inspector) inspector.scrollTop = 0;
  }

  async function jump(tier: Tier, item: string) {
    chooseSection(tier.section);
    onlyChanged = false;
    query = "";
    selectTier(tier);
    highlightedItem = item;
    clearTimeout(flashTimer);
    flashTimer = setTimeout(() => highlightedItem = "", 1500);
    await tick();
    list?.querySelector<HTMLElement>(".selected .select-tier")?.focus();
    inspector?.querySelector(".flash")?.scrollIntoView({ block: "nearest" });
  }

  function listKeys(event: KeyboardEvent) {
    if (event.target instanceof HTMLInputElement || busy) return;
    const index = visibleTiers.findIndex((tier) => tierKey(tier) === selectedKey);
    if (event.key === " " && index >= 0) {
      event.preventDefault();
      tierLook(visibleTiers[index], { show: !visibleTiers[index].shown });
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = Math.max(0, Math.min(visibleTiers.length - 1, index + (event.key === "ArrowDown" ? 1 : -1)));
      if (!visibleTiers[next]) return;
      selectTier(visibleTiers[next]);
      void tick().then(() => list?.querySelector<HTMLElement>(".selected .select-tier")?.focus());
    }
  }

  function resize(event: PointerEvent) {
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const start = event.clientX;
    const width = inspectorWidth;
    handle.onpointermove = (move) => inspectorWidth = Math.max(280, Math.min(420, width + start - move.clientX));
    handle.onpointerup = () => {
      handle.onpointermove = null;
      remember();
    };
  }

  function resizeKey(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    inspectorWidth = Math.max(280, Math.min(420, inspectorWidth + (event.key === "ArrowLeft" ? 10 : -10)));
    remember();
  }

  async function refresh() {
    const id = ++request;
    try {
      const next = await host.invoke<FilterState>("loot_filter_get", { buildLoaded: buildOpen });
      if (id !== request) return;
      if (!data || fileName === data.settings.file_name) fileName = next.settings.file_name;
      data = next;
      if (!chosenClass) chosenClass = next.detected.class ?? "";
      error = "";
    } catch (cause) {
      if (id === request) error = String(cause);
    }
  }

  async function update(patch: Record<string, unknown>) {
    busy = true;
    error = "";
    try {
      await flushLooks();
      await host.invoke<Settings>("loot_filter_set", { patch });
      await refresh();
    } catch (cause) {
      error = String(cause);
    } finally {
      busy = false;
    }
  }

  function tierLook(tier: Tier, patch: Look & { show?: boolean }) {
    if (!data) return;
    request++;
    const key = tierKey(tier);
    pendingLooks[key] = { ...pendingLooks[key], ...patch };
    data.settings.tiers[key] = { ...data.settings.tiers[key], ...patch };
    const base = data.previews.find((original) => tierKey(original) === key)?.look ?? {};
    for (const [field, value] of Object.entries(patch)) {
      if (field === "show") tier.shown = Boolean(value);
      else Object.assign(tier.look, { [field]: value ?? base[field as keyof Look] });
    }
    if (!lookTimer) {
      lookTimer = setTimeout(() => void flushLooks().catch((cause) => error = String(cause)), 33);
    }
  }

  async function flushLooks(reload = true): Promise<void> {
    clearTimeout(lookTimer);
    lookTimer = undefined;
    if (lookWork) await lookWork;
    if (!Object.keys(pendingLooks).length) return;
    lookWork = (async () => {
      try {
        while (Object.keys(pendingLooks).length) {
          const tiers = pendingLooks;
          pendingLooks = {};
          await host.invoke("loot_filter_set", { patch: { tiers } });
        }
        if (reload) await refresh();
      } catch (cause) {
        error = String(cause);
        throw cause;
      }
    })();
    try {
      await lookWork;
    } finally {
      lookWork = null;
    }
  }

  function resetTier(tier: Tier) {
    void update({ tiers: { [tierKey(tier)]: null } });
  }

  function enableFit(enabled: boolean) {
    if (!fit) return;
    void update({ build_fit: { ...fit, enabled } });
  }

  function useBuildTypes() {
    if (!data) return;
    void update({ build_fit: { ...data.detected.build_fit, enabled: data.settings.build_fit.enabled } });
  }

  async function fitClass(value: string) {
    chosenClass = value;
    try {
      const fit = await host.invoke<Fit>("loot_filter_class", { class: value });
      await update({ build_fit: { ...fit, enabled: data?.settings.build_fit.enabled ?? false } });
    } catch (e) {
      error = String(e);
    }
  }

  function toggleFit(kind: "weapons" | "armours", id: string) {
    if (!data || !fit) return;
    const values = fit[kind];
    const selected = values.includes(id) ? values.filter((value) => value !== id) : [...values, id];
    void update({ build_fit: { ...fit, enabled: data.settings.build_fit.enabled, [kind]: selected } });
  }

  async function chooseFolder() {
    try {
      const folder = await open({ directory: true, multiple: false, title: m.loot_filter_choose_folder() });
      if (typeof folder === "string") await update({ folder });
    } catch (e) {
      error = String(e);
    }
  }

  async function write(as: boolean) {
    if (!data) return;
    busy = true;
    status = "";
    error = "";
    try {
      await flushLooks();
      await host.invoke("loot_filter_set", { patch: { file_name: fileName } });
      if (!as && !data.folders.length) {
        const folder = await open({ directory: true, multiple: false, title: m.loot_filter_choose_folder() });
        if (typeof folder !== "string") return;
        await host.invoke("loot_filter_set", { patch: { folder } });
      }
      let path: string | null = null;
      if (as) {
        path = await save({ defaultPath: fileName, filters: [{ name: m.loot_filter_view(), extensions: ["filter"] }] });
        if (!path) return;
      }
      const result = await host.invoke<string>("loot_filter_save", { path });
      status = m.loot_filter_saved({ path: result });
      await refresh();
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  function editRule(rule?: Rule) {
    selectedKey = "";
    editingName = rule?.name ?? null;
    draft = rule ? structuredClone($state.snapshot(rule)) : {
      name: "",
      action: "highlight",
      base_types: [],
      classes: [],
      rarity: null,
      min_item_level: null,
      look: {},
    };
    if (inspector) inspector.scrollTop = 0;
  }

  async function applyRule() {
    if (!draft || !data) return;
    const rule = $state.snapshot(draft);
    const rules = editingName
      ? data.settings.rules.map((saved) => saved.name === editingName ? rule : saved)
      : { add: [rule] };
    await update({ rules });
    if (!error) editRule(rule);
  }

  async function removeRule() {
    if (!editingName) return;
    await update({ rules: { remove: [editingName] } });
    if (!error) draft = null;
  }

  function actionLabel(action: Rule["action"]) {
    if (action === "hide") return m.loot_filter_hide();
    return action === "show" ? m.loot_filter_show() : m.loot_filter_highlight();
  }

  function ask() {
    assistant.start(m.loot_filter_starter());
  }

  function follow(event: MouseEvent) {
    event.preventDefault();
    const url = (event.currentTarget as HTMLAnchorElement).href;
    void openUrl(url).catch((cause) => error = String(cause));
  }
</script>

<div
  class="loot"
  style:--inspector-width={`${inspectorWidth}px`}
  style:--workspace-height={`${workspaceHeight}px`}
>
  {#if error}
    <div class="error" role="alert">
      <span>{error}</span>
      <button class="btn sm" onclick={refresh}>{m.loot_filter_retry()}</button>
    </div>
  {/if}
  {#if data && currentGame.id === "poe2"}
    <div class="toolbar">
      <div class="segments" role="group" aria-label={m.loot_filter_strictness()}>
        {#each shortLevels as label, strictness}
          <button
            class="btn sm"
            class:active={data.settings.strictness === strictness}
            aria-pressed={data.settings.strictness === strictness}
            title={`${levels[strictness]} · ${m.loot_filter_strictness_hint()}`}
            disabled={busy}
            onclick={() => update({ strictness })}
          >
            {label}
          </button>
        {/each}
      </div>
      <select
        class="select style-select"
        aria-label={m.loot_filter_look()}
        value={data.settings.style}
        disabled={busy}
        onchange={(event) => update({ style: event.currentTarget.value })}
      >
        {#each styles as [id, label]}
          <option value={id}>{label}</option>
        {/each}
      </select>
      <label class="fit-toggle" title={m.loot_filter_fit_hint()}>
        <input
          class="switch"
          type="checkbox"
          role="switch"
          checked={data.settings.build_fit.enabled}
          disabled={busy}
          onchange={(event) => enableFit(event.currentTarget.checked)}
        />
        {m.loot_filter_fit()}
      </label>
      <FilterPopover label={fitSummary} title={`${m.loot_filter_fit_options()} · ${fitSummary}`}>
        <fieldset class="fit-editor" disabled={busy}>
          <p class="hint">{m.loot_filter_fit_hint()}</p>
          <label class="opt">
            {m.loot_filter_choose_class()}
            <select class="select" value={chosenClass} onchange={(event) => fitClass(event.currentTarget.value)}>
              <option value="" disabled>{m.loot_filter_choose_class()}</option>
              {#each data.detected.classes as cls}
                <option>{cls}</option>
              {/each}
            </select>
          </label>
          {#if data.detected.class}
            <button class="btn sm ghost" onclick={useBuildTypes}>{m.loot_filter_detect_again()}</button>
          {/if}
          {#each ["weapons", "armours"] as kind}
            {@const key = kind as "weapons" | "armours"}
            <h3>{key === "weapons" ? m.loot_filter_weapons() : m.loot_filter_armours()}</h3>
            <div class="chips">
              {#each data.detected[key] as id}
                <button
                  class="btn sm"
                  class:active={fit?.[key].includes(id)}
                  aria-pressed={fit?.[key].includes(id) ?? false}
                  onclick={() => toggleFit(key, id)}
                >
                  {tagLabel(id)}
                </button>
              {/each}
            </div>
          {/each}
        </fieldset>
      </FilterPopover>
      <div class="save-actions">
        <button class="btn sm" disabled={busy} onclick={() => write(false)}>{m.loot_filter_save_game()}</button>
        <MoreMenu
          label={m.loot_filter_save_options()}
          align="end"
          disabled={busy}
          items={[
            { label: m.loot_filter_save_as(), onclick: () => void write(true) },
            { label: m.loot_filter_choose_folder(), onclick: () => void chooseFolder() },
          ]}
        />
        <FilterPopover label={m.loot_filter_file_name()} title={fileName}>
          <div class="save-settings">
            <label>
              {m.loot_filter_file_name()}
              <input class="input" bind:value={fileName} disabled={busy} />
            </label>
            {#if data.folders.length > 1}
              <label>
                {m.loot_filter_folder()}
                <select
                  class="select"
                  value={data.settings.folder ?? data.folders[0]}
                  disabled={busy}
                  onchange={(event) => update({ folder: event.currentTarget.value })}
                >
                  {#each data.folders as folder}
                    <option>{folder}</option>
                  {/each}
                </select>
              </label>
            {:else}
              <p class="hint">{data.folders[0] ?? m.loot_filter_no_folder()}</p>
            {/if}
            <p class="hint">{m.loot_filter_game_steps()}</p>
          </div>
        </FilterPopover>
      </div>
      <span class="status hint" role="status" title={status || data.settings.folder || data.folders[0]}>
        {status || data.settings.folder || data.folders[0] || m.loot_filter_no_folder()}
      </span>
    </div>
    <div class="workspace" bind:clientHeight={workspaceHeight}>
      <nav class="sections" aria-label={m.loot_filter_groups()}>
        {@render search()}
        {#each navigation as section}
          <button
            class="section"
            class:active={sectionId === section.id}
            aria-current={sectionId === section.id ? "page" : undefined}
            onclick={() => chooseSection(section.id)}
          >
            <span>{section.label}</span>
            {#if section.changes}
              <span class="change-dot" title={m.loot_filter_changes({ count: String(section.changes) })}></span>
            {/if}
            <small>{section.count}</small>
          </button>
        {/each}
      </nav>
      <main class="tiers">
        <div class="mobile-nav">
          <select
            class="select"
            aria-label={m.loot_filter_groups()}
            value={sectionId}
            onchange={(event) => chooseSection(event.currentTarget.value)}
          >
            {#each navigation as section}
              <option value={section.id}>{section.label} · {section.count}</option>
            {/each}
          </select>
          {@render search()}
        </div>
        <div class="list-heading">
          <div>
            <h2>{active.label}</h2>
            <span class="hint">{m.loot_filter_changes({ count: String(active.changes) })}</span>
          </div>
          {#if sectionId === "rules"}
            <button class="btn sm" disabled={busy} onclick={() => editRule()}>
              <Icon name="plus" size={12} />
              {m.loot_filter_add_rule()}
            </button>
          {:else}
            <label class="hint changed-filter">
              <input type="checkbox" bind:checked={onlyChanged} />
              {m.loot_filter_only_changed()}
            </label>
          {/if}
        </div>
        {#if sectionId === "rules"}
          <div class="rule-list">
            <button class="btn sm ghost" onclick={ask}>
              <Icon name="chat-text" size={14} />
              {m.loot_filter_ask()}
            </button>
            {#each data.settings.rules as rule}
              <button
                class="rule-row"
                class:hidden={rule.action === "hide"}
                class:selected={editingName === rule.name && draft !== null}
                disabled={busy}
                onclick={() => editRule(rule)}
              >
                <strong>{rule.name}</strong>
                <span class="hint">{actionLabel(rule.action)}</span>
                <span class="drop" style={previewStyle(rulePreview(rule))}>{rule.base_types[0] || rule.name}</span>
              </button>
            {/each}
          </div>
        {:else}
          <div class="list-keys hint">{m.loot_filter_list_keys()}</div>
          <div
            class="tier-list"
            role="grid"
            tabindex="0"
            aria-label={active.label}
            onkeydown={listKeys}
            bind:this={list}
          >
            {#each families as family (family.type)}
              {@const count = family.tiers.filter((tier) => changed.has(tierKey(tier))).length}
              <div class="family" role="row">
                <span role="columnheader">{family.label}</span>
                {#if count}
                  <small role="gridcell">{m.loot_filter_changes({ count: String(count) })}</small>
                {/if}
              </div>
              {#each family.tiers as tier (tierKey(tier))}
                <div
                  class="tier"
                  class:selected={selectedKey === tierKey(tier)}
                  class:changed={changed.has(tierKey(tier))}
                  class:hidden={!tier.shown}
                  role="row"
                  aria-selected={selectedKey === tierKey(tier)}
                >
                  <div class="tier-cell" role="gridcell">
                    <button
                      class="select-tier"
                      title={tierRowLabel(tier, true)}
                      disabled={busy}
                      onclick={() => selectTier(tier)}
                    >
                      <span class="drop-wrap">
                        <span class="drop" style={previewStyle(tier.look)}>{previewText(tier)}</span>
                      </span>
                      <span class="tier-name">{tierRowLabel(tier, false) || family.label}</span>
                      <span class="item-count hint" title={m.loot_filter_items({ count: String(tier.item_count) })}>
                        {tier.item_count || "—"}
                      </span>
                    </button>
                  </div>
                  <div class="visibility" role="gridcell">
                    <input
                      class="switch"
                      type="checkbox"
                      role="switch"
                      aria-label={`${m.loot_filter_show()} · ${tierRowLabel(tier, true)}`}
                      checked={tier.shown}
                      disabled={busy}
                      onchange={(event) => tierLook(tier, { show: event.currentTarget.checked })}
                    />
                  </div>
                </div>
              {/each}
            {/each}
          </div>
        {/if}
      </main>
      <div
        class="resize"
        role="slider"
        tabindex="0"
        aria-label={m.loot_filter_resize_inspector()}
        aria-orientation="horizontal"
        aria-valuemin={280}
        aria-valuemax={420}
        aria-valuenow={inspectorWidth}
        onpointerdown={resize}
        onkeydown={resizeKey}
      ></div>
      <aside class="inspector" aria-label={m.loot_filter_edit()} bind:this={inspector}>
        {#if draft && sectionId === "rules"}
          <h2>{editingName || m.loot_filter_add_rule()}</h2>
          <FilterRuleEditor
            bind:rule={draft}
            colours={data.colours}
            shapes={data.shapes}
            disabled={busy}
            onsave={applyRule}
            oncancel={() => draft = null}
            onremove={editingName ? removeRule : undefined}
          />
        {:else if selected && sectionId !== "rules"}
          <h2>{tierRowLabel(selected, true)}</h2>
          <FilterPreview look={selected.look} text={previewText(selected)} hidden={!selected.shown} />
          <div>
            <h3>{m.loot_filter_item_list()} <span class="hint">{selected.item_count}</span></h3>
            {#if selected.base_types.length}
              <div class="base-types">
                {#each selected.base_types as item}
                  <span class:flash={item === highlightedItem}>{item}</span>
                {/each}
              </div>
            {:else}
              <p class="hint">{m.loot_filter_conditions_only()}</p>
            {/if}
          </div>
          <FilterLook
            look={data.settings.tiers[tierKey(selected)] ?? {}}
            base={selected.look}
            colours={data.colours}
            shapes={data.shapes}
            disabled={busy}
            onchange={(patch) => tierLook(selected, patch)}
            onreset={() => resetTier(selected)}
          />
        {:else}
          <div class="how">
            <Icon name="gear" size={24} />
            <p>{m.loot_filter_how()}</p>
          </div>
        {/if}
      </aside>
    </div>
    <footer class="credit">
      <a href="https://github.com/NeverSinkDev/NeverSink-Filter-for-PoE2" onclick={follow}>{m.loot_filter_credit()}</a>
      <span>·</span>
      <a href="https://www.filterblade.xyz/?game=Poe2" onclick={follow}>{m.loot_filter_filterblade()}</a>
      <span>·</span>
      <span title={data.source_version}>{m.loot_filter_source_version({ version: data.source_version })}</span>
    </footer>
  {:else if !error}
    <p class="hint" role="status">{m.loot_filter_loading()}</p>
  {/if}
</div>

{#snippet search()}
  <div class="search">
    <input
      class="input"
      type="search"
      placeholder={m.loot_filter_search()}
      aria-label={m.loot_filter_search()}
      bind:value={query}
      onkeydown={(event) => event.key === "Enter" && results[0] && jump(results[0].tier, results[0].item)}
    />
    {#if query.trim()}
      <div class="results">
        {#each results as result}
          <button class:hidden={!result.tier.shown} onclick={() => jump(result.tier, result.item)}>
            <span class="drop" style={previewStyle(result.tier.look)}>{result.item}</span>
            <small>{sections.find((section) => section.id === result.tier.section)?.label} · {tierRowLabel(result.tier, true)}</small>
          </button>
        {:else}
          <p class="hint">{m.loot_filter_no_results()}</p>
        {/each}
      </div>
    {/if}
  </div>
{/snippet}

<style>
  .loot {
    container: loot / inline-size;
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-0);
  }
  .toolbar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 10px;
    flex: none;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-1);
    z-index: 5;
  }
  .segments {
    display: flex;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .segments .btn {
    border: 0;
    border-radius: 0;
    padding: 3px 7px;
  }
  .active {
    color: var(--accent);
    background: var(--bg-hover);
  }
  .style-select {
    max-width: 130px;
  }
  .fit-toggle,
  .save-actions,
  .opt,
  .chips {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .fit-toggle {
    font-size: var(--fs-sm);
    white-space: nowrap;
  }
  .save-actions {
    margin-left: auto;
  }
  .status {
    flex: 1 1 150px;
    min-width: 0;
    max-width: 280px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .workspace {
    display: grid;
    grid-template-columns: 220px minmax(0, 1fr) 5px var(--inspector-width);
    min-height: 0;
    flex: 1;
    overflow: hidden;
  }
  .sections {
    padding: 10px 8px;
    overflow: auto;
    border-right: 1px solid var(--line-1);
    background: var(--bg-1);
  }
  .section {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-height: 32px;
    padding: 6px 8px;
    text-align: left;
    font: inherit;
    font-size: var(--fs-sm);
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
  }
  .section.active,
  .section:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .section > span:first-child {
    flex: 1;
  }
  small,
  .hint {
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .change-dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--accent);
  }
  .tiers {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .list-heading {
    min-height: 52px;
    padding: 8px 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    border-bottom: 1px solid var(--line-1);
  }
  h2 {
    font-size: var(--fs-md);
    margin: 0;
    font-weight: 600;
  }
  h3 {
    font-size: var(--fs-sm);
    margin: 0 0 8px;
    font-weight: 600;
  }
  p {
    margin: 0;
  }
  .changed-filter {
    display: flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
  }
  .list-keys {
    padding: 5px 12px;
  }
  .tier-list {
    overflow: auto;
    min-height: 0;
    padding-bottom: 8px;
  }
  .family {
    position: sticky;
    top: 0;
    z-index: 1;
    min-height: 24px;
    padding: 4px 12px;
    display: flex;
    justify-content: space-between;
    gap: 8px;
    background: var(--bg-1);
    color: var(--fg-3);
    font-size: var(--fs-xs);
    border-block: 1px solid var(--line-1);
  }
  .tier {
    display: flex;
    align-items: center;
    min-height: 36px;
    border-left: 2px solid transparent;
    border-bottom: 1px solid var(--line-1);
  }
  .tier.changed {
    border-left-color: var(--accent);
  }
  .tier.selected,
  .tier:hover,
  .rule-row.selected {
    background: var(--bg-hover);
  }
  .tier.selected {
    box-shadow: inset 0 0 0 1px var(--line-2);
  }
  .tier-cell {
    flex: 1;
    min-width: 0;
  }
  .select-tier {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 35px;
    padding: 3px 10px;
    border: 0;
    background: transparent;
    color: var(--fg-1);
    text-align: left;
    font: inherit;
    font-size: var(--fs-sm);
  }
  .drop-wrap {
    flex: 1;
    min-width: 0;
    overflow: hidden;
  }
  .drop {
    display: inline-block;
    font-family: Georgia, serif;
    line-height: 1.1;
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    vertical-align: middle;
  }
  .hidden .drop {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .hidden .tier-name {
    color: var(--fg-3);
  }
  .tier-name {
    flex: 0 1 auto;
    max-width: 45%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item-count {
    width: 24px;
    text-align: right;
    flex: none;
  }
  .visibility {
    padding: 0 10px 0 0;
  }
  .resize {
    cursor: col-resize;
    touch-action: none;
    background: var(--line-1);
  }
  .resize:hover,
  .resize:focus-visible {
    background: var(--accent);
  }
  .inspector {
    min-width: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 16px 12px;
    background: var(--bg-1);
  }
  .inspector > * {
    flex-shrink: 0;
  }
  .base-types {
    max-height: 135px;
    overflow: auto;
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 4px;
  }
  .base-types span {
    padding: 3px 6px;
    font-size: var(--fs-xs);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
  }
  .base-types .flash {
    border-color: var(--accent);
    color: var(--accent);
  }
  .how {
    margin: auto;
    max-width: 260px;
    color: var(--fg-3);
    font-size: var(--fs-sm);
    line-height: 1.7;
  }
  .how p {
    margin-top: 12px;
  }
  .rule-list {
    overflow: auto;
    display: grid;
    align-content: start;
    gap: 6px;
    padding: 12px;
  }
  .rule-row {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    text-align: left;
    padding: 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-1);
    font: inherit;
  }
  .rule-row .drop {
    margin-left: auto;
  }
  .search {
    position: relative;
    margin-bottom: 8px;
  }
  .search input {
    width: 100%;
    min-width: 0;
  }
  .results {
    max-height: 380px;
    overflow: auto;
    padding: 6px 0;
  }
  .results button {
    display: grid;
    gap: 4px;
    width: 100%;
    border: 0;
    padding: 8px 4px;
    background: transparent;
    text-align: left;
  }
  .results button:hover {
    background: var(--bg-hover);
  }
  .results .drop {
    justify-self: start;
  }
  .mobile-nav {
    display: none;
  }
  .credit {
    display: flex;
    align-items: center;
    justify-content: center;
    flex-wrap: wrap;
    gap: 4px 8px;
    min-height: 22px;
    padding: 3px 8px;
    color: var(--fg-3);
    font-size: var(--fs-xs);
    border-top: 1px solid var(--line-1);
  }
  .credit > span:last-child {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 45%;
  }
  .fit-editor {
    border: 0;
    padding: 0;
    margin: 0;
  }
  .fit-editor h3 {
    margin-top: 16px;
  }
  .fit-editor .hint {
    margin-bottom: 12px;
  }
  .opt {
    justify-content: space-between;
    margin-bottom: 8px;
  }
  .chips {
    flex-wrap: wrap;
  }
  .save-settings,
  .save-settings label {
    display: grid;
    gap: 8px;
  }
  .save-settings .select,
  .save-settings .input {
    width: 100%;
    min-width: 0;
  }
  .save-settings p {
    overflow-wrap: anywhere;
  }
  .error {
    padding: 8px 12px;
    display: flex;
    gap: 12px;
    color: var(--bad);
  }
  @container loot (max-width: 899px) {
    .workspace {
      grid-template-columns: 220px minmax(0, 1fr);
      grid-template-rows: auto auto;
      overflow: auto;
      align-content: start;
    }
    .sections {
      grid-row: 1 / 3;
      position: sticky;
      top: 0;
      align-self: start;
      max-height: var(--workspace-height);
    }
    .tiers {
      height: 430px;
      min-height: 430px;
    }
    .tier-list,
    .rule-list {
      max-height: 330px;
    }
    .inspector {
      grid-column: 2;
      overflow: visible;
      border-top: 1px solid var(--line-1);
    }
    .resize {
      display: none;
    }
    .how {
      padding: 12px 0;
    }
  }
  @container loot (max-width: 599px) {
    .workspace {
      grid-template-columns: minmax(0, 1fr);
    }
    .sections {
      display: none;
    }
    .mobile-nav {
      display: grid;
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
      gap: 8px;
      align-items: start;
      padding: 8px 12px 0;
    }
    .mobile-nav > .select {
      min-width: 0;
      width: 100%;
    }
    .inspector {
      grid-column: 1;
    }
    .toolbar {
      gap: 6px;
    }
    .status {
      max-width: 100%;
    }
    .save-actions {
      margin-left: 0;
    }
    .credit {
      justify-content: flex-start;
    }
  }
</style>
