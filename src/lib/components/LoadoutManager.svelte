<script lang="ts">
  import DialogPortal from "$lib/components/DialogPortal.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { engine, type LoadoutKind, type LoadoutOp, type LoadoutTable, type LoadoutTree } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { planner } from "$lib/state/planner.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { stripPobText } from "$lib/pobtext";
  import { m } from "$lib/paraglide/messages";

  let { onclose }: { onclose: () => void } = $props();

  type Pick = { set?: number; from?: number };
  type Added = { key: number; from: number | null; name: string };

  const KINDS: LoadoutKind[] = ["items", "skills", "config"];
  const KIND_LABEL: Record<LoadoutKind, () => string> = { items: m.view_items, skills: m.view_skills, config: m.view_config };
  const MISSING: Record<LoadoutKind, () => string> = { items: m.loadouts_no_items, skills: m.loadouts_no_skills, config: m.loadouts_no_config };

  let table = $state<LoadoutTable | null>(null);
  let error = $state("");
  let busy = $state(false);
  let renames = $state<Record<number, string>>({});
  let deleted = $state<number[]>([]);
  let dropped = $state<string[]>([]);
  let picks = $state<Record<string, Pick>>({});
  let made = $state<number[]>([]);
  let added = $state<Added[]>([]);
  let selected = $state<string[]>([]);
  let editing = $state<string | null>(null);
  let draft = $state("");
  let nextKey = 1;

  engine
    .loadoutTable()
    .then((t) => (table = t))
    .catch((e) => (error = String(e)));

  const bare = (title: string) => stripPobText(title).replace(/\s*\{[\w,]+\}\s*/g, " ").trim() || "Default";
  const setOf = (kind: LoadoutKind, id: number | null | undefined) => (id == null ? undefined : table?.[kind].find((s) => s.id === id));
  const nameOf = (t: LoadoutTree) => renames[t.index] ?? t.name;
  const pickKey = (t: LoadoutTree, kind: LoadoutKind) => `${t.index}:${kind}`;

  const rows = $derived(table?.trees.filter((t) => t.loadout || made.includes(t.index)) ?? []);
  const looseTrees = $derived(table?.trees.filter((t) => !t.loadout && !made.includes(t.index)) ?? []);
  const attached = $derived(new Set(Object.entries(picks).flatMap(([key, p]) => (p.set != null ? [`${key.split(":")[1]}:${p.set}`] : []))));
  const looseSets = $derived(
    table ? KINDS.flatMap((kind) => table![kind].filter((s) => !s.all && s.users === 0 && !attached.has(`${kind}:${s.id}`)).map((set) => ({ kind, set }))) : [],
  );
  const missing = (t: LoadoutTree, kind: LoadoutKind) => t[kind] == null && !picks[pickKey(t, kind)] && !deleted.includes(t.index);

  const changed = $derived(new Set([...Object.values(renames), ...added.map((a) => a.name)]));
  const counts = $derived.by(() => {
    const out = new Map<string, number>();
    const add = (n: string) => out.set(n, (out.get(n) ?? 0) + 1);
    for (const t of table?.trees ?? []) if (!deleted.includes(t.index) && !dropped.includes(`tree:${t.index}`)) add(nameOf(t));
    for (const a of added) add(a.name);
    return out;
  });
  const clash = (name: string) => changed.has(name) && (counts.get(name) ?? 0) > 1;
  const clashes = $derived([...changed].some(clash));
  const treesLeft = $derived([...counts.values()].reduce((a, b) => a + b, 0));

  const ops = $derived.by(() => {
    const out: LoadoutOp[] = [];
    for (const [key, p] of Object.entries(picks)) {
      const [tree, kind] = key.split(":");
      if (!deleted.includes(+tree)) out.push({ op: "pick", tree: +tree, kind: kind as LoadoutKind, ...p });
    }
    for (const [tree, name] of Object.entries(renames)) if (!deleted.includes(+tree)) out.push({ op: "rename", tree: +tree, name });
    for (const a of added) out.push(a.from === null ? { op: "new", name: a.name } : { op: "copy", tree: a.from, name: a.name });
    for (const tree of deleted) out.push({ op: "delete", tree });
    for (const d of dropped) {
      const [kind, id] = d.split(":");
      out.push(kind === "tree" ? { op: "drop", kind: "tree", tree: +id } : { op: "drop", kind: kind as LoadoutKind, set: +id });
    }
    return out;
  });

  const link = $derived(planner.linkFor(build.info?.file));
  const plannerNote = $derived(link?.mode === "each" && (deleted.length > 0 || Object.keys(renames).length > 0));

  function uniqueName(base: string) {
    if (!counts.has(base)) return base;
    for (let i = 2; ; i++) if (!counts.has(`${base} ${i}`)) return `${base} ${i}`;
  }

  function edit(key: string, value: string) {
    if (editing) commit();
    editing = key;
    draft = value;
  }

  function commit() {
    const key = editing;
    editing = null;
    const name = draft.trim();
    if (!key || !name || !table) return;
    const [kind, n] = key.split(":");
    if (kind === "add") {
      added = added.map((a) => (a.key === +n ? { ...a, name } : a));
      return;
    }
    const t = table.trees.find((x) => x.index === +n);
    const { [+n]: _, ...rest } = renames;
    renames = t && name !== t.name ? { ...rest, [+n]: name } : rest;
  }

  function copy(t: LoadoutTree) {
    const name = uniqueName(m.sidebar_loadout_copy_suffix({ name: nameOf(t) }));
    const key = nextKey++;
    added = [...added, { key, from: t.index, name }];
    edit(`add:${key}`, name);
  }

  function create() {
    const name = uniqueName(m.sidebar_loadout_new());
    const key = nextKey++;
    added = [...added, { key, from: null, name }];
    edit(`add:${key}`, name);
  }

  const toggle = <T,>(list: T[], v: T) => (list.includes(v) ? list.filter((x) => x !== v) : [...list, v]);

  function pick(t: LoadoutTree, kind: LoadoutKind, value: string) {
    const [how, id] = value.split(":");
    picks = { ...picks, [pickKey(t, kind)]: how === "use" ? { set: +id } : how === "copy" ? { from: +id } : {} };
  }

  function unpick(t: LoadoutTree, kind: LoadoutKind) {
    const { [pickKey(t, kind)]: _, ...rest } = picks;
    picks = rest;
  }

  function pickLabel(p: Pick, kind: LoadoutKind) {
    if (p.set != null) return bare(setOf(kind, p.set)?.title ?? "");
    if (p.from != null) return m.loadouts_copy_of({ name: bare(setOf(kind, p.from)?.title ?? "") });
    return m.loadouts_empty_set();
  }

  function deleteSelected() {
    for (const key of selected) {
      const [kind, id] = key.split(":");
      if (kind === "lo" && !deleted.includes(+id)) deleted = [...deleted, +id];
      else if (kind === "add") added = added.filter((a) => a.key !== +id);
      else if (!dropped.includes(key)) dropped = [...dropped, key];
    }
    selected = [];
  }

  function treeLabel(t: LoadoutTree) {
    return t.ascendancy ?? t.className ?? "";
  }

  async function apply() {
    if (editing) commit();
    if (!table || !ops.length || clashes || treesLeft < 1 || busy) return;
    const before = $state.snapshot(table);
    busy = true;
    error = "";
    const r = await build.run(() => engine.manageLoadouts($state.snapshot(ops)));
    busy = false;
    if (!r) {
      error = build.error ?? "";
      build.error = null;
      return;
    }
    planner.followLoadouts(build.info?.file, before, r);
    onclose();
  }

  function close() {
    if (!busy) onclose();
  }
