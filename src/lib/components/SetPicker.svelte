<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import MoreMenu, { type MenuItem } from "$lib/components/MoreMenu.svelte";
  import { engine, type LoadoutKind } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { loadouts } from "$lib/state/loadouts.svelte";
  import { setName, setNames } from "$lib/set-names";
  import { m } from "$lib/paraglide/messages";

  let { kind, sets }: { kind: LoadoutKind; sets: { id: number; title: string | null; active: boolean }[] } = $props();

  const CALLS = {
    items: { select: engine.selectItemSet, create: engine.createItemSet, copy: engine.copyItemSet, rename: engine.renameItemSet, remove: engine.deleteItemSet },
    skills: { select: engine.selectSkillSet, create: engine.createSkillSet, copy: engine.copySkillSet, rename: engine.renameSkillSet, remove: engine.deleteSkillSet },
    config: { select: engine.selectConfigSet, create: engine.createConfigSet, copy: engine.copyConfigSet, rename: engine.renameConfigSet, remove: engine.deleteConfigSet },
  };
  const TITLE: Record<LoadoutKind, () => string> = { items: m.items_set_title, skills: m.skills_set_title, config: m.config_set_title };
  const call = $derived(CALLS[kind]);

  loadouts.use();

  let draft = $state<string | null>(null);

  const names = $derived(setNames(sets.map((s) => s.title)));
  const active = $derived(sets.find((s) => s.active));
  const tree = $derived(loadouts.open);
  // Waits for the table to catch up with the page's own list, or the button flashes after every switch.
  const apart = $derived(
    !!tree && !!active && loadouts.table!.trees.length > 1 && tree[kind] !== active.id && loadouts.table![kind].some((s) => s.active && s.id === active.id),
  );

  const menu = $derived<MenuItem[]>([
    { label: m.set_new(), onclick: () => build.run<unknown>(() => call.create()) },
    { label: m.set_copy(), onclick: () => build.run<unknown>(() => call.copy()) },
    { label: m.set_rename(), disabled: !active, onclick: () => (draft = setName(active?.title)) },
    { label: m.set_delete(), danger: true, disabled: sets.length <= 1 || !active, onclick: () => active && build.run<unknown>(() => call.remove(active.id)) },
    { label: m.set_manage(), separator: true, onclick: () => (loadouts.dialog = kind) },
  ]);

  function rename() {
    const name = draft?.trim();
    draft = null;
    if (active && name && name !== setName(active.title)) build.run<unknown>(() => call.rename(active.id, name));
  }

  function useHere() {
    if (tree && active) build.run(() => engine.manageLoadouts([{ op: "link", tree: tree.index, kind, set: active.id }]));
  }
</script>

{#if draft !== null}
  <input
    class="input setsel"
    aria-label={m.set_rename()}
    bind:value={draft}
    {@attach (el) => {
      el.focus();
      el.select();
    }}
    onblur={rename}
    onkeydown={(e) => {
      if (e.key === "Enter") e.currentTarget.blur();
      if (e.key === "Escape") draft = null;
    }}
  />
{:else}
  <select class="select setsel" value={active?.id ?? 1} onchange={(e) => build.run<unknown>(() => call.select(Number(e.currentTarget.value)))} disabled={build.busy > 0} title={TITLE[kind]()}>
    {#each sets as s, i (s.id)}<option value={s.id}>{names[i]}</option>{/each}
  </select>
{/if}
<MoreMenu label={m.set_menu()} items={menu} />
{#if apart && tree}
  <button class="btn sm" disabled={build.busy > 0} onclick={useHere}>
    <Icon name="link" size={12} />{m.set_use_in({ name: tree.name })}
  </button>
{/if}

<style>
  .setsel {
    flex: none;
    width: 190px;
    height: 24px;
    font-size: var(--fs-xs);
  }
</style>
