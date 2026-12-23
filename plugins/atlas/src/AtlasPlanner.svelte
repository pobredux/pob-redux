<script lang="ts">
  import { confirm } from "@tauri-apps/plugin-dialog";
  import {
    Icon,
    Kbd,
    MoreMenu,
    TreeCanvas,
    isTextField,
    keycaps,
    m,
    modKey,
    moduleScope,
    osKeys,
    pluginHost,
    scrollHint,
    writeClipboard,
    type MenuItem,
    type TreeLayers,
  } from "$lib/plugin-api";
  import { Planner, emptyPlan, type Atlas, type Plan } from "./planner.svelte";
  import { below, clusterOf, graphOf, marks, nodes, preview } from "./scene";
  import { MAX_NOTES, MAX_TEXT, decodePlan, encodePlan } from "./share";
  import { effectLines, matches } from "./summary";
  import type { AtlasNode } from "./types";

  type PlanSummary = { id: string; title: string; steps: number; modified: number };
  const UNPLANNED = ["show", "fade", "hide"] as const;
  type UnplannedMode = (typeof UNPLANNED)[number];
  const UNPLANNED_ALPHA: Record<UnplannedMode, number> = { show: 1, fade: 0.25, hide: 0 };
  const UNPLANNED_LABEL: Record<UnplannedMode, () => string> = { show: m.tree_unalloc_show, fade: m.tree_unalloc_fade, hide: m.tree_unalloc_hide };
  const UNPLANNED_KEY = "pobredux:atlas:unalloc";
  type PlanFile = { plan: Plan };

  let { atlas, host }: { atlas: Atlas; host: ReturnType<typeof pluginHost> } = $props();

  const NONE = new Set<number>();
  const scope = moduleScope();
  const data = $derived(atlas.data);
  const game = $derived(data.game);
  const planner = $derived(new Planner(atlas));
  const graph = $derived(graphOf(atlas));
  const lastKey = $derived(`pobredux:atlas:last:${game}`);

  let root = $state<HTMLDivElement>();
  let canvas = $state<ReturnType<typeof TreeCanvas>>();
  let searchEl = $state<HTMLInputElement>();
  let hovered = $state<number | null>(null);
  let query = $state("");
  let matchAt = 0;
  let colors = $state({ focus: "#6ea8ff", bad: "#f06a6a", lock: "#ffffff" });

  let id = $state(newId());
  let saved = $state(false);
  let savedJson = JSON.stringify(emptyPlan());
  let plans = $state<PlanSummary[]>([]);
  let status = $state<{ text: string; bad: boolean } | null>(null);
  let renaming = $state(false);
  let renameDraft = $state("");
  let codeOpen = $state(false);
  let codeText = $state("");
  let codeError = $state<string | null>(null);
  let mouse = { x: 0, y: 0 };
  let altHeld = false;
  let picker = $state<{ id: number; x: number; y: number } | null>(null);
  let treeW = $state(0);
  let treeH = $state(0);
  let pickW = $state(0);
  let pickH = $state(0);
  let content = $state<string | null>(null);
  let unplanned = $state<UnplannedMode>(readUnplanned());

  const timeline = $derived(planner.points === null);
  const used = $derived(planner.steps.length);
  const found = $derived(matches(atlas, query));
  const foundPlanned = $derived([...found].filter((f) => planner.planned.has(f)));
  const foundLocked = $derived(planner.allLocked(foundPlanned));
  const cluster = $derived(content ? clusterOf(atlas, content) : NONE);
  const lit = $derived(cluster.size ? new Set([...found, ...cluster]) : found);
  const rest = $derived({ alpha: UNPLANNED_ALPHA[unplanned], keep: lit });
  const click = $derived(hovered === null ? null : planner.click(hovered));
  const base = $derived(below(planner, rest));
  const drawn = $derived(nodes(planner, rest));
  const shown = $derived(click ? preview(planner, click.ids, click.mode) : { edges: null, nodes: null });
  const ringed = $derived(
    marks(atlas, { matches: lit, locked: planner.locked, hovered, warn: click && click.mode !== "take" ? click.ids : NONE, accent: colors.focus, bad: colors.bad, lock: colors.lock }),
  );
  const layers: TreeLayers = $derived({ below: base, hoverBelow: shown.edges, nodes: drawn, hoverNodes: shown.nodes, marks: ringed });
  const effects = $derived(effectLines(atlas, planner.steps.slice(0, planner.cursor), planner.choices));
  const choiceNodes = $derived(planner.steps.map((s) => atlas.byId.get(s)).filter((n): n is AtlasNode => !!n?.choices?.length));
  const pickNode = $derived(picker ? atlas.byId.get(picker.id) : undefined);
  const pickClick = $derived(picker && !planner.planned.has(picker.id) ? planner.click(picker.id) : null);
  const pickLeft = $derived(picker ? Math.max(0, Math.min(picker.x + 16, treeW - pickW - 8)) : 0);
  const pickTop = $derived(picker ? (picker.y + 16 + pickH > treeH - 8 ? Math.max(0, picker.y - 12 - pickH) : picker.y + 16) : 0);
  const lastTaken = $derived(planner.cursor > 0 ? atlas.byId.get(planner.steps[planner.cursor - 1])?.name : null);
  const titleOf = (title: string) => title || m.atlas_untitled();
  const options = $derived([
    ...(saved ? [] : [{ id, label: titleOf(planner.title) }]),
    ...plans.map((p) => (p.id === id ? { id, label: `${titleOf(planner.title)} (${used})` } : { id: p.id, label: `${titleOf(p.title)} (${p.steps})` })),
  ]);

  function newId() {
    return Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
  }

  const sheetUrl = (name: string) => {
    const file = data.sheets[name]?.file;
    return file ? host.file(file) : null;
  };

  const kindLabel = (n: AtlasNode) =>
    n.kind === "mastery"
      ? m.atlas_kind_mastery()
      : n.kind === "keystone" ? m.atlas_kind_keystone() : n.kind === "notable" ? m.atlas_kind_notable() : n.kind === "wormhole" ? m.atlas_kind_wormhole() : m.atlas_kind_normal();

  const message = (e: unknown) => (e instanceof Error ? e.message : String(e));

  async function refresh() {
    try {
      plans = await host.invoke<PlanSummary[]>("list");
    } catch (e) {
      status = { text: m.atlas_save_failed({ error: message(e) }), bad: true };
    }
  }

  async function save(target: string, plan: Plan, json: string) {
    try {
      await host.invoke("save", { id: target, patch: data.patch, code: encodePlan(game, data.patch, plan), plan });
      if (target === id) {
        savedJson = json;
        saved = true;
      }
      localStorage.setItem(lastKey, target);
      if (status?.bad) status = null;
      await refresh();
    } catch (e) {
      status = { text: m.atlas_save_failed({ error: message(e) }), bad: true };
    }
  }

  function show(plan: Plan, planId: string, isSaved: boolean) {
    hovered = null;
    renaming = false;
    planner.load(plan);
    id = planId;
    saved = isSaved;
    savedJson = isSaved ? JSON.stringify(planner.plan()) : JSON.stringify(emptyPlan());
  }

  async function openPlan(planId: string) {
    try {
      const file = await host.invoke<PlanFile>("load", { id: planId });
      show(file.plan, planId, true);
      status = null;
      localStorage.setItem(lastKey, planId);
    } catch (e) {
      status = { text: message(e), bad: true };
    }
  }

  function newPlan() {
    show(emptyPlan(), newId(), false);
    status = null;
  }

  async function deletePlan() {
    if (!(await confirm(m.atlas_delete_confirm({ title: titleOf(planner.title) }), { kind: "warning" }))) return;
    try {
      await host.invoke("delete", { id });
      await refresh();
      if (plans.length) await openPlan(plans[0].id);
      else newPlan();
    } catch (e) {
      status = { text: message(e), bad: true };
    }
  }

  async function share() {
    try {
      await writeClipboard(encodePlan(game, data.patch, planner.plan()));
      status = { text: m.atlas_copied(), bad: false };
    } catch (e) {
      status = { text: message(e), bad: true };
    }
  }

  function openCode(text: string): string | null {
    const d = decodePlan(text);
    if (d === "bad") return m.atlas_code_bad();
    if (d === "version") return m.atlas_code_version();
    if (d.game !== game) return m.atlas_code_game({ game: d.game === "poe1" ? "PoE1" : "PoE2" });
    show(d.plan, newId(), false);
    status = planner.steps.length < new Set(d.plan.steps).size ? { text: m.atlas_code_patch({ patch: d.patch }), bad: false } : null;
    return null;
  }

  function submitCode() {
    codeError = openCode(codeText);
    if (codeError) return;
    codeOpen = false;
    codeText = "";
  }

  function optimise() {
    const points = planner.optimise();
    status = { text: points ? m.atlas_optimised({ count: points }) : m.atlas_optimal(), bad: false };
  }

  function startRename() {
    renameDraft = planner.title;
    renaming = true;
  }

  function commitRename() {
    if (!renaming) return;
    planner.title = renameDraft.trim().slice(0, MAX_TEXT);
    renaming = false;
  }

  function jump() {
    if (!found.size) return;
    const list = [...found];
    canvas?.focus(list[matchAt++ % list.length]);
  }

  function openPicker() {
    const n = hovered === null ? undefined : atlas.byId.get(hovered);
    if (!n?.choices?.length) return false;
    if (picker?.id !== n.id) picker = { id: n.id, x: mouse.x, y: mouse.y };
    return true;
  }

  function trackPointer(el: HTMLElement) {
    const move = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      mouse = { x: e.clientX - r.left, y: e.clientY - r.top };
      altHeld = e.altKey;
    };
    el.addEventListener("pointermove", move);
    return () => el.removeEventListener("pointermove", move);
  }

  function readUnplanned(): UnplannedMode {
    const v = localStorage.getItem(UNPLANNED_KEY);
    return (UNPLANNED as readonly string[]).includes(v ?? "") ? (v as UnplannedMode) : "show";
  }

  function setUnplanned(mode: UnplannedMode) {
    unplanned = mode;
    localStorage.setItem(UNPLANNED_KEY, mode);
  }

  function hidden(nid: number) {
    if (unplanned !== "hide" || planner.inTree.has(nid) || lit.has(nid)) return false;
    const n = atlas.byId.get(nid);
    if (n?.kind !== "mastery") return true;
    for (const id of planner.taken) if (atlas.byId.get(id)?.group === n.group) return false;
    return true;
  }

  function setHovered(v: number | null) {
    hovered = v !== null && hidden(v) ? null : v;
    if (altHeld) openPicker();
  }

  function onNode(nid: number, e: PointerEvent) {
    if (hidden(nid)) return;
    const n = atlas.byId.get(nid);
    if (n?.kind === "mastery") content = content === n.name ? null : n.name;
    else if (e.shiftKey) planner.toggleLock(nid);
    else planner.toggle(nid);
  }

  function releaseAlt() {
    altHeld = false;
    picker = null;
  }

  function pickOption(effect: number) {
    if (!picker) return;
    planner.pick(picker.id, effect);
    picker = null;
  }

  function onkeydown(e: KeyboardEvent) {
    if (!scope.owns()) return;
    if (e.key === "Alt") {
      altHeld = true;
      if (openPicker()) e.preventDefault();
      return;
    }
    if (e.key === "Escape" && picker) {
      picker = null;
      e.preventDefault();
      return;
    }
    if (e.key === "Escape" && content && !isTextField(e.target)) {
      content = null;
      e.preventDefault();
      return;
    }
    if (isTextField(e.target)) return;
    const key = e.key.toLowerCase();
    if (modKey(e) && !e.altKey && (key === "y" || (key === "z" && e.shiftKey))) planner.redo();
    else if (modKey(e) && !e.altKey && key === "z") planner.undo();
    else if (modKey(e) && !e.altKey && key === "f") searchEl?.focus();
    else if (e.ctrlKey || e.metaKey || e.altKey) return;
    else if (key === "f") canvas?.fit();
    else if (key === "u") setUnplanned(UNPLANNED[(UNPLANNED.indexOf(unplanned) + 1) % UNPLANNED.length]);
    else if (key === "/") searchEl?.focus();
    else return;
    e.preventDefault();
  }

  function onpaste(e: ClipboardEvent) {
    if (!scope.owns() || isTextField(e.target)) return;
    const text = e.clipboardData?.getData("text")?.trim() ?? "";
    if (!text) return;
    const looksLikeCode = /^A[12]/.test(text) || text.includes("code=");
    const error = decodePlan(text) === "bad" && !looksLikeCode ? null : openCode(text);
    if (error) status = { text: error, bad: true };
    e.preventDefault();
  }

  const planMenu: MenuItem[] = $derived([
    { label: m.atlas_new(), onclick: newPlan },
    { label: m.common_rename(), onclick: startRename },
    { label: m.atlas_delete(), onclick: () => void deletePlan(), danger: true, separator: true, disabled: !saved },
  ]);

  const linkMenu: MenuItem[] = $derived([
    { label: m.atlas_share(), onclick: () => void share(), disabled: !used },
    { label: m.atlas_open_code(), onclick: () => ((codeOpen = true), (codeError = null)) },
  ]);

  $effect(() => {
    if (!root) return;
    const style = getComputedStyle(root);
    colors = { focus: style.getPropertyValue("--focus").trim() || colors.focus, bad: style.getPropertyValue("--bad").trim() || colors.bad, lock: style.getPropertyValue("--fg-0").trim() || colors.lock };
  });

  $effect(() => {
    void (async () => {
      await refresh();
      const last = localStorage.getItem(lastKey);
      if (last && plans.some((p) => p.id === last)) await openPlan(last);
    })();
  });

  $effect(() => {
    const plan = planner.plan();
    const target = id;
    const json = JSON.stringify(plan);
    if (json === savedJson) return;
    if (!saved && !plan.steps.length && !plan.title && !plan.notes && !plan.milestones.length) return;
    const t = setTimeout(() => void save(target, plan, json), 400);
    return () => clearTimeout(t);
  });

  $effect(() => {
    if (status && !status.bad) {
      const t = setTimeout(() => (status = null), 4000);
      return () => clearTimeout(t);
    }
  });
