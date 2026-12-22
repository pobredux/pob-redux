<script lang="ts">
  import DialogPortal from "$lib/components/DialogPortal.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { engine, type LoadoutKind, type LoadoutTable } from "$lib/engine.svelte";
  import * as dr from "$lib/loadout-draft";
  import type { Draft, DraftSet, DraftTree } from "$lib/loadout-draft";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import type { LoadoutTab } from "$lib/state/loadouts.svelte";
  import { planner } from "$lib/state/planner.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { m } from "$lib/paraglide/messages";

  let { tab = $bindable(), onclose }: { tab: LoadoutTab; onclose: () => void } = $props();

  const KIND_LABEL: Record<LoadoutKind, () => string> = { items: m.view_items, skills: m.view_skills, config: m.view_config };
  const SETS_LABEL: Record<LoadoutKind, () => string> = { items: m.loadouts_item_sets, skills: m.loadouts_skill_sets, config: m.loadouts_config_sets };
  const NEW_LABEL: Record<LoadoutTab, () => string> = { trees: m.sidebar_loadout_new, items: m.loadouts_new_items, skills: m.loadouts_new_skills, config: m.loadouts_new_config };
  const MISSING: Record<LoadoutKind, () => string> = { items: m.loadouts_no_items, skills: m.loadouts_no_skills, config: m.loadouts_no_config };

  let table: LoadoutTable | null = null;
  let draft = $state<Draft | null>(null);
  let error = $state("");
  let busy = $state(false);
  let selected = $state<string[]>([]);
  let editing = $state<string | null>(null);
  let name = $state("");
  let modal = $state<HTMLDivElement>();

  engine
    .loadoutTable()
    .then((t) => {
      table = t;
      draft = dr.draftOf(t);
    })
    .catch((e) => (error = String(e)));

  const changes = $derived(draft ? dr.changeCount(draft) : 0);
  const clashes = $derived(draft ? dr.clashes(draft) : new Set<string>());
  const treesLeft = $derived(draft ? dr.liveTrees(draft).length : 1);
  const blocked = $derived(clashes.size > 0 || treesLeft < 1);

  const link = $derived(planner.linkFor(build.info?.file));
  const plannerNote = $derived(link?.mode === "each" && !!draft?.trees.some((t) => t.index !== null && (t.gone || t.name !== t.was)));

  function show(next: LoadoutTab) {
    if (editing) commit();
    tab = next;
    selected = [];
  }

  function edit(key: string, value: string) {
    if (editing) commit();
    editing = key;
    name = value;
  }

  // Svelte's autofocus does nothing while another element has the focus, as the clicked button does here.
  function startEdit(el: HTMLInputElement) {
    el.focus();
    el.select();
  }

  function commit() {
    const key = editing;
    const value = name.trim();
    editing = null;
    if (!key || !value || !draft) return;
    if (tab === "trees") {
      const t = draft.trees.find((x) => x.key === key);
      if (t && value !== t.name) dr.renameTree(draft, t, value);
    } else {
      const s = dr.setByKey(draft, tab, key);
      if (s) s.name = value;
    }
  }

  function create() {
    if (!draft) return;
    if (editing) commit();
    const made = tab === "trees" ? dr.addTree(draft, m.sidebar_loadout_new()) : dr.addSet(draft, tab, NEW_LABEL[tab]());
    edit(made.key, made.name);
  }

  function copyTree(t: DraftTree) {
    if (editing) commit();
    const made = dr.addTree(draft!, m.sidebar_loadout_copy_suffix({ name: t.name }), t);
    edit(made.key, made.name);
  }

  function copySet(kind: LoadoutKind, s: DraftSet) {
    if (editing) commit();
    const made = dr.addSet(draft!, kind, m.sidebar_loadout_copy_suffix({ name: s.name }), s);
    edit(made.key, made.name);
  }

  const toggle = (key: string) => (selected = selected.includes(key) ? selected.filter((x) => x !== key) : [...selected, key]);

  function deleteSelected() {
    if (!draft) return;
    for (const key of selected) {
      if (tab === "trees") {
        const t = draft.trees.find((x) => x.key === key);
        if (t) dr.dropTree(draft, t);
      } else {
        const s = dr.setByKey(draft, tab, key);
        if (s) dr.dropSet(draft, tab, s);
      }
    }
    selected = [];
  }

  function madeFrom(d: Draft, kind: LoadoutKind, s: DraftSet) {
    return s.from ? m.loadouts_copy_of({ name: dr.setByKey(d, kind, s.from)?.was ?? "" }) : m.loadouts_empty_set();
  }

  function cellNote(d: Draft, t: DraftTree, kind: LoadoutKind) {
    const s = dr.setByKey(d, kind, t.uses[kind]);
    if (!s) return "";
    const others = dr.usersOf(d, kind, s).filter((x) => x !== t);
    if (s.id === null && !others.length) return madeFrom(d, kind, s);
    if (others.length > 1 && others.length === dr.liveTrees(d).length - 1) return m.loadouts_every();
    return others.length ? m.loadouts_also({ names: others.map((x) => x.name).join(", ") }) : "";
  }

  function sizeOf(kind: LoadoutKind, s: DraftSet) {
    if (kind === "config") return "";
    return kind === "items" ? m.loadouts_item_count({ count: s.size }) : m.loadouts_group_count({ count: s.size });
  }

  async function apply() {
    if (editing) commit();
    if (!draft || !table || !changes || blocked || busy) return;
    const ops = dr.draftOps($state.snapshot(draft));
    busy = true;
    error = "";
    const r = await build.run(() => engine.manageLoadouts(ops));
    busy = false;
    if (!r) {
      error = build.error ?? "";
      build.error = null;
      return;
    }
    planner.followLoadouts(build.info?.file, table, r);
    onclose();
  }

  function close() {
    if (!busy) onclose();
  }