</script>

{#snippet nameCell(key: string, name: string, active: boolean, gone: boolean)}
  {#if editing === key}
    <!-- svelte-ignore a11y_autofocus -->
    <input
      class="input name-input"
      class:bad={(counts.get(draft.trim()) ?? 0) > (draft.trim() === name ? 1 : 0)}
      aria-label={m.sidebar_loadout_rename()}
      bind:value={draft}
      autofocus
      onblur={commit}
      onkeydown={(e) => {
        if (e.key === "Enter") (e.target as HTMLInputElement).blur();
        if (e.key === "Escape") {
          e.stopPropagation();
          editing = null;
        }
      }}
    />
  {:else}
    <span class="name" class:gone class:bad={!gone && clash(name)} title={!gone && clash(name) ? m.loadouts_name_taken() : undefined}>{name}</span>
    {#if active}<span class="inuse">{m.loadouts_in_use()}</span>{/if}
  {/if}
{/snippet}

<DialogPortal>
  <div class="overlay" role="presentation" onclick={() => !ops.length && close()}>
    <div
      class="modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="loadouts-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.key === "Escape" && close()}
    >
      <header class="mhead">
        <h2 id="loadouts-title">{m.loadouts_title()}</h2>
        {#if build.info?.name}<span class="build">{build.info.name}</span>{/if}
        <span class="grow"></span>
        <button class="btn sm" disabled={!table || busy} onclick={create}>{m.sidebar_loadout_new()}</button>
        <button class="ib" aria-label={m.common_close()} title={m.common_close()} onclick={close}><Icon name="x" size={14} /></button>
      </header>

      <div class="body scroll-hint" {@attach scrollHint}>
        {#if table}
          <div class="grid head">
            <span></span>
            <span>{m.sidebar_loadout()}</span>
            <span>{m.view_tree()}</span>
            {#each KINDS as kind (kind)}<span>{KIND_LABEL[kind]()}</span>{/each}
            <span></span>
          </div>
          {#each rows as t (t.index)}
            {@const gone = deleted.includes(t.index)}
            <div class="grid row" class:gone>
              <label class="check"><input type="checkbox" aria-label={nameOf(t)} checked={selected.includes(`lo:${t.index}`)} disabled={gone} onchange={() => (selected = toggle(selected, `lo:${t.index}`))} /></label>
              <div class="cell lead">
                <span class="dot" class:on={t.active}></span>
                {@render nameCell(`tree:${t.index}`, nameOf(t), t.active, gone)}
              </div>
              <div class="cell stack">
                <span>{treeLabel(t)}</span>
                <span class="note">
                  <span class="num">{m.loadouts_points({ count: t.points })}</span>
                  {#if t.version}<span class="ver" title={m.loadouts_tree_version()}>{t.version}</span>{/if}
                </span>
              </div>
              {#each KINDS as kind (kind)}
                {@const set = setOf(kind, t[kind])}
                {@const staged = picks[pickKey(t, kind)]}
                <div class="cell stack">
                  {#if set}
                    {@const others = set.all ? [] : rows.filter((r) => r !== t && r[kind] === set.id && !deleted.includes(r.index)).map(nameOf)}
                    <span class:dim={set.all} title={set.all ? m.loadouts_every() : undefined}>{bare(set.title)}</span>
                    {#if others.length}<span class="note">{m.loadouts_also({ names: others.join(", ") })}</span>{/if}
                  {:else if staged}
                    <span class="staged">
                      <span>{pickLabel(staged, kind)}</span>
                      <button class="ib sm" aria-label={m.loadouts_undo()} title={m.loadouts_undo()} onclick={() => unpick(t, kind)}><Icon name="arrow-counter-clockwise" size={12} /></button>
                    </span>
                  {:else if !gone}
                    <span class="warn">{MISSING[kind]()}</span>
                    <select class="select pick" aria-label={m.loadouts_pick_for({ name: nameOf(t), kind: KIND_LABEL[kind]() })} value="" onchange={(e) => pick(t, kind, (e.target as HTMLSelectElement).value)}>
                      <option value="" disabled>{m.loadouts_pick()}</option>
                      {#if looseSets.some((x) => x.kind === kind)}
                        <optgroup label={m.loadouts_loose()}>
                          {#each looseSets.filter((x) => x.kind === kind) as x (x.set.id)}<option value="use:{x.set.id}">{bare(x.set.title)}</option>{/each}
                        </optgroup>
                      {/if}
                      <optgroup label={m.loadouts_copy_group()}>
                        {#each table[kind] as s (s.id)}<option value="copy:{s.id}">{m.loadouts_copy_of({ name: bare(s.title) })}</option>{/each}
                      </optgroup>
                      <option value="empty">{m.loadouts_empty_set()}</option>
                    </select>
                  {:else}
                    <span class="dim">{MISSING[kind]()}</span>
                  {/if}
                </div>
              {/each}
              <div class="cell actions">
                {#if gone}
                  <button class="btn sm ghost" onclick={() => (deleted = toggle(deleted, t.index))}>{m.loadouts_undo()}</button>
                {:else}
                  <button class="ib" aria-label={m.sidebar_loadout_rename()} title={m.sidebar_loadout_rename()} onclick={() => edit(`tree:${t.index}`, nameOf(t))}><Icon name="pencil" size={14} /></button>
                  <button class="ib" aria-label={m.sidebar_loadout_copy()} title={m.sidebar_loadout_copy()} onclick={() => copy(t)}><Icon name="copy" size={14} /></button>
                  <button class="ib" aria-label={m.sidebar_loadout_delete()} title={m.sidebar_loadout_delete()} onclick={() => (deleted = toggle(deleted, t.index))}><Icon name="trash" size={14} /></button>
                {/if}
              </div>
            </div>
          {/each}
          {#each added as a (a.key)}
            {@const source = a.from === null ? undefined : table.trees.find((t) => t.index === a.from)}
            <div class="grid row fresh">
              <label class="check"><input type="checkbox" aria-label={a.name} checked={selected.includes(`add:${a.key}`)} onchange={() => (selected = toggle(selected, `add:${a.key}`))} /></label>
              <div class="cell lead">
                <span class="dot"></span>
                {@render nameCell(`add:${a.key}`, a.name, false, false)}
              </div>
              <div class="cell stack">
                <span>{source ? m.loadouts_copy_of({ name: nameOf(source) }) : m.loadouts_empty_tree()}</span>
              </div>
              {#each KINDS as kind (kind)}
                {@const own = source ? setOf(kind, source[kind]) : undefined}
                {@const all = table[kind].length === 1 ? table[kind][0] : undefined}
                <div class="cell stack">
                  {#if all}
                    <span class="dim" title={m.loadouts_every()}>{bare(all.title)}</span>
                  {:else if own}
                    <span>{m.loadouts_copy_of({ name: bare(own.title) })}</span>
                  {:else if source && picks[pickKey(source, kind)]}
                    <span>{m.loadouts_copy_of({ name: nameOf(source) })}</span>
                  {:else if source}
                    <span class="dim">{MISSING[kind]()}</span>
                  {:else}
                    <span>{m.loadouts_empty_set()}</span>
                  {/if}
                </div>
              {/each}
              <div class="cell actions">
                <button class="ib" aria-label={m.sidebar_loadout_rename()} title={m.sidebar_loadout_rename()} onclick={() => edit(`add:${a.key}`, a.name)}><Icon name="pencil" size={14} /></button>
                <button class="ib" aria-label={m.loadouts_undo()} title={m.loadouts_undo()} onclick={() => (added = added.filter((x) => x.key !== a.key))}><Icon name="x" size={14} /></button>
              </div>
            </div>
          {/each}

          {#if looseTrees.length || looseSets.length}
            <h3 class="loose-head">{m.loadouts_loose()}</h3>
            {#each looseTrees as t (t.index)}
              {@const key = `tree:${t.index}`}
              {@const gone = dropped.includes(key)}
              <div class="loose" class:gone>
                <label class="check"><input type="checkbox" aria-label={t.name} checked={selected.includes(key)} disabled={gone} onchange={() => (selected = toggle(selected, key))} /></label>
                <span class="kind">{m.view_tree()}</span>
                <span class="lname">{t.name}{#if t.version}<span class="ver" title={m.loadouts_tree_version()}>{t.version}</span>{/if}</span>
                <span class="lact">
                  {#if gone}
                    <button class="btn sm ghost" onclick={() => (dropped = toggle(dropped, key))}>{m.loadouts_undo()}</button>
                  {:else}
                    <button class="btn sm" onclick={() => (made = [...made, t.index])}>{m.loadouts_make()}</button>
                  {/if}
                </span>
              </div>
            {/each}
            {#each looseSets as x (`${x.kind}:${x.set.id}`)}
              {@const key = `${x.kind}:${x.set.id}`}
              {@const gone = dropped.includes(key)}
              {@const targets = rows.filter((t) => missing(t, x.kind))}
              <div class="loose" class:gone>
                <label class="check"><input type="checkbox" aria-label={bare(x.set.title)} checked={selected.includes(key)} disabled={gone} onchange={() => (selected = toggle(selected, key))} /></label>
                <span class="kind">{KIND_LABEL[x.kind]()}</span>
                <span class="lname">{bare(x.set.title)}</span>
                <span class="lact">
                  {#if gone}
                    <button class="btn sm ghost" onclick={() => (dropped = toggle(dropped, key))}>{m.loadouts_undo()}</button>
                  {:else}
                    <select
                      class="select pick"
                      aria-label={m.loadouts_add_to()}
                      title={targets.length ? undefined : m.loadouts_add_none()}
                      disabled={!targets.length}
                      value=""
                      onchange={(e) => {
                        const t = targets.find((r) => r.index === +(e.target as HTMLSelectElement).value);
                        if (t) pick(t, x.kind, `use:${x.set.id}`);
                      }}
                    >
                      <option value="" disabled>{m.loadouts_add_to()}</option>
                      {#each targets as t (t.index)}<option value={t.index}>{nameOf(t)}</option>{/each}
                    </select>
                  {/if}
                </span>
              </div>
            {/each}
          {/if}
        {:else if !error}
          <p class="empty dim">{m.common_loading()}</p>
        {/if}
      </div>

      {#if error || plannerNote || clashes || treesLeft < 1}
        <p class="msg" class:err={!!error || clashes || treesLeft < 1}>
          {error || (treesLeft < 1 ? m.loadouts_keep_one() : clashes ? m.loadouts_name_taken() : m.loadouts_planner_note())}
        </p>
      {/if}

      <footer class="foot">
        <span class="sel">{selected.length ? m.loadouts_selected({ count: selected.length }) : m.loadouts_none_selected()}</span>
        <button class="btn sm danger" disabled={!selected.length || busy} onclick={deleteSelected}>{m.loadouts_delete_selected()}</button>
        <span class="grow"></span>
        {#if ops.length}<span class="pending num">{m.loadouts_pending({ count: ops.length })}</span>{/if}
        <button class="btn sm ghost" disabled={busy} onclick={close}>{m.common_cancel()}</button>
        <button class="btn sm primary" disabled={!ops.length || clashes || treesLeft < 1 || busy || build.busy > 0} onclick={apply}>{m.loadouts_apply()}</button>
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
  .modal {
    width: 1000px;
    max-width: 94vw;
    max-height: 86vh;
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
  h2 {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
    color: var(--fg-0);
  }
  .build {
    font-size: var(--fs-sm);
    color: var(--fg-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .ib.sm {
    width: 20px;
    height: 20px;
  }
  .ib:hover {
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
  .name.bad,
  .name-input.bad {
    color: var(--bad);
  }
  .name-input {
    flex: 1;
    min-width: 0;
  }
  .name-input.bad {
    border-color: var(--bad);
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
  .warn {
    color: var(--warn);
  }
  .staged {
    display: flex;
    align-items: center;
    gap: 4px;
    color: var(--fg-0);
  }
  .pick {
    height: 22px;
    font-size: var(--fs-xs);
    max-width: 100%;
    width: fit-content;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 2px;
  }
  .gone .name,
  .gone .lname,
  .gone .stack > span {
    text-decoration: line-through;
    color: var(--fg-3);
  }
  .loose-head {
    margin: 0;
    padding: 16px 16px 6px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  .loose {
    display: grid;
    grid-template-columns: 36px 90px minmax(0, 1fr) auto;
    align-items: center;
    column-gap: 10px;
    min-height: 36px;
    padding: 0 12px 0 4px;
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .loose:hover {
    background: var(--bg-2);
  }
  .kind {
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .lname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .lact {
    display: flex;
    justify-content: flex-end;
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
