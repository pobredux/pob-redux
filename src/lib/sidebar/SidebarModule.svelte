<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { build } from "$lib/state/build.svelte";
  import { groupSidebar } from "$lib/sidebar-groups";
  import { m } from "$lib/paraglide/messages";
  import { SidebarBreakdown } from "./breakdown.svelte";
  import SidebarCardBody from "./SidebarCardBody.svelte";
  import SidebarBreakdownPop from "./SidebarBreakdownPop.svelte";

  let { section }: { section: string } = $props();

  let el = $state<HTMLElement>();
  const bd = new SidebarBreakdown(() => el);
  const side = $derived(build.sidebar);
  const kind = $derived(section === "warnings" ? "warnings" : section === "notcounted" ? "notcounted" : "stats");
  const sec = $derived(kind === "stats" && side ? groupSidebar(side.rows).find((s) => s.key === section) : undefined);
  const empty = $derived(kind === "stats" ? !sec : kind === "warnings" ? !side?.warnings.length : !side?.notCounted?.count);
</script>

{#if build.info}
  <div class={["sec scroll-hint", { busy: build.busy > 0 }]} bind:this={el} {@attach scrollHint}>
    {#if empty}
      <p class="empty">{m.layout_section_empty()}</p>
    {:else}
      <SidebarCardBody {kind} {sec} {bd} />
    {/if}
  </div>
  <SidebarBreakdownPop {bd} />
{/if}

<style>
  .sec {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg-1);
    transition: opacity 120ms;
  }
  .sec.busy {
    opacity: 0.6;
    transition-delay: 500ms;
  }
  .empty {
    margin: 0;
    padding: 16px 14px;
    color: var(--fg-3);
    font-size: var(--fs-sm);
  }
</style>
