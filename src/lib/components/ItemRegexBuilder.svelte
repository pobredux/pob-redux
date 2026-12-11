<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import { scrollHint } from "$lib/scroll-hint";
  import { wheelX } from "$lib/wheel-x";
  import { engine, type CraftBase, type ItemRegexEquippedMod, type ItemRegexFamily, type ItemRegexPool } from "$lib/engine.svelte";
  import {
    compileItemRegexGroups,
    explainItemRegexTest,
    extractLineSpan,
    familyNumericBounds,
    type MagicModPick,
    type RareModPick,
    type RegexCompileOutput,
    type RegexFragmentDetail,
    type RegexPickGroup,
  } from "$lib/regex";
  import { copyText, hasPicks, regexes, type RegexDraft, type RegexTypePicks } from "$lib/state/regex.svelte";
  import SearchSelect from "./SearchSelect.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { itemTypeLabel } from "$lib/pob-labels";

  let {
    slot = null,
    itemId = null,
    draft = $bindable(),
    editing = $bindable(null),
    wide = $bindable(false),
    head,
  }: {
    slot?: string | null;
    itemId?: number | null;
    draft: RegexDraft;
    editing?: string | null;
    wide?: boolean;
    head?: Snippet<[ItemRegexPool | null]>;
  } = $props();

  let loading = $state(true);
  let error = $state<string | null>(null);
  let craftData = $state<{ types: string[]; bases: Record<string, CraftBase[]>; noRare: string[] } | null>(null);
  let pool = $state<ItemRegexPool | null>(null);
  let poolType = $state("");
  let otherPools = $state.raw<Record<string, ItemRegexPool>>({});
  const pendingPools = new Set<string>();
  let expandedMagic = $state<Record<string, boolean>>({});

  let search = $state("");
  let activeTag = $state<string>("all");
  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;
  let naming = $state<string | null>(null);

  let testerOpen = $state(false);
  let testText = $state("");

  let loadSeq = 0;

  function friendly(e: unknown) {
    return String(e)
      .split("\n")[0]
      .replace(/^EngineError: [a-z_]+: /, "")
      .replace(/^runtime error: /, "");
  }

  async function loadPool(opts: { type?: string; baseName?: string; sources?: string[] }, initial = false) {
    const seq = ++loadSeq;
    loading = true;
    error = null;
    const sources = opts.sources ?? draft.sources;
    try {
      const next = await engine.itemRegexPool({
        slot: slot ?? undefined,
        itemId: itemId ?? undefined,
        type: opts.type,
        baseName: opts.baseName,
        sources: sources.length > 0 ? sources : undefined,
      });
      if (seq !== loadSeq) return;
      pool = next;
      draft.type = next.itemType;
      poolType = next.itemType;
      draft.base = next.baseName;
      draft.sources = next.activeSources;
      if (initial) {
        draft.mode = next.magicOnly ? "magic" : "rare";
        if (next.equipped?.raw) testText = next.equipped.raw;
      } else {
        const validIds = new Set(next.families.map((f) => f.id));
        const keptRare: Record<string, RareModPick> = {};
        for (const [k, v] of Object.entries(draft.rarePicks)) {
          if (validIds.has(k)) keptRare[k] = v;
        }
        draft.rarePicks = keptRare;
        const keptMagic: Record<string, string[]> = {};
        for (const [k, v] of Object.entries(draft.magicPicks)) {
          if (validIds.has(k)) keptMagic[k] = v;
        }
        draft.magicPicks = keptMagic;
      }
    } catch (e) {
      if (seq === loadSeq) error = friendly(e);
    } finally {
      if (seq === loadSeq) loading = false;
    }
  }

  async function firstBase(bases: Promise<typeof craftData>) {
    const b = await bases;
    const type = b?.types[0];
    const base = type ? b?.bases[type]?.[0]?.name : undefined;
    if (type && base) await loadPool({ type, baseName: base }, true);
    else loading = false;
  }

  onMount(async () => {
    const bases = engine.craftBases(slot ?? undefined).catch(() => null);
    const [found] = await Promise.all([
      bases,
      draft.type && draft.base
        ? loadPool({ type: draft.type, baseName: draft.base, sources: draft.sources })
        : slot
          ? loadPool({}, true)
          : firstBase(bases),
    ]);
    if (found) {
      craftData = found;
      if (pool && !found.types.includes(draft.type) && found.types.length > 0) {
        for (const t of found.types) {
          if (found.bases[t]?.some((b) => b.name === pool?.baseName)) {
            draft.type = t;
            poolType = t;
            break;
          }
        }
      }
    }
  });

  const equippedByFamily = $derived.by(() => {
    const map = new Map<string, ItemRegexEquippedMod>();
    for (const mod of pool?.equipped?.mods ?? []) {
      if (mod.familyId && !map.has(mod.familyId)) map.set(mod.familyId, mod);
    }
    return map;
  });

  const seedableCount = $derived(equippedByFamily.size);

  const topTags = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const fam of pool?.families ?? []) {
      for (const tag of fam.tags) {
        if (!tag || tag === "default") continue;
        counts.set(tag, (counts.get(tag) ?? 0) + 1);
      }
    }
    return [...counts.entries()]
      .sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]))
      .slice(0, 8)
      .map(([tag]) => tag);
  });

  const hasImplicitPool = $derived((pool?.families ?? []).some((f) => f.affixType === "Implicit"));

  const filteredFamilies = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const loc = gameLocale.active;
    const list = (pool?.families ?? []).filter((fam) => {
      if (activeTag !== "all" && !fam.tags.includes(activeTag)) return false;
      if (!q) return true;
      if (fam.template.toLowerCase().includes(q)) return true;
      if (loc && loc.statLine(fam.template).toLowerCase().includes(q)) return true;
      if (fam.source.toLowerCase().includes(q)) return true;
      if (fam.tags.some((t) => t.toLowerCase().includes(q))) return true;
      if (fam.tiers.some((t) => t.affix.toLowerCase().includes(q))) return true;
      return false;
    });
    return {
      prefixes: list.filter((f) => f.affixType === "Prefix"),
      suffixes: list.filter((f) => f.affixType === "Suffix"),
      implicits: list.filter((f) => f.affixType === "Implicit"),
    };
  });

  const columns = $derived.by(() => {
    const cols = [
      { key: "prefixes", title: m.regex_prefixes(), list: filteredFamilies.prefixes },
      { key: "suffixes", title: m.regex_suffixes(), list: filteredFamilies.suffixes },
    ];
    if (draft.mode === "rare" && hasImplicitPool) {
      cols.push({ key: "implicits", title: m.regex_implicits(), list: filteredFamilies.implicits });
    }
    return cols;
  });

  $effect(() => {
    wide = columns.length === 3;
  });

  const parsedIlvl = $derived.by(() => {
    const n = draft.minIlvl;
    return n != null && Number.isFinite(n) && n >= 1 ? Math.min(100, Math.floor(n)) : null;
  });

  const poolKey = (t: Pick<RegexTypePicks, "type" | "base" | "sources">) => `${t.type}|${t.base}|${t.sources.join(",")}`;

  const magicList = (picks: Record<string, string[]>): MagicModPick[] =>
    Object.entries(picks)
      .filter(([, ids]) => ids.length > 0)
      .map(([familyId, tierModIds]) => ({ familyId, tierModIds }));

  $effect(() => {
    for (const o of draft.others) {
      const key = poolKey(o);
      if (otherPools[key] || pendingPools.has(key)) continue;
      pendingPools.add(key);
      engine
        .itemRegexPool({ type: o.type, baseName: o.base, sources: o.sources.length > 0 ? o.sources : undefined })
        .then((p) => (otherPools = { ...otherPools, [key]: p }))
        .catch(() => (draft.others = draft.others.filter((x) => poolKey(x) !== key)))
        .finally(() => pendingPools.delete(key));
    }
  });

  const groups = $derived.by((): RegexPickGroup[] => {
    const list: RegexPickGroup[] = [];
    if (pool && poolType === draft.type) {
      list.push({ key: draft.type, pool, rarePicks: Object.values(draft.rarePicks), magicPicks: magicList(draft.magicPicks) });
    }
    for (const o of draft.others) {
      const p = otherPools[poolKey(o)];
      if (p) list.push({ key: o.type, pool: p, rarePicks: Object.values(o.rarePicks), magicPicks: magicList(o.magicPicks) });
    }
    return list;
  });

  const pickedTypes = $derived(
    [draft, ...draft.others].filter((t) => Object.keys(draft.mode === "magic" ? t.magicPicks : t.rarePicks).length > 0).map((t) => t.type),
  );
  const crossType = $derived(pickedTypes.length > 1);
  const rareMatchMode = $derived(crossType ? "any" : draft.rareMatchMode);

  let lastCompiled: RegexCompileOutput | null = null;
  const compiled = $derived.by(() => {
    const switching = !!pool && poolType !== draft.type;
    const waiting = draft.others.some((o) => !otherPools[poolKey(o)]);
    if (switching || waiting || groups.length === 0) return lastCompiled;
    lastCompiled = compileItemRegexGroups({
      groups,
      mode: draft.mode,
      rareMatchMode: draft.rareMatchMode,
      magicRequireBoth: draft.magicRequireBoth,
      magicMatchOpenAffix: draft.magicMatchOpenAffix,
      minIlvl: parsedIlvl,
      includeBaseName: draft.includeBaseName,
      includeItemClass: draft.includeItemClass,
      rarityFilter: draft.rarityFilter,
      customText: draft.customText,
    });
    return lastCompiled;
  });

  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === (compiled?.query ?? ""));

  const testPool = $derived(pool && crossType ? { ...pool, families: groups.flatMap((g) => g.pool.families) } : pool);

  const testReport = $derived.by(() => {
    const q = compiled?.query ?? "";
    if (!testerOpen || !q.trim() || !testText.trim()) return null;
    return explainItemRegexTest(q, testText, testPool);
  });

  const fragmentByFamily = $derived.by(() => {
    const map = new Map<string, string>();
    for (const f of compiled?.fragments ?? []) if (f.group === draft.type) map.set(f.familyId, f.fragment);
    return map;
  });

  function toggleSource(sourceId: string) {
    const next = draft.sources.includes(sourceId) ? draft.sources.filter((s) => s !== sourceId) : [...draft.sources, sourceId];
    draft.sources = next;
    void loadPool({ type: draft.type || undefined, baseName: draft.base || undefined, sources: next });
  }

  function toggleRare(familyId: string, action: "include" | "exclude") {
    const cur = draft.rarePicks[familyId];
    const next = { ...draft.rarePicks };
    if (cur && cur.action === action) {
      delete next[familyId];
    } else {
      next[familyId] = {
        familyId,
        action,
        minTier: cur?.minTier ?? null,
        minValue: cur?.minValue ?? null,
      };
    }
    draft.rarePicks = next;
  }

  function setRareTier(familyId: string, raw: string) {
    const cur = draft.rarePicks[familyId];
    if (!cur) return;
    const tier = raw === "" ? null : Number(raw);
    draft.rarePicks = {
      ...draft.rarePicks,
      [familyId]: { ...cur, minTier: tier, minValue: null },
    };
  }

  function setRareMinVal(familyId: string, raw: string) {
    const cur = draft.rarePicks[familyId];
    if (!cur) return;
    const trimmed = raw.trim();
    const val = trimmed === "" ? null : Number(trimmed);
    draft.rarePicks = {
      ...draft.rarePicks,
      [familyId]: {
        ...cur,
        minValue: val != null && Number.isFinite(val) ? val : null,
      },
    };
  }

  function toggleMagicTier(familyId: string, modId: string) {
    const cur = draft.magicPicks[familyId] ?? [];
    const exists = cur.includes(modId);
    const nextIds = exists ? cur.filter((id) => id !== modId) : [...cur, modId];
    const next = { ...draft.magicPicks };
    if (nextIds.length === 0) delete next[familyId];
    else next[familyId] = nextIds;
    draft.magicPicks = next;
  }

  function setMagicTopTiers(fam: ItemRegexFamily, count: number) {
    const ids = fam.tiers.slice(0, count).map((t) => t.modId);
    const next = { ...draft.magicPicks };
    if (ids.length === 0) delete next[fam.id];
    else next[fam.id] = ids;
    draft.magicPicks = next;
  }

  function clearMagicFamily(familyId: string) {
    const next = { ...draft.magicPicks };
    delete next[familyId];
    draft.magicPicks = next;
  }

  function removeChip(f: RegexFragmentDetail) {
    if (f.group !== draft.type) {
      draft.others = draft.others.flatMap((o) => {
        if (o.type !== f.group) return [o];
        const next = { ...o, rarePicks: { ...o.rarePicks }, magicPicks: { ...o.magicPicks } };
        if (draft.mode === "magic") delete next.magicPicks[f.familyId];
        else delete next.rarePicks[f.familyId];
        return hasPicks(next) ? [next] : [];
      });
    } else if (draft.mode === "magic") {
      clearMagicFamily(f.familyId);
    } else {
      const next = { ...draft.rarePicks };
      delete next[f.familyId];
      draft.rarePicks = next;
    }
  }

  function seedFromEquipped() {
    if (!pool?.equipped) return;
    if (draft.mode === "rare") {
      const next: Record<string, RareModPick> = {};
      for (const [familyId, eq] of equippedByFamily) {
        next[familyId] = {
          familyId,
          action: "include",
          minTier: eq.tier ?? null,
          minValue: null,
        };
      }
      draft.rarePicks = next;
    } else {
      const next: Record<string, string[]> = {};
      for (const [familyId, eq] of equippedByFamily) {
        const fam = pool.families.find((f) => f.id === familyId);
        if (!fam || fam.affixType === "Implicit") continue;
        const count = eq.tier ? Math.min(fam.tiers.length, eq.tier) : 1;
        next[familyId] = fam.tiers.slice(0, count).map((t) => t.modId);
      }
      draft.magicPicks = next;
    }
  }

  function resetAll() {
    draft.rarePicks = {};
    draft.magicPicks = {};
    draft.others = [];
    draft.minIlvl = null;
    draft.includeBaseName = false;
    draft.includeItemClass = false;
    draft.rarityFilter = "none";
    draft.customText = "";
  }

  async function copyRegex() {
    const text = compiled?.query ?? "";
    if (!text) return;
    await copyText(text);
    copied = true;
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => (copied = false), 1400);
  }

  function save() {
    const query = compiled?.query ?? "";
    if (!query) return;
    if (entry) regexes.update(entry.id, { query, draft });
    else if (crossType) naming = pickedTypes.map(itemTypeLabel).join(" + ");
    else naming = gameLocale.base(draft.base) || draft.base;
  }

  function confirmSave() {
    const query = compiled?.query ?? "";
    if (naming === null || !query) return;
    editing = regexes.add(naming, query, draft);
    naming = null;
  }

  const focusSelect = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };

  async function pasteTestItem() {
    try {
      const clip = await readText();
      if (clip) testText = clip;
    } catch {
      const clip = await navigator.clipboard?.readText().catch(() => "");
      if (clip) testText = clip;
    }
  }

  function handleTypeChange(nextType: string) {
    if (nextType === draft.type) return;
    const others = draft.others.filter((o) => o.type !== draft.type && o.type !== nextType);
    if (draft.type && draft.base && hasPicks(draft)) {
      const stash: RegexTypePicks = {
        type: draft.type,
        base: draft.base,
        sources: [...draft.sources],
        rarePicks: draft.rarePicks,
        magicPicks: draft.magicPicks,
      };
      if (pool && poolType === draft.type) otherPools = { ...otherPools, [poolKey(stash)]: pool };
      others.push(stash);
    }
    const restored = draft.others.find((o) => o.type === nextType);
    draft.others = others;
    draft.type = nextType;
    draft.rarePicks = restored?.rarePicks ?? {};
    draft.magicPicks = restored?.magicPicks ?? {};
    const nextBase = restored?.base || craftData?.bases[nextType]?.[0]?.name || "";
    draft.base = nextBase;
    if (nextBase) void loadPool({ type: nextType, baseName: nextBase, sources: restored?.sources });
  }

  function handleBaseChange(nextBase: string) {
    draft.base = nextBase;
    if (draft.type && nextBase) void loadPool({ type: draft.type, baseName: nextBase });
  }

  function tierRangeSummary(fam: ItemRegexFamily): string {
    const b = familyNumericBounds(fam);
    if (!b) return `${fam.tiers.length}T`;
    if (b.min === b.max) return String(b.min);
    return `${b.min}–${b.max}`;
  }

  function tierOptionLabel(fam: ItemRegexFamily, tierIndex: number): string {
    const t = fam.tiers[tierIndex];
    const span = extractLineSpan(t.lines[0] ?? "");
    const suffix = tierIndex === 0 ? "" : "+";
    const rangeTxt = span ? (span.lo === span.hi ? ` (${span.lo})` : ` (${span.lo}+)`) : "";
    return `T${t.tier}${suffix}${rangeTxt} · i${t.level}`;
  }

  function singleTierValue(line: string): string {
    const span = extractLineSpan(line);
    if (!span) return "";
    return span.lo === span.hi ? String(span.lo) : `${span.lo}–${span.hi}`;
  }

  function formatTag(tag: string): string {
    return tag.replace(/_/g, " ");
  }