</script>

{#snippet nameCell(key: string, value: string, label: string, active: boolean, gone: boolean, clash: boolean)}
  {#if editing === key}
    <input
      class="input name-input"
      aria-label={label}
      bind:value={name}
      {@attach startEdit}
      onblur={commit}
      onkeydown={(e) => {
        if (e.key !== "Enter" && e.key !== "Escape") return;
        e.stopPropagation();
        if (e.key === "Escape") editing = null;
        modal?.focus();
      }}
    />
  {:else}
    <span class={["name", { bad: clash }]} title={clash ? m.loadouts_name_taken() : value}>{value}</span>
    {#if active && !gone}<span class="inuse">{m.loadouts_in_use()}</span>{/if}
  {/if}
{/snippet}

{#snippet rowActions(key: string, value: string, labels: { rename: string; copy: string; remove: string }, oncopy: () => void, onremove: () => void, blockedBy?: string)}
  <button class="ib" aria-label={labels.rename} title={labels.rename} onclick={() => edit(key, value)}><Icon name="pencil" size={14} /></button>
  <button class="ib" aria-label={labels.copy} title={labels.copy} onclick={oncopy}><Icon name="copy" size={14} /></button>
  <button class="ib" aria-label={labels.remove} title={blockedBy ?? labels.remove} disabled={!!blockedBy} onclick={onremove}><Icon name="trash" size={14} /></button>
{/snippet}

{#snippet treeRows(d: Draft)}
  <div class="grid head">
    <span></span>
    <span>{m.sidebar_loadout()}</span>
    <span>{m.view_tree()}</span>
    {#each dr.SET_KINDS as kind (kind)}<span>{KIND_LABEL[kind]()}</span>{/each}
    <span></span>
  </div>
  {#each d.trees as t (t.key)}
    {const source = $derived(t.from === null ? undefined : d.trees.find((x) => x.key === t.from))}
    <div class={["grid row", { gone: t.gone, fresh: t.index === null }]}>
      <label class="check"><input type="checkbox" aria-label={t.name} checked={selected.includes(t.key)} disabled={t.gone} onchange={() => toggle(t.key)} /></label>
      <div class="cell lead">
        <span class={["dot", { on: t.active }]}></span>
        {@render nameCell(t.key, t.name, m.sidebar_loadout_rename(), t.active, t.gone, !t.gone && clashes.has(t.name))}
      </div>
      <div class="cell stack">
        <span>{t.index !== null ? t.label : source ? m.loadouts_copy_of({ name: source.was }) : m.loadouts_empty_tree()}</span>
        {#if t.index !== null}
          <span class="note">
            <span class="num">{m.loadouts_points({ count: t.points })}</span>
            {#if t.version}<span class="ver" title={m.loadouts_tree_version()}>{t.version}</span>{/if}
          </span>
        {/if}
      </div>
      {#each dr.SET_KINDS as kind (kind)}
        {const set = $derived(dr.setByKey(d, kind, t.uses[kind]))}
        {const note = $derived(t.gone ? "" : cellNote(d, t, kind))}
        <div class="cell stack">
          {#if t.gone}
            <span>{set?.name ?? MISSING[kind]()}</span>
          {:else}
            {const sets = $derived(dr.liveSets(d, kind))}
            <select
              class={["select cellsel", { missing: !set, changed: t.index !== null && t.uses[kind] !== t.had[kind] }]}
              aria-label={m.loadouts_pick_for({ name: t.name, kind: KIND_LABEL[kind]() })}
              value={set ? `use:${set.key}` : ""}
              onchange={(e) => dr.chooseSet(d, t, kind, e.currentTarget.value)}
            >
              {#if !set}<option value="" disabled>{MISSING[kind]()}</option>{/if}
              {#each sets as s (s.key)}<option value="use:{s.key}">{s.name}</option>{/each}
              <optgroup label={m.set_new()}>
                {#each sets as s (s.key)}<option value="copy:{s.key}">{m.loadouts_copy_of({ name: s.name })}</option>{/each}
                <option value="empty">{m.loadouts_empty_set()}</option>
              </optgroup>
            </select>
            {#if note}<span class="note line" title={note}>{note}</span>{/if}
          {/if}
        </div>
      {/each}
      <div class="cell actions">
        {#if t.gone}
          <button class="btn sm ghost" onclick={() => (t.gone = false)}>{m.loadouts_undo()}</button>
        {:else}
          {@render rowActions(
            t.key,
            t.name,
            { rename: m.sidebar_loadout_rename(), copy: m.sidebar_loadout_copy(), remove: m.sidebar_loadout_delete() },
            () => copyTree(t),
            () => dr.dropTree(d, t),
          )}
        {/if}
      </div>
    </div>
  {/each}
{/snippet}

{#snippet setRows(d: Draft, kind: LoadoutKind)}
  {const goneWith = $derived(dr.goneSets(d, kind))}
  <div class="grid sets head">
    <span></span>
    <span>{m.items_name()}</span>
    <span>{m.loadouts_used_by()}</span>
    <span></span>
    <span></span>
  </div>
  {#each dr.shownSets(d, kind) as s (s.key)}
    {const gone = $derived(goneWith.has(s.key))}
    {const users = $derived(dr.usersOf(d, kind, s))}
    {const free = $derived(dr.liveTrees(d).filter((t) => t.uses[kind] !== s.key))}
    {const blockedBy = $derived(users.length ? m.loadouts_set_used() : dr.canDrop(d, kind, s) ? undefined : m.loadouts_set_last())}
    <div class={["grid sets row", { gone, fresh: s.id === null }]}>
      <label class="check"><input type="checkbox" aria-label={s.name} checked={selected.includes(s.key)} disabled={gone || !!blockedBy} onchange={() => toggle(s.key)} /></label>
      <div class="cell stack">
        <div class="lead">
          <span class={["dot", { on: s.active }]}></span>
          {@render nameCell(s.key, s.name, m.set_rename(), s.active, gone, false)}
        </div>
        {#if s.id === null}<span class="note under">{madeFrom(d, kind, s)}</span>
        {:else if sizeOf(kind, s)}<span class="note under num">{sizeOf(kind, s)}</span>{/if}
      </div>
      <div class="cell stack wrap">
        {#if gone}
          {#if goneWith.get(s.key)}<div class="dim">{m.loadouts_gone_with({ name: goneWith.get(s.key) ?? "" })}</div>{/if}
        {:else}
          {#if users.length}<div>{users.map((t) => t.name).join(", ")}</div>
          {:else if !s.wornBy}<div class="dim">{m.loadouts_unused()}</div>{/if}
          {#if s.wornBy}<div class="note">{m.loadouts_worn_by({ name: gameLocale.gem(s.wornBy) })}</div>{/if}
        {/if}
      </div>
      <div class="cell">
        {#if !gone && free.length}
          <select
            class="select usein"
            aria-label={m.loadouts_use_in()}
            value=""
            onchange={(e) => {
              const t = free.find((x) => x.key === e.currentTarget.value);
              if (t) t.uses[kind] = s.key;
              e.currentTarget.value = "";
            }}
          >
            <option value="" disabled>{m.loadouts_use_in()}</option>
            {#each free as t (t.key)}<option value={t.key}>{t.name}</option>{/each}
          </select>
        {/if}
      </div>
      <div class="cell actions">
        {#if gone}
          <button class="btn sm ghost" onclick={() => dr.restoreSet(s)}>{m.loadouts_undo()}</button>
        {:else}
          {@render rowActions(
            s.key,
            s.name,
            { rename: m.set_rename(), copy: m.set_copy(), remove: m.set_delete() },
            () => copySet(kind, s),
            () => dr.dropSet(d, kind, s),
            blockedBy,
          )}
        {/if}
      </div>
    </div>
  {/each}
{/snippet}

<DialogPortal>
  <div class="overlay" role="presentation" onclick={() => !changes && close()}>
    <div
      class="modal"
      role="dialog"
      aria-modal="true"
      aria-label={m.loadouts_title()}
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && !changes && close()}
      bind:this={modal}
      {@attach (el) => el.focus()}
    >
      <header class="mhead">
        <div class="seg" role="group" aria-label={m.loadouts_title()}>
          <button class={{ on: tab === "trees" }} aria-pressed={tab === "trees"} onclick={() => show("trees")}>{m.loadouts_title()}</button>
          {#each dr.SET_KINDS as kind (kind)}
            <button class={{ on: tab === kind }} aria-pressed={tab === kind} onclick={() => show(kind)}>
              {SETS_LABEL[kind]()}{#if draft}<span class="num">{dr.liveSets(draft, kind).length}</span>{/if}
            </button>
          {/each}
        </div>
        <span class="build">{build.info?.name ?? ""}</span>
        <span class="grow"></span>
        <button class="btn sm" disabled={!draft || busy} onclick={create}>{NEW_LABEL[tab]()}</button>
        <button class="ib" aria-label={m.common_close()} title={m.common_close()} onclick={close}><Icon name="x" size={14} /></button>
      </header>

      <div class="body scroll-hint" {@attach scrollHint}>
        {#if draft}
          {#if tab === "trees"}{@render treeRows(draft)}{:else}{@render setRows(draft, tab)}{/if}
        {:else if !error}
          <p class="empty dim">{m.common_loading()}</p>
        {/if}
      </div>

      {#if error || plannerNote || blocked}
        <p class={["msg", { err: !!error || blocked }]}>
          {error || (treesLeft < 1 ? m.loadouts_keep_one() : blocked ? m.loadouts_name_taken() : m.loadouts_planner_note())}
        </p>
      {/if}

      <footer class="foot">
        <span class="sel">{selected.length ? m.loadouts_selected({ count: selected.length }) : m.loadouts_none_selected()}</span>
        <button class="btn sm danger" disabled={!selected.length || busy} onclick={deleteSelected}>{m.loadouts_delete_selected()}</button>
        <span class="grow"></span>
        {#if changes}<span class="pending num">{m.loadouts_pending({ count: changes })}</span>{/if}
        <button class="btn sm ghost" disabled={busy} onclick={close}>{m.common_cancel()}</button>
        <button class="btn sm primary" disabled={!changes || blocked || busy || build.busy > 0} onclick={apply}>{m.loadouts_apply()}</button>
      </footer>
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
  .modal:focus {
    outline: none;
  }
  .modal {
    width: 1000px;
    max-width: 94vw;
    height: min(640px, 86vh);
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
  }
  .mhead {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px 10px 16px;
    border-bottom: 1px solid var(--line-0);
  }
  .build {
    font-size: var(--fs-sm);
    color: var(--fg-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .seg {
    display: inline-flex;
    flex: none;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .seg button {
    padding: 4px 12px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--line-1);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button:hover {
    color: var(--fg-0);
  }
  .seg button.on {
    color: var(--fg-0);
    background: var(--bg-3);
  }
  .seg .num {
    color: var(--fg-3);
    margin-left: 4px;
  }
  .grow {
    flex: 1;
  }
  .ib {
    appearance: none;
    width: 26px;
    height: 26px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid transparent;
    border-radius: var(--r-1);
    background: none;
    color: var(--fg-2);
    flex: none;
  }
  .ib:disabled {
    opacity: var(--fade-off);
  }
  .ib:hover:not(:disabled) {
    border-color: var(--line-1);
    color: var(--fg-0);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding-bottom: 8px;
  }
  .grid {
    display: grid;
    grid-template-columns: 36px minmax(0, 1.3fr) minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr) 92px;
    align-items: center;
    column-gap: 10px;
    padding: 0 12px 0 4px;
  }
  .grid.sets {
    grid-template-columns: 36px minmax(0, 1.2fr) minmax(0, 1.4fr) 150px 92px;
  }
  .head {
    height: 32px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    border-bottom: 1px solid var(--line-0);
    position: sticky;
    top: 0;
    background: var(--bg-1);
    z-index: 1;
  }
  .row {
    min-height: 46px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .row:hover {
    background: var(--bg-2);
  }
  .row.fresh {
    background: color-mix(in oklab, var(--fg-0) 3%, transparent);
  }
  .check {
    display: flex;
    align-items: center;
    justify-content: center;
    align-self: stretch;
  }
  .cell {
    min-width: 0;
  }
  .stack {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 0;
  }
  .stack > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .lead {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 3px;
    background: var(--line-2);
    flex: none;
  }
  .dot.on {
    background: var(--fg-0);
  }
  .name {
    font-weight: 600;
    color: var(--fg-0);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name.bad {
    color: var(--bad);
  }
  .name-input {
    flex: 1;
    min-width: 0;
  }
  .inuse {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    flex: none;
  }
  .note {
    font-size: var(--fs-xs);
    color: var(--fg-3);
    display: flex;
    gap: 6px;
  }
  .note.line {
    display: block;
  }
  .note.under {
    padding-left: 14px;
  }
  .ver {
    font-size: var(--fs-2xs);
    color: var(--fg-2);
    border: 1px solid var(--line-1);
    border-radius: 3px;
    padding: 0 4px;
    margin-left: 6px;
  }
  .note .ver {
    margin-left: 0;
  }
  .cellsel {
    width: 100%;
    height: 24px;
    margin-left: -8px;
    border-color: transparent;
    background-color: transparent;
    color: var(--fg-1);
  }
  .cellsel:hover:not(:disabled),
  .cellsel:focus {
    border-color: var(--line-1);
    color: var(--fg-0);
  }
  .cellsel.missing {
    color: var(--warn);
  }
  .cellsel.changed {
    color: var(--fg-0);
    font-weight: 600;
  }
  .usein {
    width: 100%;
    height: 24px;
    font-size: var(--fs-xs);
  }
  .wrap {
    white-space: normal;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 2px;
  }
  .gone .name,
  .gone .stack > span {
    text-decoration: line-through;
    color: var(--fg-3);
  }
  .empty {
    padding: 24px 16px;
    margin: 0;
    font-size: var(--fs-sm);
  }
  .msg {
    margin: 0;
    padding: 8px 16px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    border-top: 1px solid var(--line-0);
  }
  .msg.err {
    color: var(--bad);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px 10px 16px;
    border-top: 1px solid var(--line-0);
  }
  .sel,
  .pending {
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .sel {
    min-width: 84px;
  }
  .btn.danger:not(:disabled) {
    color: var(--bad);
  }
</style>