</script>

<svelte:window {onkeydown} onkeyup={(e) => e.key === "Alt" && releaseAlt()} onblur={releaseAlt} {onpaste} />

{#snippet tooltip(nid: number)}
  {const n = $derived(atlas.byId.get(nid))}
  {#if n}
    <div class="tip">
      <div class="tip-head">
        <span class="tip-name">{n.name}</span>
        <span class="tip-kind">{kindLabel(n)}</span>
      </div>
      {#if n.kind === "mastery"}
        <p class="tip-hint">{content === n.name ? m.atlas_tip_cluster_clear() : m.atlas_tip_cluster({ name: n.name })}</p>
      {:else if n.choices?.length}
        {#each n.stats as line, i (i)}
          <p class="tip-lead">{line}</p>
        {/each}
        <ul class="tip-choices">
          {#each n.choices as c (c.id)}
            <li class={{ chosen: planner.choices[nid] === c.id }}>{#each c.stats as line, i (i)}<span class="line">{line}</span>{/each}</li>
          {/each}
        </ul>
        <p class="tip-hint">{m.atlas_tip_choose({ key: keycaps("Alt")[0] })}</p>
      {:else}
        <ul class="tip-stats">
          {#each n.stats as line, i (i)}
            <li>{line}</li>
          {/each}
        </ul>
      {/if}
      {#if n.reminder?.length}
        <p class="tip-reminder">{n.reminder.join(" ")}</p>
      {/if}
      {#if n.flavour?.length}
        <p class="tip-flavour">{n.flavour.join(" ")}</p>
      {/if}
      {#if hovered === nid && click}
        <p class={["tip-act", { bad: click.mode !== "take" }]}>
          <span>
            {#if click.mode === "take"}
              {m.atlas_tip_take({ count: click.ids.size })}
            {:else if click.mode === "blocked"}
              {m.atlas_tip_blocked()}
            {:else}
              {m.atlas_tip_refund({ count: click.ids.size })}
            {/if}
          </span>
          {#if timeline && planner.index.has(nid)}
            <span class="num">{m.atlas_tip_step({ at: planner.index.get(nid)! + 1 })}</span>
          {/if}
        </p>
        {#if click.mode !== "blocked"}
          <p class="tip-hint">
            {planner.locked.has(nid) ? m.atlas_tip_unlock({ keys: `${keycaps("Shift")[0]}+` }) : m.atlas_tip_lock({ keys: `${keycaps("Shift")[0]}+` })}
          </p>
        {/if}
      {/if}
    </div>
  {/if}
{/snippet}

<div class="atlas" bind:this={root}>
  <div class="bar">
    <div class="group">
      {#if renaming}
        <input
          class="input plan"
          bind:value={renameDraft}
          maxlength={MAX_TEXT}
          placeholder={m.atlas_untitled()}
          aria-label={m.common_rename()}
          autocomplete="off"
          onblur={commitRename}
          onkeydown={(e) => {
            if (e.key === "Enter") e.currentTarget.blur();
            if (e.key === "Escape") renaming = false;
          }}
          {@attach (el) => {
            (el as HTMLInputElement).focus();
            (el as HTMLInputElement).select();
          }}
        />
      {:else}
        <select class="select plan" value={id} aria-label={m.atlas_plans()} onchange={(e) => e.currentTarget.value !== id && void openPlan(e.currentTarget.value)}>
          {#each options as o (o.id)}
            <option value={o.id}>{o.label}</option>
          {/each}
        </select>
      {/if}
      <MoreMenu label={m.atlas_more()} items={planMenu} />
    </div>

    <span class={["pts num", { full: planner.points !== null && used >= planner.points }]}>
      {planner.points !== null ? m.atlas_points({ used, total: planner.points }) : m.atlas_passives({ count: used })}
    </span>

    <div class="group">
      <span class="hinted">
        <input
          class="input search"
          bind:this={searchEl}
          bind:value={query}
          placeholder={m.atlas_search()}
          aria-label={m.atlas_search()}
          autocomplete="off"
          spellcheck="false"
          onkeydown={(e) => {
            if (e.key === "Enter") jump();
            if (e.key === "Escape") query = "";
          }}
        />
        {#if !query}<Kbd keys="Mod+F" hint />{/if}
      </span>
      {#if found.size}<span class="dim num">{m.atlas_matches({ count: found.size })}</span>{/if}
      {#if foundPlanned.length}
        <button
          class={["btn sm ghost icon", { on: foundLocked }]}
          aria-pressed={foundLocked}
          title={m.atlas_lock_matches_title()}
          aria-label={m.atlas_lock_matches()}
          onclick={() => planner.lockAll(foundPlanned)}
        >
          <Icon name="lock-simple" size={14} />
        </button>
      {/if}
      <select class="select sm" value={unplanned} onchange={(e) => setUnplanned(e.currentTarget.value as UnplannedMode)} title={m.atlas_unalloc_title()} aria-label={m.atlas_unalloc_title()}>
        {#each UNPLANNED as v (v)}
          <option value={v}>{UNPLANNED_LABEL[v]()}</option>
        {/each}
      </select>
      <button class="btn sm ghost icon" onclick={() => canvas?.fit()} title={m.tree_fit_title()} aria-label={m.tree_fit()}><Icon name="corners-out" size={14} /></button>
      <span class="vr"></span>
      <button class="btn sm ghost icon" onclick={() => planner.undo()} disabled={!planner.canUndo} title={osKeys(m.tree_undo_title())} aria-label={m.tree_undo()}>
        <Icon name="arrow-counter-clockwise" size={14} />
      </button>
      <button class="btn sm ghost icon" onclick={() => planner.redo()} disabled={!planner.canRedo} title={osKeys(m.tree_redo_title())} aria-label={m.tree_redo()}>
        <Icon name="arrow-clockwise" size={14} />
      </button>
      <button class="btn sm ghost" onclick={optimise} disabled={!used} title={m.atlas_optimise_title()}>{m.atlas_optimise()}</button>
      <button class="btn sm ghost" onclick={() => planner.reset()} disabled={!used} title={m.atlas_reset_title()}>{m.atlas_reset()}</button>
      <MoreMenu label={m.atlas_link()} icon="link" items={linkMenu} />
    </div>

    {#if codeOpen}
      <form
        class="group"
        onsubmit={(e) => {
          e.preventDefault();
          submitCode();
        }}
      >
        <input
          class="input code"
          bind:value={codeText}
          placeholder={m.atlas_code_placeholder()}
          aria-label={m.atlas_open_code()}
          aria-invalid={!!codeError}
          autocomplete="off"
          spellcheck="false"
          oninput={() => (codeError = null)}
          onkeydown={(e) => e.key === "Escape" && (codeOpen = false)}
          {@attach (el) => (el as HTMLInputElement).focus()}
        />
        <button class="btn sm primary" disabled={!codeText.trim()}>{m.atlas_open()}</button>
        <button type="button" class="btn sm ghost" onclick={() => ((codeOpen = false), (codeError = null))}>{m.common_close()}</button>
        {#if codeError}<span class="msg bad" role="alert">{codeError}</span>{/if}
      </form>
    {/if}

    {#if status}
      <span class={["msg", { bad: status.bad }]} role="status">{status.text}</span>
    {/if}

    <span class="patch dim num">{m.atlas_patch({ patch: data.patch })}</span>
  </div>

  <div class="tree" bind:clientWidth={treeW} bind:clientHeight={treeH} {@attach trackPointer}>
    <TreeCanvas
      bind:this={canvas}
      {graph}
      {layers}
      sheet={sheetUrl}
      bind:hovered={() => hovered, setHovered}
      onnode={onNode}
      tooltip={picker ? undefined : tooltip}
      label={m.atlas_canvas_label()}
    />
    {#if picker && pickNode}
      {const chosen = $derived(planner.choices[pickNode.id] ?? null)}
      {const can = $derived(planner.canPick(pickNode.id))}
      <div class="tip picker" style:left="{pickLeft}px" style:top="{pickTop}px" bind:clientWidth={pickW} bind:clientHeight={pickH}>
        <div class="tip-head">
          <span class="tip-name">{pickNode.name}</span>
          <span class="tip-kind">{kindLabel(pickNode)}</span>
        </div>
        {#each pickNode.stats as line, i (i)}
          <p class="tip-lead">{line}</p>
        {/each}
        <div class="choice" role="radiogroup" aria-label={pickNode.name}>
          {#each pickNode.choices ?? [] as c (c.id)}
            <button role="radio" aria-checked={chosen === c.id} class={{ on: chosen === c.id }} disabled={!can} onclick={() => pickOption(c.id)}>
              {#each c.stats as line, i (i)}<span class="line">{line}</span>{/each}
            </button>
          {/each}
        </div>
        {#if pickClick}
          <p class={["tip-act", { bad: pickClick.mode !== "take" }]}>
            {pickClick.mode === "take" ? m.atlas_tip_take({ count: pickClick.ids.size }) : m.atlas_tip_blocked()}
          </p>
        {/if}
      </div>
    {/if}
  </div>

  <aside class="panel scroll-hint" {@attach scrollHint}>
    {#if timeline && used}
      <section>
        <h3>{m.atlas_timeline()}</h3>
        <div class="scrub">
          <button class="btn ghost sm icon" aria-label={m.atlas_step_back()} disabled={planner.cursor <= 0} onclick={() => planner.setCursor(planner.cursor - 1)}>
            <Icon name="caret-left" size={14} />
          </button>
          <div class="track">
            <input
              type="range"
              min="0"
              max={used}
              value={planner.cursor}
              aria-label={m.atlas_timeline()}
              aria-valuetext={m.atlas_step({ at: planner.cursor, total: used })}
              oninput={(e) => planner.setCursor(Number(e.currentTarget.value))}
            />
            {#each planner.milestones as ms, i (i)}
              <span class={["tick", { here: ms.at === planner.cursor }]} style:left="{(ms.at / used) * 100}%"></span>
            {/each}
          </div>
          <button class="btn ghost sm icon" aria-label={m.atlas_step_forward()} disabled={planner.cursor >= used} onclick={() => planner.setCursor(planner.cursor + 1)}>
            <Icon name="caret-right" size={14} />
          </button>
        </div>
        <p class="where">
          <span class="num">{m.atlas_step({ at: planner.cursor, total: used })}</span>
          {#if lastTaken}<span class="dim">{lastTaken}</span>{/if}
        </p>
        {#each planner.milestones as ms, i (i)}
          <div class={["ms", { here: ms.at === planner.cursor }]}>
            <button class="at num" title={m.atlas_step({ at: ms.at, total: used })} onclick={() => planner.setCursor(ms.at)}>{ms.at}</button>
            <input
              class="input"
              value={ms.label}
              maxlength={MAX_TEXT}
              aria-label={m.atlas_milestone_label()}
              autocomplete="off"
              oninput={(e) => planner.renameMilestone(i, e.currentTarget.value)}
            />
            <button class="btn ghost sm icon" aria-label={m.atlas_milestone_remove()} onclick={() => planner.removeMilestone(i)}>
              <Icon name="x" size={14} />
            </button>
          </div>
        {/each}
        <button class="btn sm ghost add" disabled={planner.milestones.some((ms) => ms.at === planner.cursor)} onclick={() => planner.addMilestone(m.atlas_milestone_default())}>
          <Icon name="plus" size={14} />
          {m.atlas_milestone_add()}
        </button>
      </section>
    {/if}

    {#if choiceNodes.length}
      <section>
        <h3>{m.atlas_choices()}</h3>
        {#each choiceNodes as n (n.id)}
          {const chosen = $derived(planner.choices[n.id] ?? null)}
          <div class="choice" role="radiogroup" aria-label={n.name}>
            <span class="choice-name">{n.name}</span>
            {#each n.choices ?? [] as c (c.id)}
              <button role="radio" aria-checked={chosen === c.id} class={{ on: chosen === c.id }} onclick={() => planner.choose(n.id, chosen === c.id ? null : c.id)}>
                {#each c.stats as line, i (i)}<span class="line">{line}</span>{/each}
              </button>
            {/each}
          </div>
        {/each}
      </section>
    {/if}

    <section>
      <h3>{m.atlas_effects()}</h3>
      {#if effects.length}
        <ul class="effects">
          {#each effects as line, i (i)}
            <li>{line}</li>
          {/each}
        </ul>
      {:else}
        <p class="empty">{m.atlas_empty()}</p>
      {/if}
    </section>

    <section>
      <h3>{m.atlas_notes()}</h3>
      <textarea class="textarea" rows="4" bind:value={planner.notes} maxlength={MAX_NOTES} aria-label={m.atlas_notes()}></textarea>
    </section>
  </aside>
</div>

<style>
  .atlas {
    position: relative;
    display: grid;
    grid-template-columns: minmax(0, 1fr) calc(300px + var(--gap));
    grid-template-rows: minmax(0, 1fr);
    height: 100%;
    min-height: 0;
    background: var(--bg-0);
  }
  .bar {
    position: absolute;
    z-index: 5;
    top: var(--gap);
    left: var(--gap);
    right: calc(300px + 2 * var(--gap));
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    padding: 6px 10px;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 6px;
    min-width: 0;
    max-width: 100%;
  }
  .plan {
    width: 220px;
    max-width: 100%;
    height: 24px;
    font-size: var(--fs-xs);
  }
  .pts {
    color: var(--fg-1);
    font-size: var(--fs-sm);
  }
  .pts.full {
    color: var(--warn);
  }
  .hinted {
    position: relative;
    display: flex;
    min-width: 0;
    max-width: 100%;
  }
  .search {
    width: 240px;
    max-width: 100%;
    height: 24px;
  }
  .code {
    width: 360px;
    max-width: 100%;
    height: 24px;
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
  }
  .vr {
    width: 1px;
    height: 16px;
    background: var(--line-1);
    margin: 0 2px;
  }
  .dim {
    color: var(--fg-3);
  }
  .msg {
    color: var(--fg-1);
    font-size: var(--fs-xs);
  }
  .msg.bad {
    color: var(--bad);
  }
  .patch {
    margin-left: auto;
    font-size: var(--fs-xs);
  }
  .tree {
    position: relative;
    min-width: 0;
    min-height: 0;
    background: #000;
  }
  .panel {
    min-height: 0;
    overflow-y: auto;
    margin: var(--gap) var(--gap) var(--gap) 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    padding-bottom: 16px;
  }
  section {
    padding: 12px 10px 4px;
  }
  section + section {
    margin-top: 6px;
    border-top: 1px solid var(--line-0);
  }
  h3 {
    margin: 0 0 8px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
    font-weight: 500;
  }
  .scrub {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  .track {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
  }
  .track input {
    width: 100%;
    accent-color: var(--focus);
  }
  .tick {
    position: absolute;
    top: -3px;
    width: 2px;
    height: 6px;
    margin-left: -1px;
    background: var(--fg-3);
    pointer-events: none;
  }
  .tick.here {
    background: var(--focus);
  }
  .where {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    margin: 4px 2px 10px;
    color: var(--fg-1);
    font-size: var(--fs-xs);
  }
  .where .dim {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ms {
    display: flex;
    align-items: center;
    gap: 4px;
    margin-bottom: 4px;
  }
  .ms .input {
    flex: 1;
    min-width: 0;
  }
  .at {
    width: 36px;
    height: 26px;
    flex: none;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-2);
    color: var(--fg-1);
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .at:hover {
    color: var(--fg-0);
    border-color: var(--line-2);
  }
  .ms.here .at {
    border-color: var(--focus);
    color: var(--fg-0);
  }
  .add {
    margin-top: 2px;
  }
  .choice {
    display: flex;
    flex-direction: column;
    margin-bottom: 10px;
  }
  .choice-name {
    margin-bottom: 2px;
    color: var(--fg-0);
    font-size: var(--fs-sm);
  }
  .choice button {
    appearance: none;
    padding: 4px 8px;
    border: 0;
    border-left: 2px solid var(--line-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-sm);
    line-height: 1.35;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .choice button:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .choice button.on {
    border-left-color: var(--focus);
    color: var(--fg-0);
  }
  .choice button:disabled {
    cursor: default;
    opacity: 0.6;
  }
  .choice button:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: -1px;
  }
  .effects {
    margin: 0;
    padding: 0;
    list-style: none;
    color: var(--fg-1);
    font-size: var(--fs-sm);
    line-height: 1.4;
    user-select: text;
  }
  .effects li + li {
    margin-top: 4px;
  }
  .empty {
    margin: 0;
    color: var(--fg-3);
    font-size: var(--fs-sm);
  }
  .textarea {
    width: 100%;
  }
  .tip {
    padding: 10px 12px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: var(--bg-2);
    box-shadow: var(--shadow-tooltip);
    color: var(--fg-1);
    font-size: var(--fs-sm);
    line-height: 1.4;
  }
  .tip-head {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 6px;
  }
  .tip-name {
    color: var(--fg-0);
    font-weight: 600;
  }
  .tip-kind {
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .tip-stats,
  .tip-choices {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .tip-lead {
    margin: 0 0 6px;
    color: var(--fg-2);
  }
  .tip-choices li {
    padding: 3px 0 3px 8px;
    border-left: 2px solid var(--line-1);
  }
  .tip-choices li + li {
    margin-top: 2px;
  }
  .tip-choices li.chosen {
    border-left-color: var(--focus);
    color: var(--fg-0);
  }
  .picker {
    position: absolute;
    z-index: 3;
    max-width: 320px;
  }
  .picker .choice {
    margin: 0;
  }
  .line {
    display: block;
  }
  .tip-hint {
    margin: 6px 0 0;
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .tip-reminder,
  .tip-flavour {
    margin: 6px 0 0;
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .tip-flavour {
    font-style: italic;
  }
  .tip-act {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    margin: 8px 0 0;
    padding-top: 6px;
    border-top: 1px solid var(--line-1);
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .tip-act.bad {
    color: var(--bad);
  }
</style>
