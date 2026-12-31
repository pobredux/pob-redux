<script lang="ts">
  import { untrack } from "svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { m } from "$lib/paraglide/messages";
  import { configData as data } from "./data.svelte";
  import SetPicker from "$lib/components/SetPicker.svelte";
  import ConfigOptions from "./ConfigOptions.svelte";
  import ConfigCustomMods from "./ConfigCustomMods.svelte";
  import ConfigRewards from "./ConfigRewards.svelte";

  let { section }: { section: string } = $props();

  data.use();
  const id = untrack(() => section);
  const group = $derived(id === "controls" || id === "custom" || id === "rewards" ? null : data.groups().find((g) => g.key === id));
</script>

{#if id === "controls"}
  <div class="sets">
    <SetPicker kind="config" sets={data.sets} />
  </div>
{:else}
  <div class="sec scroll-hint" {@attach scrollHint}>
    {#if id === "custom"}
      <ConfigCustomMods />
    {:else if id === "rewards"}
      <ConfigRewards />
    {:else if group}
      <ConfigOptions items={group.items} />
    {:else if data.loaded}
      <p class="empty">{m.layout_section_empty()}</p>
    {/if}
  </div>
{/if}

<style>
  .sets {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    background: var(--bg-1);
  }
  .sec {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg-1);
  }
  .empty {
    margin: 0;
    padding: 16px 14px;
    color: var(--fg-3);
    font-size: var(--fs-sm);
  }
</style>
