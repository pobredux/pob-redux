<script lang="ts">
  import { build } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { m } from "$lib/paraglide/messages";
  import { overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";

  const ui = overviewUi();
  const info = $derived(build.info);

  const nodesBy = $derived.by(() => {
    const out = { keystones: [] as { id: number; name: string }[], asc: [] as { id: number; name: string }[], notables: 0 };
    if (!data.model || !build.tree) return out;
    for (const id of build.tree.allocatedNodes) {
      const node = data.model.nodes.get(id);
      if (!node) continue;
      if (node.kind === "keystone") out.keystones.push({ id, name: node.name });
      else if (node.kind === "notable" && node.asc) out.asc.push({ id, name: node.name });
      else if (node.kind === "notable") out.notables++;
    }
    out.notables += build.tree.dynamicNodes.filter((d) => d.allocated && d.type === "Notable").length;
    return out;
  });

  function tipFor(e: MouseEvent | FocusEvent, id: number) {
    const node = data.model?.nodes.get(id);
    if (node) ui.showNodeTip(e, node);
  }

  function open(id: number, name: string) {
    ui.nodeTip = null;
    goTo("tree", { view: "tree", node: id, name });
  }
</script>

{#snippet links(list: { id: number; name: string }[], cls: string)}
  <span class="links">
    {#each list as k, i (k.id)}{#if i}{", "}{/if}<button
        class={cls}
        onmouseenter={(e) => tipFor(e, k.id)}
        onfocus={(e) => tipFor(e, k.id)}
        onmouseleave={() => (ui.nodeTip = null)}
        onblur={() => (ui.nodeTip = null)}
        onclick={() => open(k.id, k.name)}>{gameLocale.passive(k.name)}</button
      >{/each}
  </span>
{/snippet}

{#if info}
  <div class="pass">
    {#if nodesBy.keystones.length}
      <span class="k">{m.ov_keystones()}</span>
      {@render links(nodesBy.keystones, "key")}
    {/if}
    {#if nodesBy.asc.length}
      <span class="k">{m.ov_ascendancy()}</span>
      {@render links(nodesBy.asc, "asc")}
    {/if}
    <span class="k">{m.ov_notables()}</span><span>{m.ov_notables_count({ count: nodesBy.notables })}</span>
    {#if game.isPoe2 && (info.points.weaponSet1Used || info.points.weaponSet2Used || info.points.weaponSet3Used)}
      <span class="k">{m.ov_weapon_sets()}</span>
      <span class="num sets">
        <span><span class="s1">I</span> {info.points.weaponSet1Used}/{info.points.weaponSetMax}</span>
        <span><span class="s2">II</span> {info.points.weaponSet2Used}/{info.points.weaponSetMax}</span>
        {#if info.points.weaponSetCount === 3}
          <span><span class="s3">III</span> {info.points.weaponSet3Used}/{info.points.weaponSetMax}</span>
        {/if}
      </span>
    {/if}
    {#if data.jewels.length}
      <span class="k">{m.ov_jewels()}</span>
      <span>{m.ov_jewels_sum({ count: data.jewels.length })}{#if data.jewels.some((j) => j.itemRarity === "UNIQUE")}{`, ${m.ov_jewels_unique({ count: data.jewels.filter((j) => j.itemRarity === "UNIQUE").length })}`}{/if}</span>
    {/if}
  </div>
{/if}

<style>
  .pass {
    display: grid;
    grid-template-columns: max-content minmax(0, 1fr);
    gap: 5px 24px;
    padding: 10px 12px 12px;
    font-size: var(--fs-sm);
    align-items: baseline;
  }
  .k {
    color: var(--fg-2);
  }
  .links button {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .links button:hover {
    text-decoration: underline;
  }
  .key {
    color: var(--c-unique);
  }
  .asc {
    color: var(--fg-0);
  }
  .sets {
    display: inline-flex;
    gap: 16px;
  }
  .s1 {
    color: var(--bad);
    font-weight: 600;
  }
  .s2 {
    color: var(--ok);
    font-weight: 600;
  }
  .s3 {
    color: var(--ws3);
    font-weight: 600;
  }
</style>
