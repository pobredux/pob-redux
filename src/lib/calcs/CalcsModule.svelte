<script lang="ts">
  import { untrack } from "svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { sideHint } from "$lib/side-hint";
  import { build } from "$lib/state/build.svelte";
  import CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
  import { m } from "$lib/paraglide/messages";
  import { calcsData as data } from "./data.svelte";
  import { provideCalcsUi } from "./ui.svelte";
  import { sectionHasContent } from "./format";
  import CalcsToolbar from "./CalcsToolbar.svelte";
  import CalcEffects from "./CalcEffects.svelte";
  import CalcCardBody from "./CalcCardBody.svelte";

  let { section }: { section: string } = $props();

  const ui = provideCalcsUi();
  data.use();
  const id = untrack(() => section);
  const sec = $derived(data.sections.find((s) => s.id === id));
</script>

{#if id === "controls"}
  <div class="controls">
    <CalcsToolbar />
    <div class="effects scroll-hint" {@attach scrollHint}><CalcEffects /></div>
  </div>
{:else}
  <div class="secwrap side-hint">
    <div class="sec scroll-hint hscroll" {@attach scrollHint} {@attach sideHint}>
      {#if sec && sectionHasContent(sec)}
        <CalcCardBody {sec} />
      {:else if data.loaded}
        <p class="empty">{m.layout_section_empty()}</p>
      {/if}
    </div>
  </div>
  <CalcBreakdownWindows bind:this={ui.breakdowns} revision={build.rev} onpinnedchange={(keys) => (ui.pinnedKeys = keys)} />
{/if}

<style>
  .controls {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
  }
  .effects {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 10px 12px 0;
  }
  .secwrap {
    --side-fade-bg: var(--bg-1);
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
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