</script>

<div class="builder">
  {@render head?.(pool)}

  <div class="outbar">
    <div class="outrow">
      <input
        class="input mono outinput"
        class:over={compiled?.exceeded}
        readonly
        value={compiled?.query ?? ""}
        placeholder={m.regex_empty_output()}
        onclick={(e) => (e.currentTarget as HTMLInputElement).select()}
      />
      <span
        class="meter num"
        class:warn={(compiled?.length ?? 0) > 210 && !compiled?.exceeded}
        class:over={compiled?.exceeded}
      >
        {m.regex_char_count({ count: compiled?.length ?? 0, limit: compiled?.limit ?? 250 })}
      </span>
      <button class="btn sm primary" onclick={copyRegex} disabled={!compiled?.query}>
        {copied ? m.regex_copied() : m.regex_copy()}
      </button>
      <button class="btn sm" onclick={save} disabled={!compiled?.query || saved || naming !== null} title={saved ? m.regex_saved_title() : undefined}>
        {saved ? m.regex_saved() : m.regex_save()}
      </button>
      <button
        type="button"
        class="btn sm"
        class:active={testerOpen}
        onclick={() => (testerOpen = !testerOpen)}
      >
        {m.regex_test_toggle()}
      </button>
      <button
        class="btn sm ghost"
        onclick={resetAll}
        disabled={!compiled?.query && !hasPicks(draft) && draft.others.length === 0}
      >
        {m.regex_reset()}
      </button>
    </div>
    {#if naming !== null}
      <form
        class="namerow"
        onsubmit={(e) => {
          e.preventDefault();
          confirmSave();
        }}
      >
        <input
          class="input sm grow"
          bind:value={naming}
          aria-label={m.regex_save_name()}
          placeholder={m.regex_save_name()}
          {@attach focusSelect}
          onkeydown={(e) => {
            if (e.key !== "Escape") return;
            e.stopPropagation();
            naming = null;
          }}
        />
        <button class="btn sm primary" type="submit" disabled={!naming.trim()}>{m.regex_save()}</button>
        <button class="btn sm ghost" type="button" onclick={() => (naming = null)}>{m.common_cancel()}</button>
      </form>
    {/if}
    <div class="chips" {@attach wheelX}>
      {#each compiled?.warnings ?? [] as w}
        <span class="warn-txt">{w}</span>
      {/each}
      {#each compiled?.fragments ?? [] as f (f.group + ":" + f.familyId + ":" + f.action)}
        <span class="chip" class:excl={f.action === "exclude"} title={f.fragment}>
          <span class="chip-sign">{f.action === "exclude" ? "!" : "+"}</span>
          {#if crossType || f.group !== draft.type}
            <button type="button" class="chip-type" onclick={() => handleTypeChange(f.group)}>{itemTypeLabel(f.group)}</button>
          {/if}
          {#if f.source !== "Explicit"}<span class="chip-src">{f.source}</span>{/if}
          <span class="chip-lbl">{f.label}</span>
          <button class="chip-x" aria-label={m.common_remove()} onclick={() => removeChip(f)}>✕</button>
        </span>
      {/each}
    </div>
  </div>

  {#if testerOpen}
    <div class="tester">
      <div class="tleft">
        <div class="tacts">
          <button type="button" class="btn xs" onclick={pasteTestItem}>{m.regex_test_paste()}</button>
          {#if pool?.equipped?.raw}
            <button type="button" class="btn xs" onclick={() => (testText = pool?.equipped?.raw ?? "")}>
              {m.regex_test_equipped()}
            </button>
          {/if}
          {#if testText}
            <button type="button" class="btn xs ghost" onclick={() => (testText = "")}>{m.regex_test_clear()}</button>
          {/if}
        </div>
        <textarea
          class="textarea mono tbox"
          rows="6"
          bind:value={testText}
          placeholder={m.regex_test_placeholder()}
        ></textarea>
      </div>
      <div class="tright">
        {#if !testReport}
          <div class="dim small">{m.regex_test_empty()}</div>
        {:else}
          <div class="tstatus">
            <span class="verdict" class:ok={testReport.matched} class:no={!testReport.matched}>
              {testReport.matched ? m.regex_test_match() : m.regex_test_no_match()}
            </span>
            {#if testReport.augmentedCount > 0}
              <span class="dim tiny">{m.regex_test_simulated({ count: testReport.augmentedCount })}</span>
            {/if}
          </div>
          <div class="tblocks">
            {#each testReport.blocks as blk, bi (blk.raw + bi)}
              <span class="tblk mono" class:ok={blk.passed} class:no={!blk.passed}>
                {blk.passed ? "✓" : "✕"} {blk.raw}
              </span>
            {/each}
          </div>
          <div class="tlines scroll-hint" {@attach scrollHint}>
            {#each testReport.lines as line, li (li)}
              {#if line.text}
                <div
                  class="tline mono"
                  class:hit={line.matchedBy.length > 0 && line.excludedBy.length === 0}
                  class:excl={line.excludedBy.length > 0}
                >
                  {line.text}
                </div>
              {/if}
            {/each}
          </div>
        {/if}
      </div>
    </div>
  {/if}

  <div class="cfg">
    <div class="cfg-row">
      {#if craftData && craftData.types.length > 0}
        <div class="fld pick-type">
          <span class="flbl">{m.items_type()}</span>
          <SearchSelect
            value={draft.type}
            options={craftData.types.map((t) => ({ value: t, label: itemTypeLabel(t), search: t }))}
            label={m.items_type()}
            onchange={handleTypeChange}
          />
        </div>
        <div class="fld pick-base">
          <span class="flbl">{m.items_base()}</span>
          <SearchSelect
            value={draft.base}
            options={(craftData.bases[draft.type] ?? []).map((b) => ({
              value: b.name,
              label: gameLocale.base(b.name),
              search: b.name,
            }))}
            label={m.items_base()}
            onchange={handleBaseChange}
          />
        </div>
      {/if}

      <div class="seg" role="group" aria-label={m.regex_title()}>
        <button type="button" class:on={draft.mode === "rare"} onclick={() => (draft.mode = "rare")}>{m.regex_mode_rare()}</button>
        <button type="button" class:on={draft.mode === "magic"} onclick={() => (draft.mode = "magic")}>{m.regex_mode_magic()}</button>
      </div>

      {#if seedableCount > 0}
        <button
          type="button"
          class="btn sm"
          title={m.regex_seed_equipped_title()}
          onclick={seedFromEquipped}
        >
          {m.regex_seed_equipped({ count: seedableCount })}
        </button>
      {/if}
    </div>

    <div class="cfg-row sub">
      {#if draft.mode === "rare"}
        <div class="seg sm" title={crossType ? m.regex_cross_type_title() : undefined}>
          <button type="button" disabled={crossType} class:on={rareMatchMode === "all"} onclick={() => (draft.rareMatchMode = "all")}>{m.regex_match_all()}</button>
          <button type="button" disabled={crossType} class:on={rareMatchMode === "any"} onclick={() => (draft.rareMatchMode = "any")}>{m.regex_match_any()}</button>
          <button type="button" disabled={crossType} class:on={rareMatchMode === "prefix_and_suffix"} onclick={() => (draft.rareMatchMode = "prefix_and_suffix")}>{m.regex_match_both()}</button>
        </div>
      {:else}
        <label class="chk small" title={crossType ? m.regex_cross_type_title() : undefined}>
          <input
            type="checkbox"
            disabled={crossType}
            checked={!crossType && draft.magicRequireBoth}
            onchange={(e) => (draft.magicRequireBoth = e.currentTarget.checked)}
          />
          {m.regex_magic_both()}
        </label>
        <label class="chk small" title={crossType ? m.regex_cross_type_title() : undefined}>
          <input
            type="checkbox"
            disabled={crossType}
            checked={!crossType && draft.magicMatchOpenAffix}
            onchange={(e) => (draft.magicMatchOpenAffix = e.currentTarget.checked)}
          />
          {m.regex_magic_open()}
        </label>
      {/if}

      <span class="sep"></span>

      <label class="fld-inline">
        <span class="flbl">{m.regex_filter_ilvl()}</span>
        <input class="input sm num ilvl" type="number" min="1" max="100" placeholder="—" bind:value={draft.minIlvl} />
      </label>

      {#if draft.mode === "rare"}
        <label class="chk small" title={crossType ? m.regex_cross_type_title() : undefined}>
          <input
            type="checkbox"
            disabled={crossType}
            checked={!crossType && draft.includeBaseName}
            onchange={(e) => (draft.includeBaseName = e.currentTarget.checked)}
          />
          {m.regex_filter_base()}
        </label>
        <label class="chk small" title={crossType ? m.regex_cross_type_title() : undefined}>
          <input
            type="checkbox"
            disabled={crossType}
            checked={!crossType && draft.includeItemClass}
            onchange={(e) => (draft.includeItemClass = e.currentTarget.checked)}
          />
          {m.regex_filter_class()}
        </label>
      {/if}

      <label class="fld-inline">
        <span class="flbl">{m.regex_filter_rarity()}</span>
        <select class="select sm" bind:value={draft.rarityFilter}>
          <option value="none">{m.regex_rarity_any()}</option>
          <option value="normal">{m.items_rarity_normal()}</option>
          <option value="magic">{m.items_rarity_magic()}</option>
          <option value="rare">{m.items_rarity_rare()}</option>
        </select>
      </label>

      <input class="input sm extra" bind:value={draft.customText} placeholder={m.regex_custom_placeholder()} />
    </div>

    {#if pool && pool.availableSources.length > 0 && draft.mode === "rare"}
      <div class="sources-row">
        <span class="flbl">{m.regex_pools_label()}</span>
        <div class="tags">
          {#each pool.availableSources as src (src.id)}
            <button
              type="button"
              class="tag src"
              class:on={draft.sources.includes(src.id)}
              disabled={loading}
              onclick={() => toggleSource(src.id)}
            >
              {src.label}
            </button>
          {/each}
        </div>
      </div>
    {/if}

    {#if pool?.magicOnly && draft.mode === "magic"}
      <div class="dim small">{m.regex_magic_only_note()}</div>
    {/if}

    <div class="search-row">
      <input class="input sm grow" bind:value={search} placeholder={m.regex_search_placeholder()} />
      <div class="tags">
        <button type="button" class="tag" class:on={activeTag === "all"} onclick={() => (activeTag = "all")}>
          {m.regex_tag_all()}
        </button>
        {#each topTags as tag}
          <button type="button" class="tag" class:on={activeTag === tag} onclick={() => (activeTag = activeTag === tag ? "all" : tag)}>
            {formatTag(tag)}
          </button>
        {/each}
      </div>
    </div>
  </div>

  <div class="mbody">
    {#if error}
      <div class="err pad">{error}</div>
    {:else if loading && !pool}
      <div class="dim small pad">{m.regex_loading()}</div>
    {:else if pool}
      <div class="cols" style:grid-template-columns={`repeat(${columns.length}, minmax(0, 1fr))`}>
        {#each columns as col (col.key)}
          <div class="col">
            <div class="colhead">
              <span class="label">{col.title}</span>
              <span class="dim num">{col.list.length}</span>
            </div>
            <div class="list scroll-hint" {@attach scrollHint}>
              {#each col.list as fam (fam.id)}
                {@const eq = equippedByFamily.get(fam.id)}
                {#if draft.mode === "rare"}
                  {@const pick = draft.rarePicks[fam.id]}
                  {@const bounds = familyNumericBounds(fam)}
                  <div class="mrow" class:inc={pick?.action === "include"} class:exc={pick?.action === "exclude"}>
                    <div class="mtop">
                      <div class="mbtns">
                        <button
                          type="button"
                          class="actbtn add"
                          class:on={pick?.action === "include"}
                          title={m.regex_include_title()}
                          onclick={() => toggleRare(fam.id, "include")}
                        >+</button>
                        <button
                          type="button"
                          class="actbtn sub"
                          class:on={pick?.action === "exclude"}
                          title={m.regex_exclude_title()}
                          onclick={() => toggleRare(fam.id, "exclude")}
                        >−</button>
                      </div>
                      <button
                        type="button"
                        class="mtxt"
                        onclick={() => toggleRare(fam.id, "include")}
                      >
                        <span class="tmpl">{gameLocale.statLine(fam.template)}</span>
                        {#if fam.source !== "Explicit"}
                          <span class="srcbadge">{fam.source}</span>
                        {/if}
                        {#if eq}
                          <span class="eqbadge">
                            {eq.tier ? m.regex_equipped_tier({ tier: eq.tier }) : m.regex_equipped_badge()}
                          </span>
                        {/if}
                      </button>
                      <span class="mmeta num" title={fam.tiers.map((t) => `T${t.tier} ${t.affix}: ${t.lines.join(" / ")} (i${t.level})`).join("\n")}>
                        {tierRangeSummary(fam)}
                      </span>
                    </div>

                    {#if pick}
                      <div class="mctrl">
                        {#if bounds && fam.tiers.length > 1}
                          <select
                            class="select xs"
                            value={pick.minTier == null ? "" : String(pick.minTier)}
                            onchange={(e) => setRareTier(fam.id, (e.currentTarget as HTMLSelectElement).value)}
                          >
                            <option value="">{m.regex_any_tier()}</option>
                            {#each fam.tiers as t, ti (t.modId)}
                              <option value={String(t.tier)}>{tierOptionLabel(fam, ti)}</option>
                            {/each}
                          </select>
                        {/if}
                        {#if bounds}
                          <input
                            class="input xs num minval"
                            type="number"
                            step={bounds.hasDecimals ? "0.1" : "1"}
                            placeholder={m.regex_min_placeholder()}
                            value={pick.minValue ?? ""}
                            oninput={(e) => setRareMinVal(fam.id, (e.currentTarget as HTMLInputElement).value)}
                          />
                        {/if}
                        {#if fragmentByFamily.get(fam.id)}
                          <span class="frag mono" title={fragmentByFamily.get(fam.id)}>
                            {fragmentByFamily.get(fam.id)}
                          </span>
                        {/if}
                      </div>
                    {/if}
                  </div>
                {:else}
                  {@const pickedIds = draft.magicPicks[fam.id] ?? []}
                  {@const isOpen = expandedMagic[fam.id] ?? pickedIds.length > 0}
                  <div class="mrow" class:inc={pickedIds.length > 0}>
                    <div class="mtop">
                      <button
                        type="button"
                        class="mtxt"
                        onclick={() => (expandedMagic = { ...expandedMagic, [fam.id]: !isOpen })}
                      >
                        <span class="chev">{isOpen ? "▾" : "▸"}</span>
                        <span class="tmpl">{gameLocale.statLine(fam.template)}</span>
                        {#if fam.source !== "Explicit"}
                          <span class="srcbadge">{fam.source}</span>
                        {/if}
                        {#if eq}
                          <span class="eqbadge">
                            {eq.tier ? m.regex_equipped_tier({ tier: eq.tier }) : m.regex_equipped_badge()}
                          </span>
                        {/if}
                      </button>
                      <div class="mquick">
                        <button type="button" class="qbtn" onclick={() => setMagicTopTiers(fam, 1)}>T1</button>
                        {#if fam.tiers.length >= 2}
                          <button type="button" class="qbtn" onclick={() => setMagicTopTiers(fam, 2)}>T2+</button>
                        {/if}
                        <button type="button" class="qbtn" onclick={() => setMagicTopTiers(fam, fam.tiers.length)}>{m.regex_tiers_all()}</button>
                        {#if pickedIds.length > 0}
                          <button type="button" class="qbtn clr" onclick={() => clearMagicFamily(fam.id)}>{m.regex_tiers_clear()}</button>
                        {/if}
                      </div>
                    </div>
                    {#if isOpen}
                      <div class="tiers">
                        {#each fam.tiers as t (t.modId)}
                          <label class="trow">
                            <input
                              type="checkbox"
                              checked={pickedIds.includes(t.modId)}
                              onchange={() => toggleMagicTier(fam.id, t.modId)}
                            />
                            <span class="tnum num">T{t.tier}</span>
                            <span class="taffix">{t.affix || t.modId}</span>
                            <span class="tval num">{singleTierValue(t.lines[0] ?? "")}</span>
                            <span class="tilvl dim num">i{t.level}</span>
                          </label>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/if}
              {:else}
                <div class="dim small pad">{m.regex_no_mods()}</div>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .builder {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .outbar {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-0);
  }
  .outrow,
  .namerow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .outinput {
    flex: 1;
    min-width: 0;
    height: 28px;
    font-size: var(--fs-xs);
    color: var(--fg-0);
  }
  .outinput.over {
    border-color: var(--bad);
  }
  .btn.active {
    background: var(--bg-3);
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .btn.xs {
    height: 22px;
    padding: 0 7px;
    font-size: var(--fs-xs);
  }
  .meter {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
  }
  .meter.warn {
    color: var(--warn);
  }
  .meter.over {
    color: var(--bad);
    font-weight: 600;
  }
  .warn-txt {
    flex-shrink: 0;
    font-size: var(--fs-xs);
    color: var(--bad);
    white-space: nowrap;
  }
  .chips {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    overflow-x: auto;
    overflow-y: hidden;
  }
  .chip {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 6px;
    font-size: var(--fs-xs);
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    color: var(--fg-1);
    max-width: 300px;
  }
  .chip.excl {
    border-color: var(--bad);
    color: var(--bad);
  }
  .chip-sign {
    font-family: var(--font-mono);
    font-weight: 600;
  }
  .chip-src {
    font-size: 10px;
    padding: 0 3px;
    border-radius: var(--r-1);
    background: var(--bg-3);
    color: var(--fg-2);
    flex-shrink: 0;
  }
  .chip-type {
    flex-shrink: 0;
    font-size: 10px;
    padding: 0 4px;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: var(--bg-0);
    color: var(--fg-1);
    cursor: pointer;
  }
  .chip-type:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .chip-lbl {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip-x {
    background: transparent;
    border: 0;
    color: inherit;
    opacity: 0.7;
    padding: 0 1px;
    cursor: pointer;
    font-size: 10px;
  }
  .chip-x:hover {
    opacity: 1;
  }

  .tester {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-0);
    max-height: 210px;
  }
  .tleft,
  .tright {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    min-height: 0;
  }
  .tacts {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .tbox {
    flex: 1;
    resize: none;
    font-size: 11px;
    line-height: 1.35;
    min-height: 120px;
  }
  .tstatus {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .verdict {
    font-size: var(--fs-xs);
    font-weight: 600;
    padding: 1px 7px;
    border-radius: var(--r-1);
  }
  .verdict.ok {
    background: color-mix(in srgb, var(--ok) 18%, var(--bg-1));
    color: var(--ok);
    border: 1px solid color-mix(in srgb, var(--ok) 45%, transparent);
  }
  .verdict.no {
    background: color-mix(in srgb, var(--bad) 18%, var(--bg-1));
    color: var(--bad);
    border: 1px solid color-mix(in srgb, var(--bad) 45%, transparent);
  }
  .tiny {
    font-size: 10px;
  }
  .tblocks {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .tblk {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
  }
  .tblk.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 40%, var(--line-1));
  }
  .tblk.no {
    color: var(--bad);
    border-color: color-mix(in srgb, var(--bad) 40%, var(--line-1));
  }
  .tlines {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    border: 1px solid var(--line-0);
    border-radius: var(--r-1);
    background: var(--bg-1);
    padding: 4px 6px;
  }
  .tline {
    font-size: 11px;
    line-height: 1.4;
    color: var(--fg-2);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .tline.hit {
    color: var(--ok);
  }
  .tline.excl {
    color: var(--bad);
    text-decoration: line-through;
  }

  .cfg {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .cfg-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .cfg-row.sub {
    gap: 10px;
  }
  .sources-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .fld {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .pick-type {
    width: 205px;
  }
  .pick-base {
    width: 225px;
  }
  .fld-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .flbl {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
  }
  .ilvl {
    width: 58px;
  }
  .extra {
    flex: 1;
    min-width: 150px;
  }
  .sep {
    width: 1px;
    height: 16px;
    background: var(--line-1);
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .seg button {
    padding: 3px 9px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--line-1);
    cursor: pointer;
  }
  .seg.sm button {
    padding: 2px 7px;
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button.on {
    color: var(--fg-0);
    background: var(--bg-3);
  }
  .chk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-1);
    cursor: pointer;
  }
  .seg button:disabled,
  .chk:has(input:disabled) {
    cursor: default;
  }
  .seg button:disabled:not(.on),
  .chk:has(input:disabled) {
    opacity: var(--fade-off);
  }
  .search-row {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .grow {
    flex: 1;
    min-width: 190px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .tag {
    padding: 2px 7px;
    font-size: var(--fs-xs);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: pointer;
    text-transform: capitalize;
  }
  .tag.src {
    text-transform: none;
  }
  .tag:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .tag.on {
    color: var(--fg-0);
    background: var(--bg-3);
    border-color: var(--fg-3);
  }
  .tag:disabled {
    opacity: var(--fade-off);
  }

  .mbody {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .cols {
    flex: 1;
    min-height: 0;
    display: grid;
  }
  .col {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--line-0);
  }
  .col:last-child {
    border-right: 0;
  }
  .colhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .mrow {
    padding: 5px 8px;
    border-bottom: 1px solid var(--line-0);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .mrow.inc {
    background: var(--bg-2);
  }
  .mrow.exc {
    background: color-mix(in srgb, var(--bad) 10%, var(--bg-1));
  }
  .mtop {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .mbtns {
    display: inline-flex;
    gap: 2px;
    flex-shrink: 0;
  }
  .actbtn {
    width: 20px;
    height: 20px;
    padding: 0;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: transparent;
    color: var(--fg-2);
    font-size: 12px;
    line-height: 1;
    cursor: pointer;
  }
  .actbtn:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .actbtn.add.on {
    background: var(--ok);
    border-color: var(--ok);
    color: var(--bg-0);
    font-weight: 700;
  }
  .actbtn.sub.on {
    background: var(--bad);
    border-color: var(--bad);
    color: var(--bg-0);
    font-weight: 700;
  }
  .mtxt {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 5px;
    text-align: left;
    background: transparent;
    border: 0;
    padding: 0;
    color: var(--fg-1);
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .mtxt:hover {
    color: var(--fg-0);
  }
  .tmpl {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chev {
    color: var(--fg-3);
    width: 10px;
    flex-shrink: 0;
  }
  .srcbadge {
    flex-shrink: 0;
    font-size: 10px;
    padding: 0 4px;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    color: var(--fg-2);
    background: var(--bg-0);
  }
  .eqbadge {
    flex-shrink: 0;
    font-size: 10px;
    padding: 0 4px;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: var(--bg-3);
    color: var(--fg-1);
  }
  .mmeta {
    flex-shrink: 0;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .mctrl {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-left: 48px;
    flex-wrap: wrap;
  }
  .select.xs,
  .input.xs {
    height: 22px;
    font-size: var(--fs-xs);
    padding: 0 5px;
  }
  .minval {
    width: 62px;
  }
  .frag {
    font-size: 11px;
    color: var(--fg-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 190px;
  }
  .mquick {
    display: inline-flex;
    gap: 3px;
    flex-shrink: 0;
  }
  .qbtn {
    padding: 1px 5px;
    font-size: 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: pointer;
  }
  .qbtn:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .qbtn.clr {
    color: var(--bad);
  }
  .tiers {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-left: 16px;
  }
  .trow {
    display: grid;
    grid-template-columns: auto 26px minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    cursor: pointer;
  }
  .tnum {
    color: var(--fg-2);
  }
  .taffix {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tval {
    color: var(--fg-2);
  }
  .tilvl {
    font-size: 10px;
  }
  .pad {
    padding: 12px;
  }
  .err {
    color: var(--bad);
    font-size: var(--fs-sm);
  }
</style>
