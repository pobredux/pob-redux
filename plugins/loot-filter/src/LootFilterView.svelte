<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { assistant, currentGame, Icon, m, openBuild, openUrl, pluginHost, scrollHint } from "$lib/plugin-api";
  import FilterLook from "./FilterLook.svelte";
  import FilterPreview from "./FilterPreview.svelte";
  import FilterPopover from "./FilterPopover.svelte";
  import FilterRuleEditor from "./FilterRuleEditor.svelte";
  import {
    changedTierKeys, conditionsText, effectOf, familyLabel, filterSections, gameColour, previewStyle, previewText, rulePreview,
    searchTiers, SHAPE_PATHS, tagLabel, tierFamilies, tierKey, tierRowLabel,
    type Beam, type Condition, type FilterState, type Fit, type Found, type Look, type MapIcon, type Rule, type Settings, type Step, type Tier,
  } from "./loot-filter";

  const host = pluginHost("loot-filter");

  let data = $state<FilterState | null>(null);
  let busy = $state(false);
  let error = $state("");
  let justSaved = $state("");
  let saveError = $state("");
  let updateState = $state<{ kind: "idle" | "checking" | "available" | "updating" | "current" | "updated" | "failed"; text?: string }>({ kind: "idle" });
  let chosenClass = $state("");
  let fileName = $state("PoB Redux.filter");
  let sectionId = $state("currency");
  let selectedKey = $state("");
  let onlyChanged = $state(false);
  let query = $state("");
  let focusItem = $state("");
  let found = $state<Found[]>([]);
  let foundFor = $state("");
  let rarity = $state("Rare");
  let maps = $state(true);
  let inspectorWidth = $state(340);
  let workspaceHeight = $state(0);
  let editing = $state<{ index: number | null; saved: string } | null>(null);
  let draft = $state<Rule | null>(null);
  let removed = $state<{ rule: Rule; index: number } | null>(null);
  let list = $state<HTMLDivElement>();
  let inspector = $state<HTMLElement>();
  let request = 0;
  let findRequest = 0;
  let savedTimer: ReturnType<typeof setTimeout> | undefined;
  let lookTimer: ReturnType<typeof setTimeout> | undefined;
  let lookWork: Promise<void> | null = null;
  let ruleTimer: ReturnType<typeof setTimeout> | undefined;
  let ruleWork: Promise<void> | null = null;
  let removedTimer: ReturnType<typeof setTimeout> | undefined;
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
    ...sections.map((section) => ({
      id: section.id as string,
      label: section.label,
      count: section.tiers.length,
      changes: section.tiers.filter((tier) => changed.has(tierKey(tier))).length,
    })),
    { id: "rules", label: m.loot_filter_rules(), count: data?.settings.rules.length ?? 0, changes: 0 },
  ]);
  const gearSections = ["campaign", "endgame", "hiding"];
  const navigationGroups = $derived([
    navigation.filter((section) => section.id !== "rules" && !gearSections.includes(section.id)),
    navigation.filter((section) => gearSections.includes(section.id)),
    navigation.filter((section) => section.id === "rules"),
  ]);
  const active = $derived(navigation.find((section) => section.id === sectionId) ?? navigation[0]);
  const families = $derived(tierFamilies(
    (sections.find((section) => section.id === sectionId)?.tiers ?? [])
      .filter((tier) => !onlyChanged || changed.has(tierKey(tier))),
  ));
  const visibleTiers = $derived(families.flatMap((family) => family.tiers));
  const selected = $derived(data?.groups.find((tier) => tierKey(tier) === selectedKey));
  const searching = $derived(query.trim().length > 1);
  const matchingTiers = $derived(searching ? searchTiers(data?.groups ?? [], query) : []);
  const rarities = $derived([
    ["Normal", m.loot_filter_normal()], ["Magic", m.loot_filter_magic()], ["Rare", m.loot_filter_rare()], ["Unique", m.loot_filter_unique()],
  ]);
  const baseTypes = $derived([...new Set([...(data?.items ?? []), ...(data?.groups ?? []).flatMap((tier) => tier.base_types)])].sort());
  const fit = $derived.by(() => {
    if (!data) return null;
    const saved = data.settings.build_fit;
    if (!saved.enabled && !saved.weapons.length && !saved.armours.length) return data.detected.build_fit;
    return saved;
  });
  const fitTypes = $derived([...(fit?.weapons ?? []), ...(fit?.armours ?? [])].map(tagLabel).join(", "));
  const folder = $derived(data?.settings.folder ?? data?.folders[0] ?? "");
  const separator = $derived(folder.includes("\\") ? "\\" : "/");
  const fileBase = $derived(fileName.replace(/\.filter$/i, ""));
  const ruleIndex = $derived(editing?.index ?? null);
  const nameTaken = $derived(Boolean(draft && data?.settings.rules.some((rule, index) => index !== ruleIndex && rule.name === draft!.name.trim())));

  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem("pob-redux:loot-filter-view") ?? "{}");
      if (saved.section === "rules" || filterSections([]).some((section) => section.id === saved.section)) sectionId = saved.section;
      selectedKey = typeof saved.tier === "string" ? saved.tier : "";
      inspectorWidth = Math.max(300, Math.min(440, Number(saved.width) || 340));
    } catch {}
    const off = host.listen("changed", () => {
      if (!lookTimer && !lookWork && !ruleTimer && !ruleWork) void refresh();
    });
    return () => {
      request++;
      clearTimeout(savedTimer);
      clearTimeout(removedTimer);
      void flushLooks(false).catch((cause) => error = String(cause));
      void flushRule(false);
      void off.then((stop) => stop());
    };
  });

  $effect(() => {
    openBuild.rev;
    buildOpen;
    if (currentGame.id === "poe2") void refresh();
  });

  $effect(() => {
    if (!data || sectionId === "rules" || !visibleTiers.length) return;
    if (!visibleTiers.some((tier) => tierKey(tier) === selectedKey)) untrack(() => selectedKey = tierKey(visibleTiers[0]));
  });

  $effect(() => {
    if (!data || sectionId !== "rules" || draft) return;
    const first = data.settings.rules[0];
    if (first) untrack(() => editRule(first, 0));
  });

  $effect(() => {
    if (!draft || !editing) return;
    const text = JSON.stringify(draft);
    untrack(() => {
      if (text === editing?.saved) return;
      clearTimeout(ruleTimer);
      ruleTimer = setTimeout(() => void flushRule(), 400);
    });
  });

  $effect(() => {
    const args = { query: query.trim(), rarity, maps };
    data;
    if (!searching) {
      found = [];
      foundFor = "";
      return;
    }
    const timer = setTimeout(async () => {
      const id = ++findRequest;
      try {
        const next = await host.invoke<Found[]>("loot_filter_find", args);
        if (id !== findRequest) return;
        const fresh = foundFor !== args.query;
        found = next;
        foundFor = args.query;
        const step = landing(next[0]);
        if (fresh && step) openStep(step, next[0]);
      } catch (cause) {
        error = String(cause);
      }
    }, 120);
    return () => clearTimeout(timer);
  });

  $effect(() => {
    if (!searching) void tick().then(() => list?.querySelector<HTMLElement>(".tier.selected")?.scrollIntoView({ block: "center" }));
  });

  function remember() {
    localStorage.setItem("pob-redux:loot-filter-view", JSON.stringify({ section: sectionId, tier: selectedKey, width: inspectorWidth }));
  }

  function openSection(id: string) {
    void flushRule();
    sectionId = id;
    selectedKey = "";
    focusItem = "";
    draft = null;
    editing = null;
    remember();
  }

  function chooseSection(id: string) {
    query = "";
    openSection(id);
    if (list) list.scrollTop = 0;
  }

  function selectTier(tier: Tier, item = "") {
    selectedKey = tierKey(tier);
    focusItem = item;
    remember();
    if (inspector) inspector.scrollTop = 0;
  }

  const unusual = ({ key, op, values }: Condition) => key !== "Class"
    && !((key === "Corrupted" || key === "Mirrored") && values[0] === "False")
    && !(key === "AreaLevel" && (sectionId === "campaign" ? op === "<=" && values[0] === "64" : op === ">=" && values[0] === "65"));
  const dropName = (tier: Tier) => (tierKey(tier) === selectedKey && focusItem) || previewText(tier);
  const tierOf = (step: Step) => data?.groups.find((tier) => tier.type === step.type && tier.tier === step.tier);
  const ruleOf = (step: Step) => data?.settings.rules.findIndex((rule) => rule.name === step.rule) ?? -1;

  function openTier(tier: Tier, item = "") {
    onlyChanged = false;
    openSection(tier.section);
    selectTier(tier, item);
  }

  function openRule(index: number) {
    openSection("rules");
    editRule(data?.settings.rules[index], index);
  }

  const foundName = (item: Found) => item.is_rest ? m.loot_filter_other_class({ name: item.name }) : item.name;
  const landing = (item?: Found) => item?.steps.find((step) => step.normal) ?? item?.steps[0];

  function openStep(step: Step, item: Found) {
    const tier = tierOf(step);
    if (step.rule !== null) openRule(ruleOf(step));
    else if (tier) openTier(tier, item.is_class ? "" : item.name);
  }

  function changeOnly(item: Found) {
    if (!data) return;
    const tier = item.steps.filter((step) => step.normal && step.rule === null).map(tierOf)[0];
    const names = data.settings.rules.map((rule) => rule.name);
    let name = item.by_rarity ? `${item.name} (${rarities.find(([id]) => id === rarity)?.[1]})` : item.name;
    for (let n = 2; names.includes(name); n++) name = `${item.name} ${n}`;
    openSection("rules");
    editRule();
    draft = { ...newRule(), name, action: "show", base_types: [item.name], rarity: item.by_rarity ? rarity : null, look: structuredClone($state.snapshot(tier?.look ?? {})) as Look };
  }

  function listKeys(event: KeyboardEvent) {
    if (event.target instanceof HTMLInputElement || busy) return;
    const index = visibleTiers.findIndex((tier) => tierKey(tier) === selectedKey);
    if (event.key === " " && index >= 0) {
      event.preventDefault();
      tierLook(visibleTiers[index], { show: !visibleTiers[index].shown });
    } else if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = visibleTiers[Math.max(0, Math.min(visibleTiers.length - 1, index + (event.key === "ArrowDown" ? 1 : -1)))];
      if (!next) return;
      selectTier(next);
      void tick().then(() => list?.querySelector<HTMLElement>(".tier.selected")?.scrollIntoView({ block: "nearest" }));
    }
  }

  function resize(event: PointerEvent) {
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const start = event.clientX;
    const width = inspectorWidth;
    handle.onpointermove = (move) => inspectorWidth = Math.max(300, Math.min(440, width + start - move.clientX));
    handle.onpointerup = () => {
      handle.onpointermove = null;
      remember();
    };
  }

  function resizeKey(event: KeyboardEvent) {
    if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
    event.preventDefault();
    inspectorWidth = Math.max(300, Math.min(440, inspectorWidth + (event.key === "ArrowLeft" ? 10 : -10)));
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
      const next = await host.invoke<Fit>("loot_filter_class", { class: value });
      await update({ build_fit: { ...next, enabled: data?.settings.build_fit.enabled ?? false } });
    } catch (cause) {
      error = String(cause);
    }
  }

  function toggleFit(kind: "weapons" | "armours", id: string) {
    if (!data || !fit) return;
    const values = fit[kind];
    const next = values.includes(id) ? values.filter((value) => value !== id) : [...values, id];
    void update({ build_fit: { ...fit, enabled: data.settings.build_fit.enabled, [kind]: next } });
  }

  async function chooseFolder() {
    try {
      const picked = await open({ directory: true, multiple: false, title: m.loot_filter_choose_folder() });
      if (typeof picked === "string") await update({ folder: picked });
    } catch (cause) {
      error = String(cause);
    }
  }

  function nameFile(input: HTMLInputElement) {
    const base = input.value.replace(/[\\/:*?"<>|]/g, "").replace(/^\.+/, "").replace(/\.filter$/i, "");
    if (base !== input.value) input.value = base;
    fileName = `${base}.filter`;
  }

  function keepFileName() {
    if (!fileBase.trim()) fileName = "PoB Redux.filter";
    else fileName = `${fileBase.trim()}.filter`;
    if (data && fileName !== data.settings.file_name) void update({ file_name: fileName });
  }

  async function write(as: boolean) {
    if (!data) return;
    busy = true;
    justSaved = "";
    saveError = "";
    try {
      await flushLooks();
      await flushRule();
      await host.invoke("loot_filter_set", { patch: { file_name: fileName } });
      if (!as && !data.folders.length && !data.settings.folder) {
        const picked = await open({ directory: true, multiple: false, title: m.loot_filter_choose_folder() });
        if (typeof picked !== "string") return;
        await host.invoke("loot_filter_set", { patch: { folder: picked } });
      }
      let path: string | null = null;
      if (as) {
        path = await save({ defaultPath: fileName, filters: [{ name: m.loot_filter_view(), extensions: ["filter"] }] });
        if (!path) return;
      }
      const before = data.saved?.path;
      const saved = await host.invoke<string>("loot_filter_save", { path });
      justSaved = saved === before ? m.loot_filter_saved_reload() : m.loot_filter_saved_first();
      clearTimeout(savedTimer);
      savedTimer = setTimeout(() => justSaved = "", 8000);
      await refresh();
    } catch (cause) {
      saveError = String(cause);
    } finally {
      busy = false;
    }
  }

  async function checkUpdate() {
    updateState = { kind: "checking" };
    try {
      const result = await host.invoke<{ latest: string; newer: boolean }>("loot_filter_check");
      updateState = result.newer ? { kind: "available", text: result.latest } : { kind: "current" };
    } catch (cause) {
      updateState = { kind: "failed", text: String(cause) };
    }
  }

  async function installUpdate() {
    updateState = { kind: "updating", text: updateState.text };
    try {
      const result = await host.invoke<{ tag: string; updated: boolean }>("loot_filter_update");
      await refresh();
      updateState = result.updated ? { kind: "updated", text: result.tag } : { kind: "current" };
    } catch (cause) {
      updateState = { kind: "failed", text: String(cause) };
    }
  }

  function clearOrphans() {
    if (data) void update({ tiers: Object.fromEntries(data.orphans.map((key) => [key, null])) });
  }

  function hasCondition(rule: Rule) {
    return rule.base_types.length > 0 || rule.classes.length > 0 || rule.rarity !== null || rule.min_item_level !== null;
  }

  function newRule(): Rule {
    const names = new Set(data?.settings.rules.map((rule) => rule.name));
    let n = (data?.settings.rules.length ?? 0) + 1;
    while (names.has(m.loot_filter_rule_n({ n: String(n) }))) n++;
    return { name: m.loot_filter_rule_n({ n: String(n) }), action: "highlight", base_types: [], classes: [], rarity: null, min_item_level: null, look: {} };
  }

  function editRule(rule?: Rule, index: number | null = null) {
    void flushRule();
    editing = { index: rule ? index : null, saved: rule ? JSON.stringify(rule) : "" };
    draft = rule ? structuredClone($state.snapshot(rule)) : newRule();
    if (inspector) inspector.scrollTop = 0;
  }

  async function flushRule(reload = true) {
    clearTimeout(ruleTimer);
    ruleTimer = undefined;
    const target = editing;
    if (!draft || !target) return;
    const text = JSON.stringify(draft);
    const rule = { ...$state.snapshot(draft), name: draft.name.trim() } as Rule;
    const blocked = nameTaken;
    while (ruleWork) await ruleWork;
    if (!data || text === target.saved || !rule.name || !hasCondition(rule) || blocked) return;
    const rules = $state.snapshot(data.settings.rules) as Rule[];
    const index = target.index ?? rules.length;
    rules[index] = rule;
    ruleWork = (async () => {
      try {
        await host.invoke("loot_filter_set", { patch: { rules } });
        target.index = index;
        target.saved = text;
        if (reload) await refresh();
      } catch (cause) {
        error = String(cause);
      }
    })();
    try {
      await ruleWork;
    } finally {
      ruleWork = null;
    }
  }

  async function saveRules(rules: Rule[]) {
    if (!data) return;
    data.settings.rules = rules;
    await update({ rules });
    if (error) await refresh();
  }

  async function removeRule() {
    clearTimeout(ruleTimer);
    ruleTimer = undefined;
    const index = editing?.index ?? null;
    if (index === null || !data) {
      editing = null;
      draft = null;
      return;
    }
    while (ruleWork) await ruleWork;
    const rules = $state.snapshot(data.settings.rules) as Rule[];
    const [rule] = rules.splice(index, 1);
    editing = null;
    draft = null;
    await saveRules(rules);
    if (error || !rule) return;
    removed = { rule, index };
    clearTimeout(removedTimer);
    removedTimer = setTimeout(() => removed = null, 10000);
  }

  async function undoRemove() {
    if (!removed || !data) return;
    const { rule, index } = removed;
    removed = null;
    const rules = $state.snapshot(data.settings.rules) as Rule[];
    const at = Math.min(index, rules.length);
    rules.splice(at, 0, rule);
    await saveRules(rules);
    if (!error) editRule(rule, at);
  }

  async function moveRule(index: number, step: -1 | 1) {
    if (!data) return;
    await flushRule();
    const rules = $state.snapshot(data.settings.rules) as Rule[];
    const target = index + step;
    if (target < 0 || target >= rules.length) return;
    [rules[index], rules[target]] = [rules[target], rules[index]];
    if (editing?.index === index) editing.index = target;
    else if (editing?.index === target) editing.index = index;
    await saveRules(rules);
  }

  function actionLabel(action: Rule["action"]) {
    if (action === "hide") return m.loot_filter_hide();
    return action === "show" ? m.loot_filter_show() : m.loot_filter_highlight();
  }

  function follow(event: MouseEvent) {
    event.preventDefault();
    void openUrl((event.currentTarget as HTMLAnchorElement).href).catch((cause) => error = String(cause));
  }
</script>

<div class="loot" style:--inspector-width={`${inspectorWidth}px`} style:--workspace-height={`${workspaceHeight}px`}>
  {#if error}
    <div class="error" role="alert">
      <span>{error}</span>
      <button class="btn sm" onclick={refresh}>{m.loot_filter_retry()}</button>
    </div>
  {/if}
  {#if data && currentGame.id === "poe2"}
    <div class="strip">
      <div class="group" role="group" aria-labelledby="lf-strictness">
        <span class="caption" id="lf-strictness">{m.loot_filter_strictness()}</span>
        <div class="segments">
          {#each shortLevels as label, strictness}
            <button
              class={["btn sm", { on: data.settings.strictness === strictness }]}
              aria-pressed={data.settings.strictness === strictness}
              title={levels[strictness]}
              disabled={busy}
              onclick={() => update({ strictness })}
            >{label}</button>
          {/each}
        </div>
      </div>
      <label class="group">
        <span class="caption">{m.loot_filter_look()}</span>
        <select class="select" value={data.settings.style} disabled={busy} onchange={(event) => update({ style: event.currentTarget.value })}>
          {#each styles as [id, label]}
            <option value={id}>{label}</option>
          {/each}
        </select>
      </label>
      <div class="group">
        <label class="fit-toggle">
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
        <FilterPopover label={m.loot_filter_fit_options()} title={[chosenClass, fitTypes].filter(Boolean).join(": ")} width={420}>
          {#snippet trigger()}
            <span class="trigger-text">{chosenClass || m.loot_filter_choose_class()}</span>
            <Icon name="caret-down" size={10} />
          {/snippet}
          <fieldset class="fit-editor" disabled={busy}>
            <p class="lede">{m.loot_filter_fit_hint()}</p>
            <div class="fit-class">
              <select class="select" aria-label={m.loot_filter_choose_class()} value={chosenClass} onchange={(event) => fitClass(event.currentTarget.value)}>
                <option value="" disabled>{m.loot_filter_choose_class()}</option>
                {#each data.detected.classes as cls}
                  <option>{cls}</option>
                {/each}
              </select>
              {#if data.detected.class}
                <button class="btn sm ghost" onclick={useBuildTypes}>{m.loot_filter_detect_again()}</button>
              {/if}
            </div>
            {#each ["weapons", "armours"] as kind}
              {const key = $derived(kind as "weapons" | "armours")}
              <h3>{key === "weapons" ? m.loot_filter_weapons() : m.loot_filter_armours()}</h3>
              <div class="chips">
                {#each data.detected[key] as id}
                  <button class={["btn sm", { on: fit?.[key].includes(id) }]} aria-pressed={fit?.[key].includes(id) ?? false} onclick={() => toggleFit(key, id)}>
                    {tagLabel(id)}
                  </button>
                {/each}
              </div>
            {/each}
          </fieldset>
        </FilterPopover>
      </div>
      <div class="save">
        {#if saveError}
          <span class="save-status bad" role="alert">{saveError}</span>
        {:else if justSaved && data.saved?.current}
          <span class="save-status ok" role="status" title={data.saved?.path}>
            <Icon name="check" size={12} />
            {justSaved}
          </span>
        {:else if data.saved?.current}
          <span class="save-status ok" title={data.saved.path}>
            <Icon name="check" size={12} />
            {m.loot_filter_saved_short()}
          </span>
        {:else if data.saved}
          <span class="save-status" title={data.saved.path}>
            <span class="change-dot"></span>
            {m.loot_filter_unsaved()}
          </span>
        {/if}
        <div class="split">
          <button class="btn primary" disabled={busy} title={folder ? `${folder}${separator}${fileName}` : m.loot_filter_no_folder()} onclick={() => write(false)}>
            {folder ? m.loot_filter_save_game() : m.loot_filter_save_game_choose()}
          </button>
          <FilterPopover label={m.loot_filter_save_options()} align="end" width={360}>
            {#snippet trigger()}<Icon name="caret-down" size={10} />{/snippet}
            <div class="save-settings">
              <label>
                <span>{m.loot_filter_file_name()}</span>
                <span class="file-name input">
                  <input
                    value={fileBase}
                    disabled={busy}
                    autocomplete="off"
                    spellcheck="false"
                    oninput={(event) => nameFile(event.currentTarget)}
                    onblur={keepFileName}
                    onkeydown={(event) => event.key === "Enter" && event.currentTarget.blur()}
                  />
                  <span class="suffix">.filter</span>
                </span>
              </label>
              <div class="folder">
                <span>{m.loot_filter_folder()}</span>
                {#if data.folders.length > 1}
                  <select class="select" value={folder} disabled={busy} onchange={(event) => update({ folder: event.currentTarget.value })}>
                    {#each data.folders as option}
                      <option>{option}</option>
                    {/each}
                  </select>
                {:else}
                  <p class="path">{folder || m.loot_filter_no_folder()}</p>
                {/if}
                <button class="btn sm" disabled={busy} onclick={chooseFolder}>
                  <Icon name="folder-open" size={12} />
                  {m.loot_filter_choose_folder()}
                </button>
              </div>
              <button class="btn sm" disabled={busy} onclick={() => write(true)}>{m.loot_filter_save_as()}</button>
              <p class="lede">{m.loot_filter_game_steps()}</p>
            </div>
          </FilterPopover>
        </div>
      </div>
    </div>

    <div class="workspace" bind:clientHeight={workspaceHeight}>
      <nav class="sections" aria-label={m.loot_filter_groups()}>
        {@render search()}
        {#each navigationGroups as group, index}
          <div class={["nav-group", { extra: index > 0 }]}>
            {#each group as section}
              <button
                class={["section", { active: sectionId === section.id }]}
                aria-current={sectionId === section.id ? "page" : undefined}
                onclick={() => chooseSection(section.id)}
              >
                <span class="section-name">{section.label}</span>
                {#if section.changes}
                  <span class="change-dot" title={m.loot_filter_changes({ count: String(section.changes) })}></span>
                {/if}
                <span class="num count">{section.count}</span>
              </button>
            {/each}
          </div>
        {/each}
      </nav>

      <main class="tiers">
        <div class="mobile-nav">
          <select class="select" aria-label={m.loot_filter_groups()} value={sectionId} onchange={(event) => chooseSection(event.currentTarget.value)}>
            {#each navigation as section}
              <option value={section.id}>{section.label}</option>
            {/each}
          </select>
          {@render search()}
        </div>
        <div class="list-head">
          <h2>{searching ? m.loot_filter_results({ query: query.trim() }) : active.label}</h2>
          {#if searching}
            <button class="btn sm" onclick={() => query = ""}>{m.loot_filter_close_search()}</button>
          {:else if sectionId === "rules"}
            <button class="btn sm ghost" onclick={() => assistant.start(m.loot_filter_starter())}>
              <Icon name="chat-text" size={12} />
              {m.loot_filter_ask()}
            </button>
            <button class="btn sm" disabled={busy} onclick={() => editRule()}>
              <Icon name="plus" size={12} />
              {m.loot_filter_add_rule()}
            </button>
          {:else}
            <button class={["btn sm", { on: onlyChanged }]} aria-pressed={onlyChanged} onclick={() => onlyChanged = !onlyChanged}>
              {m.loot_filter_only_changed()}
            </button>
          {/if}
        </div>

        {#if searching}
          {#if found.some((item) => item.by_rarity || item.by_area)}
            <div class="drop-bar">
              {#if found.some((item) => item.by_rarity)}
                <div class="segments" role="group" aria-label={m.loot_filter_rarity_drop()}>
                  {#each rarities as [id, label]}
                    <button class={["btn sm", { on: rarity === id }]} aria-pressed={rarity === id} onclick={() => rarity = id}>{label}</button>
                  {/each}
                </div>
              {/if}
              {#if found.some((item) => item.by_area)}
                <div class="segments" role="group" aria-label={m.loot_filter_where()}>
                  <button class={["btn sm", { on: !maps }]} aria-pressed={!maps} onclick={() => maps = false}>{m.loot_filter_where_campaign()}</button>
                  <button class={["btn sm", { on: maps }]} aria-pressed={maps} onclick={() => maps = true}>{m.loot_filter_where_maps()}</button>
                </div>
              {/if}
            </div>
          {/if}
          <div class="found scope-dark scroll-hint" {@attach scrollHint}>
            {@render undoRow()}
            {#each found as item (`${item.is_class} ${item.name}`)}
              {const special = $derived(item.steps.filter((step) => !step.normal))}
              <section class="item">
                <div class="item-head">
                  <h3>{foundName(item)}</h3>
                  {#if item.class && !item.is_class}<span class="item-class">{item.class}</span>{/if}
                  {#if !item.is_class && !landing(item)?.rule}
                    <button class="btn sm" disabled={busy} onclick={() => changeOnly(item)}>{m.loot_filter_only_this()}</button>
                  {/if}
                </div>
                {#each item.steps.filter((step) => step.normal) as step}
                  {@render stepRow(step, item)}
                {/each}
                {#if special.length}
                  <details open={special.length === item.steps.length}>
                    <summary>{m.loot_filter_special_copies()} <span class="num count">{special.length}</span></summary>
                    {#each special as step}
                      {@render stepRow(step, item)}
                    {/each}
                  </details>
                {/if}
              </section>
            {/each}
            {#if matchingTiers.length}
              <section class="item">
                <div class="item-head"><h3>{m.loot_filter_matching_tiers()}</h3></div>
                {#each matchingTiers as tier (tierKey(tier))}
                  {@render placeRow(previewText(tier), tier.look, tier.shown, tierRowLabel(tier, true), tier.section, "", sectionId !== "rules" && selectedKey === tierKey(tier), () => openTier(tier))}
                {/each}
              </section>
            {:else if !found.length && foundFor === query.trim()}
              <p class="empty">{m.loot_filter_no_results()}</p>
            {/if}
          </div>
        {:else if sectionId === "rules"}
          <div class="rule-list scope-dark scroll-hint" {@attach scrollHint}>
            {#if data.settings.rules.length > 1}
              <p class="order">{m.loot_filter_rule_order()}</p>
            {/if}
            {#each data.settings.rules as rule, index}
              <div class={["rule-row", { hidden: rule.action === "hide", selected: ruleIndex === index }]}>
                <span class="num rule-number">{index + 1}</span>
                <button class="rule-main" disabled={busy} onclick={() => editRule(rule, index)}>
                  <span class="drop" style={previewStyle(rulePreview(rule))}>{rule.base_types[0] || rule.name}</span>
                  <span class="rule-name">{rule.name}</span>
                  <span class="rule-action">{actionLabel(rule.action)}</span>
                </button>
                {#if data.settings.rules.length > 1}
                  <span class="rule-move">
                    <button class="eye" aria-label={m.loot_filter_move_up({ name: rule.name })} disabled={busy || index === 0} onclick={() => moveRule(index, -1)}>
                      <Icon name="arrow-up" size={12} />
                    </button>
                    <button
                      class="eye"
                      aria-label={m.loot_filter_move_down({ name: rule.name })}
                      disabled={busy || index === data.settings.rules.length - 1}
                      onclick={() => moveRule(index, 1)}
                    >
                      <Icon name="arrow-down" size={12} />
                    </button>
                  </span>
                {/if}
              </div>
            {:else}
              <p class="empty">{m.loot_filter_rules_empty()}</p>
            {/each}
            {@render undoRow()}
          </div>
        {:else}
          <div
            class="tier-list scope-dark scroll-hint"
            role="grid"
            tabindex="0"
            aria-label={active.label}
            onkeydown={listKeys}
            bind:this={list}
            {@attach scrollHint}
          >
            {#each families as family (family.type)}
              {#if families.length > 1 && family.label !== active.label}
                <div class="family" role="row"><span role="columnheader">{family.label}</span></div>
              {/if}
              {#each family.tiers as tier (tierKey(tier))}
                {const key = $derived(tierKey(tier))}
                {const beam = $derived(effectOf<Beam>(tier.look.beam))}
                {const icon = $derived(effectOf<MapIcon>(tier.look.icon))}
                <div
                  class={["tier", { selected: selectedKey === key, hidden: !tier.shown }]}
                  role="row"
                  aria-selected={selectedKey === key}
                  tabindex="-1"
                  onclick={() => selectTier(tier)}
                  onkeydown={() => {}}
                >
                  <span class="tier-name" role="rowheader" title={tierRowLabel(tier, true)}>
                    {tierRowLabel(tier, false) || family.label}
                    {#if changed.has(key)}<span class="change-dot" title={m.loot_filter_changed()}></span>{/if}
                  </span>
                  <span class="label-cell" role="gridcell">
                    <span class="drop" style={previewStyle(tier.look)}>{dropName(tier)}</span>
                    {#if tier.shown && beam}
                      <span class="fx-beam" style:--beam={gameColour(beam.colour)} title={m.loot_filter_beam()}></span>
                    {/if}
                    {#if tier.shown && icon}
                      <svg class="fx-icon" viewBox="0 0 24 24" width="12" height="12" style:color={gameColour(icon.colour)} aria-label={m.loot_filter_icon()} role="img">
                        <path d={SHAPE_PATHS[icon.shape]} fill="currentColor" />
                      </svg>
                    {/if}
                    {#if gearSections.includes(sectionId)}
                      {const when = $derived(conditionsText(tier.conditions.filter(unusual)))}
                      <span class="tier-when" title={when}>{when}</span>
                    {/if}
                  </span>
                  <span class="num item-count" role="gridcell" title={m.loot_filter_items({ count: String(tier.item_count) })}>
                    {tier.item_count || ""}
                  </span>
                  <span role="gridcell">
                    <button
                      class={["eye", { off: !tier.shown }]}
                      aria-pressed={tier.shown}
                      aria-label={`${m.loot_filter_show()}: ${tierRowLabel(tier, true)}`}
                      title={tier.shown ? m.loot_filter_hide() : m.loot_filter_show()}
                      disabled={busy}
                      onclick={(event) => { event.stopPropagation(); tierLook(tier, { show: !tier.shown }); }}
                    >
                      <Icon name={tier.shown ? "eye" : "eye-slash"} size={14} />
                    </button>
                  </span>
                </div>
              {/each}
            {:else}
              <p class="empty">{onlyChanged ? m.loot_filter_no_changes() : m.loot_filter_no_results()}</p>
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
        aria-valuemin={300}
        aria-valuemax={440}
        aria-valuenow={inspectorWidth}
        onpointerdown={resize}
        onkeydown={resizeKey}
      ></div>

      <aside class="inspector scroll-hint" aria-label={m.loot_filter_edit()} bind:this={inspector} {@attach scrollHint}>
        {#if sectionId === "rules"}
          {#if draft}
            <h2>{ruleIndex === null ? m.loot_filter_new_rule() : data.settings.rules[ruleIndex]?.name ?? draft.name}</h2>
            <FilterRuleEditor
              bind:rule={draft}
              colours={data.colours}
              shapes={data.shapes}
              {baseTypes}
              classes={data.classes}
              added={ruleIndex !== null}
              {nameTaken}
              disabled={busy}
              onremove={removeRule}
            />
          {:else}
            <button class="btn" disabled={busy} onclick={() => editRule()}>
              <Icon name="plus" size={12} />
              {m.loot_filter_add_rule()}
            </button>
          {/if}
        {:else if selected}
          <div class="inspector-head">
            <h2>
              <span class="family-name">{familyLabel(selected.type)}</span>
              {tierRowLabel(selected, false)}
            </h2>
            <div class="segments" role="group" aria-label={m.loot_filter_visibility()}>
              <button class={["btn sm", { on: selected.shown }]} aria-pressed={selected.shown} disabled={busy} onclick={() => tierLook(selected, { show: true })}>
                <Icon name="eye" size={12} />
                {m.loot_filter_show()}
              </button>
              <button class={["btn sm", { on: !selected.shown }]} aria-pressed={!selected.shown} disabled={busy} onclick={() => tierLook(selected, { show: false })}>
                <Icon name="eye-slash" size={12} />
                {m.loot_filter_hide()}
              </button>
            </div>
          </div>
          {#if searching}
            <button class="btn sm show-in" onclick={() => query = ""}>
              {m.loot_filter_show_in({ section: sections.find((section) => section.id === sectionId)?.label ?? "" })}
            </button>
          {/if}
          {#if conditionsText(selected.conditions)}
            <p class="lede">{m.loot_filter_only_when({ conditions: conditionsText(selected.conditions) })}</p>
          {/if}
          <FilterPreview look={selected.look} text={dropName(selected)} hidden={!selected.shown} />
          {#if focusItem && selected.item_count > 1}
            <p class="lede">{m.loot_filter_tier_shared({ count: String(selected.item_count) })}</p>
          {/if}
          <FilterLook
            look={data.settings.tiers[tierKey(selected)] ?? {}}
            base={selected.look}
            colours={data.colours}
            shapes={data.shapes}
            disabled={busy}
            onchange={(patch) => tierLook(selected, patch)}
            onreset={() => resetTier(selected)}
          />
          <section class="items">
            {#if selected.base_types.length}
              <h3>{m.loot_filter_items({ count: String(selected.item_count) })}</h3>
              <div class="base-types">
                {#each selected.base_types as item}
                  <span class={{ mark: item === focusItem }}>{item}</span>
                {/each}
              </div>
            {:else}
              <p class="lede">{m.loot_filter_conditions_only()}</p>
            {/if}
          </section>
        {/if}
      </aside>
    </div>

    <footer class="credit">
      <a href="https://github.com/NeverSinkDev/NeverSink-Filter-for-PoE2" onclick={follow}>{m.loot_filter_credit()}</a>
      <span class="num">{m.loot_filter_version({ version: data.source.tag })}</span>
      {#if updateState.kind === "available"}
        <button class="btn sm" onclick={installUpdate}>{m.loot_filter_update_to({ version: updateState.text ?? "" })}</button>
      {:else if updateState.kind === "checking" || updateState.kind === "updating"}
        <span role="status">{updateState.kind === "checking" ? m.loot_filter_checking() : m.loot_filter_updating()}</span>
      {:else}
        {#if updateState.kind === "current"}
          <span class="ok" role="status">{m.loot_filter_up_to_date()}</span>
        {:else if updateState.kind === "updated"}
          <span class="ok" role="status">{m.loot_filter_updated({ version: updateState.text ?? "" })}</span>
        {:else if updateState.kind === "failed"}
          <span class="bad" role="alert">{updateState.text}</span>
        {/if}
        <button class="link" onclick={checkUpdate}>
          {updateState.kind === "failed" ? m.loot_filter_try_again() : m.loot_filter_check_updates()}
        </button>
      {/if}
      {#if data.orphans.length}
        <span class="warn">{m.loot_filter_orphans({ count: data.orphans.length })}</span>
        <button class="link" disabled={busy} onclick={clearOrphans}>{m.loot_filter_remove_them()}</button>
      {/if}
      <a class="end" href="https://www.filterblade.xyz/?game=Poe2" onclick={follow}>{m.loot_filter_filterblade()}</a>
    </footer>
  {:else if !error}
    <p class="loading" role="status">{m.loot_filter_loading()}</p>
  {/if}
</div>

{#snippet search()}
  <div class="search">
    <Icon name="magnifying-glass" size={12} />
    <input
      class="input"
      type="search"
      placeholder={m.loot_filter_search()}
      aria-label={m.loot_filter_search()}
      bind:value={query}
      autocomplete="off"
      spellcheck="false"
      onkeydown={(event) => {
        const step = landing(found[0]);
        if (event.key === "Enter" && step) openStep(step, found[0]);
        if (event.key === "Escape") query = "";
      }}
    />
  </div>
{/snippet}

{#snippet undoRow()}
  {#if removed}
    <div class="undo" role="status">
      <span>{m.loot_filter_rule_removed({ name: removed.rule.name })}</span>
      <button class="btn sm" disabled={busy} onclick={undoRemove}>{m.loot_filter_undo()}</button>
    </div>
  {/if}
{/snippet}

{#snippet placeRow(name: string, look: Look, shown: boolean, place: string, section: string, when: string, current: boolean, open: () => void)}
  {const sectionLabel = $derived(navigation.find((entry) => entry.id === section)?.label ?? "")}
  <button class={["place", { hidden: !shown, selected: current }]} aria-current={current ? "true" : undefined} onclick={open}>
    <span class="place-label"><span class="drop" style={previewStyle(look)}>{name}</span></span>
    <span class="place-name">
      {place}
      {#if section !== "rules" && !place.startsWith(sectionLabel)}<small>{sectionLabel}</small>{/if}
    </span>
    <span class="place-when">{when}</span>
    <span class="place-state" role="img" aria-label={shown ? m.loot_filter_shown_word() : m.loot_filter_hidden_word()}>
      <Icon name={shown ? "eye" : "eye-slash"} size={14} />
    </span>
  </button>
{/snippet}

{#snippet stepRow(step: Step, item: Found)}
  {const tier = $derived(tierOf(step))}
  {const rule = $derived(data?.settings.rules[ruleOf(step)])}
  {const when = $derived(conditionsText(step.conditions))}
  {#if rule}
    {@render placeRow(foundName(item), rulePreview(rule), step.shown, m.loot_filter_your_rule({ name: rule.name }), "rules", when, sectionId === "rules" && ruleIndex === ruleOf(step), () => openStep(step, item))}
  {:else if tier}
    {@render placeRow(foundName(item), tier.look, step.shown, tierRowLabel(tier, true), tier.section, when, sectionId !== "rules" && selectedKey === tierKey(tier) && focusItem === (item.is_class ? "" : item.name), () => openStep(step, item))}
  {/if}
{/snippet}

<style>
  .loot :global(:is(button, select, [role="slider"]):focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: 1px;
  }
  .loot {
    container: loot / inline-size;
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-0);
  }

  .strip {
    flex: none;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px 20px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .group {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .caption {
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .segments {
    display: flex;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .segments .btn {
    border: 0;
    border-radius: 0;
  }
  .segments .btn + .btn {
    border-left: 1px solid var(--line-1);
  }
  .fit-toggle {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-sm);
    color: var(--fg-1);
    white-space: nowrap;
  }
  .trigger-text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .save {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .save-status {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 420px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .save-status.ok {
    color: var(--ok);
  }
  .save-status.bad {
    color: var(--bad);
  }
  .file-name {
    display: flex;
    align-items: center;
    gap: 0;
  }
  .file-name input {
    flex: 1;
    min-width: 0;
    height: 100%;
    padding: 0;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--fg-0);
    font: inherit;
  }
  .file-name:focus-within {
    border-color: var(--focus);
  }
  .suffix {
    color: var(--fg-3);
  }
  .split {
    display: flex;
  }
  .split > .btn {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
  .split :global(.trigger) {
    width: 26px;
    justify-content: center;
    padding: 0;
    border-left: 0;
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }

  .fit-editor {
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: 10px;
  }
  .fit-class {
    display: flex;
    gap: 8px;
  }
  .fit-class .select {
    flex: 1;
  }
  .fit-editor h3 {
    margin: 6px 0 0;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-1);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .lede {
    margin: 0;
    font-size: var(--fs-sm);
    line-height: 1.45;
    color: var(--fg-2);
  }
  .save-settings {
    display: grid;
    gap: 12px;
  }
  .save-settings label,
  .folder {
    display: grid;
    gap: 6px;
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .folder .btn,
  .save-settings > .btn {
    justify-self: start;
  }
  .path {
    margin: 0;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--fg-2);
    overflow-wrap: anywhere;
  }

  .workspace {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 208px minmax(0, 1fr) 1px var(--inspector-width);
    overflow: hidden;
  }

  .sections {
    min-height: 0;
    overflow: auto;
    padding: 10px 8px;
    border-right: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .search {
    position: relative;
    display: flex;
    align-items: center;
    margin-bottom: 10px;
    color: var(--fg-3);
  }
  .search :global(svg) {
    position: absolute;
    left: 8px;
    pointer-events: none;
  }
  .search .input {
    width: 100%;
    padding-left: 26px;
  }
  .nav-group {
    display: grid;
    gap: 1px;
  }
  .nav-group.extra {
    margin-top: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--line-0);
  }
  .section {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    height: 30px;
    padding: 0 8px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .section:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .section.active {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .section-name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .count {
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .change-dot {
    flex: none;
    display: inline-block;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--focus);
  }

  .drop-bar {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
    padding: 8px 12px 8px 16px;
    border-bottom: 1px solid var(--line-0);
  }
  .found {
    flex: 1;
    min-height: 0;
    overflow: auto;
    background: var(--bg-0);
  }
  .item {
    padding-bottom: 10px;
    border-bottom: 1px solid var(--line-0);
  }
  .item-head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 44px;
    padding: 8px 8px 4px 16px;
  }
  .item-head h3 {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 600;
    color: var(--fg-0);
  }
  .item-class {
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .item-head .btn {
    margin-left: auto;
  }
  .place {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr) minmax(0, 0.9fr) 32px;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 42px;
    padding: 4px 8px 4px 16px;
    border: 0;
    background: transparent;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .place:hover {
    background: var(--bg-1);
  }
  .place.selected {
    background: var(--bg-2);
    box-shadow: inset 2px 0 0 var(--focus);
  }
  .place-label {
    min-width: 0;
  }
  .place-name small {
    display: block;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .place-when {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .place-when::first-letter {
    text-transform: uppercase;
  }
  .place-state {
    display: grid;
    place-items: center;
    color: var(--fg-2);
  }
  .place.hidden .place-state {
    color: var(--fg-4);
  }
  .found summary {
    padding: 6px 16px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .found summary:hover {
    color: var(--fg-0);
  }
  .found summary:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .show-in {
    justify-self: start;
    align-self: flex-start;
  }
  .tier-when {
    flex: 1 1 0;
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-xs);
    color: var(--fg-3);
    text-align: right;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tier-when::first-letter {
    text-transform: uppercase;
  }

  .tiers {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .list-head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 44px;
    padding: 0 12px 0 16px;
    border-bottom: 1px solid var(--line-0);
  }
  .list-head h2 {
    flex: 1;
    min-width: 0;
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
    color: var(--fg-0);
  }
  .tier-list,
  .rule-list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    background: var(--bg-0);
    outline: none;
  }
  .tier-list:focus-visible {
    box-shadow: inset 0 0 0 1px var(--focus);
  }
  .family {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 10px 16px 4px;
    font-size: var(--fs-xs);
    font-weight: 600;
    color: var(--fg-3);
    background: var(--bg-0);
  }
  .tier {
    display: grid;
    grid-template-columns: 152px minmax(0, 1fr) 40px 32px;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 3px 8px 3px 16px;
    border-bottom: 1px solid var(--line-0);
    cursor: var(--cursor-pointer, pointer);
  }
  .tier:hover {
    background: var(--bg-1);
  }
  .tier.selected {
    background: var(--bg-2);
    box-shadow: inset 2px 0 0 var(--focus);
  }
  .tier-name {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .tier.selected .tier-name {
    color: var(--fg-0);
  }
  .label-cell {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .drop {
    display: inline-block;
    max-width: 100%;
    overflow: hidden;
    font-family: "Fontin SmallCaps", var(--font-ui);
    line-height: 1.15;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .hidden .drop {
    opacity: 0.25;
    filter: grayscale(0.7);
  }
  .hidden .tier-name {
    color: var(--fg-3);
  }
  .fx-beam {
    flex: none;
    width: 3px;
    height: 16px;
    border-radius: 2px;
    background: var(--beam);
    box-shadow: 0 0 6px color-mix(in oklab, var(--beam) 60%, transparent);
  }
  .fx-icon {
    flex: none;
  }
  .item-count {
    text-align: right;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .eye {
    display: grid;
    place-items: center;
    width: 28px;
    height: 26px;
    padding: 0;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .eye:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .eye.off {
    color: var(--fg-4);
  }
  .eye:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .empty {
    margin: 0;
    padding: 24px 16px;
    font-size: var(--fs-sm);
    color: var(--fg-3);
  }

  .rule-list {
    display: grid;
    align-content: start;
  }
  .order {
    margin: 0;
    padding: 10px 16px 6px;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .rule-row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 40px;
    padding: 0 8px 0 16px;
    border-bottom: 1px solid var(--line-0);
  }
  .rule-number {
    flex: none;
    width: 18px;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .rule-main {
    flex: 1;
    min-width: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 12px;
    min-height: 38px;
    padding: 0 4px;
    border: 0;
    background: transparent;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .rule-main .drop {
    justify-self: start;
  }
  .rule-move {
    display: flex;
  }
  .rule-move .eye:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .undo {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 16px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .rule-row:hover {
    background: var(--bg-1);
  }
  .rule-row.selected {
    background: var(--bg-2);
    box-shadow: inset 2px 0 0 var(--focus);
  }
  .rule-name {
    font-size: var(--fs-sm);
  }
  .rule-action {
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }

  .resize {
    cursor: col-resize;
    touch-action: none;
    background: var(--line-0);
    position: relative;
  }
  .resize::after {
    content: "";
    position: absolute;
    inset: 0 -3px;
  }
  .resize:hover,
  .resize:focus-visible {
    background: var(--focus);
    outline: none;
  }

  .inspector {
    min-width: 0;
    min-height: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
    gap: 18px;
    padding: 14px 14px 24px;
    background: var(--bg-1);
  }
  .inspector > :global(*) {
    flex-shrink: 0;
  }
  .inspector h2 {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
    color: var(--fg-0);
  }
  .inspector-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }
  .family-name {
    color: var(--fg-2);
    font-weight: 500;
  }
  .items h3 {
    margin: 0 0 8px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-1);
  }
  .base-types {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .base-types span {
    padding: 2px 7px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .base-types .mark {
    border-color: var(--focus);
    color: var(--fg-0);
  }

  .credit {
    flex: none;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px 14px;
    min-height: 26px;
    padding: 4px 12px;
    border-top: 1px solid var(--line-0);
    background: var(--bg-1);
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .credit a {
    color: var(--fg-2);
    text-decoration: none;
  }
  .credit a:hover {
    color: var(--fg-0);
    text-decoration: underline;
  }
  .credit .end {
    margin-left: auto;
  }
  .credit .ok {
    color: var(--ok);
  }
  .credit .bad {
    color: var(--bad);
  }
  .credit .warn {
    color: var(--warn);
  }
  .link {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .link:hover {
    color: var(--fg-0);
    text-decoration: underline;
  }
  .error {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    color: var(--bad);
    font-size: var(--fs-sm);
  }
  .loading {
    margin: auto;
    font-size: var(--fs-sm);
    color: var(--fg-3);
  }
  .mobile-nav {
    display: none;
  }

  @container loot (max-width: 899px) {
    .workspace {
      grid-template-columns: 188px minmax(0, 1fr);
      grid-template-rows: auto auto;
      align-content: start;
      overflow: auto;
    }
    .sections {
      grid-row: 1 / 3;
      position: sticky;
      top: 0;
      align-self: start;
      max-height: var(--workspace-height);
    }
    .tiers {
      height: 440px;
    }
    .resize {
      display: none;
    }
    .inspector {
      grid-column: 2;
      overflow: visible;
      border-top: 1px solid var(--line-0);
    }
    .inspector::after {
      display: none;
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
      gap: 8px;
      padding: 8px 12px 0;
    }
    .mobile-nav .search {
      margin: 0;
    }
    .mobile-nav .select {
      width: 100%;
    }
    .inspector {
      grid-column: 1;
    }
    .save {
      margin-left: 0;
    }
    .tier {
      grid-template-columns: 76px minmax(0, 1fr) 32px;
    }
    .item-count {
      display: none;
    }
    .place {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1.2fr) 32px;
    }
    .place-when {
      grid-column: 1 / 3;
      grid-row: 2;
    }
    .place-when:empty,
    .tier-when {
      display: none;
    }
  }
</style>
