<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { m } from "$lib/paraglide/messages";
  import { configData as data } from "./data.svelte";

  let renaming = $state(false);
  let draft = $state("");
</script>

{#if renaming}
  <input
    class="input setsel"
    bind:value={draft}
    onblur={() => {
      renaming = false;
      const active = data.activeSet;
      if (active && draft.trim() && draft !== (active.title ?? "")) build.run(() => engine.renameConfigSet(active.id, draft.trim()));
    }}
    onkeydown={(e) => {
      if (e.key === "Enter") (e.target as HTMLInputElement).blur();
      if (e.key === "Escape") renaming = false;
    }}
  />
{:else}
  <select
    class="select setsel"
    value={data.activeSet?.id ?? 1}
    onchange={(e) => build.run(() => engine.selectConfigSet(Number((e.target as HTMLSelectElement).value)))}
    disabled={build.busy > 0}
    title={m.config_set_title()}
  >
    {#each data.sets as s}
      <option value={s.id}>{stripPobText(s.title ?? m.config_set_default())}</option>
    {/each}
  </select>
{/if}
<button class="btn sm ghost" onclick={() => build.run(() => engine.createConfigSet())}>{m.common_new()}</button>
<button class="btn sm ghost" onclick={() => build.run(() => engine.copyConfigSet())}>{m.common_copy_button()}</button>
<button
  class="btn sm ghost"
  onclick={() => {
    draft = data.activeSet?.title ?? "";
    renaming = true;
  }}>{m.common_rename()}</button
>
<button class="btn sm ghost" disabled={data.sets.length <= 1} onclick={() => data.activeSet && build.run(() => engine.deleteConfigSet(data.activeSet!.id))}>{m.common_delete()}</button>

<style>
  .setsel {
    width: 160px;
    flex: none;
  }
</style>
