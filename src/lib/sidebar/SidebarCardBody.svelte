<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import { build } from "$lib/state/build.svelte";
  import type { SidebarSection } from "$lib/sidebar-groups";
  import { statLabelText } from "$lib/pob-labels";
  import { stripPobText } from "$lib/pobtext";
  import { pobWarningText } from "$lib/engine-text";
  import { m } from "$lib/paraglide/messages";
  import { rowTitle, type SidebarBreakdown } from "./breakdown.svelte";

  let { kind, sec, bd }: { kind: "stats" | "warnings" | "notcounted"; sec?: SidebarSection; bd: SidebarBreakdown } = $props();

  const side = $derived(build.sidebar);
  const fullDps = $derived(sec?.key === "fulldps");

  function sourceText(lhs: string | null) {
    const text = stripPobText(lhs).trim();
    return text.startsWith("from ") ? m.sidebar_dps_from({ skill: text.slice(5) }) : text;
  }

  // PoB emits "label:" / "value" pairs plus header rows (only lhs) and spacer rows (no text).
  function rowKind(r: { lhs: string | null; rhs: string | null; align: string | null }) {
    if (!r.lhs && !r.rhs) return "space";
    if (r.align === "CENTER_X") return "center";
    if (r.lhs && !r.rhs) return "head";
    return "row";
  }
</script>

{#if sec}
  <div class="cardbody">
    {#each sec.items as { row: r, index: rowIndex } (rowIndex)}
      {const k = $derived(rowKind(r))}
      {#if k === "space"}
        <div class={["space", { rule: fullDps }]}></div>
      {:else if k === "head"}
        <div class="shead"><PobText text={r.lhs} /></div>
      {:else if k === "center" && fullDps}
        <div class="ssub">{sourceText(r.lhs)}</div>
      {:else if k === "center"}
        <div class="scenter"><PobText text={r.lhs} defaultColor="var(--fg-2)" /></div>
      {:else}
        {const pinned = $derived(bd.pinned?.row === rowIndex + 1)}
        <div
          class={["srow", { hasbd: r.hasBreakdown, total: r.stat === "FullDPS" }]}
          aria-pressed={pinned}
          role="button"
          tabindex={r.hasBreakdown ? 0 : -1}
          onmouseenter={(e) => r.hasBreakdown && bd.show(e.clientY, rowIndex + 1, rowTitle(r.lhs), false)}
          onmouseleave={() => bd.leave()}
          onclick={(e) => r.hasBreakdown && bd.show(e.clientY, rowIndex + 1, rowTitle(r.lhs), true)}
          onkeydown={(e) => e.key === "Enter" && r.hasBreakdown && bd.show(200, rowIndex + 1, rowTitle(r.lhs), true)}
        >
          <span class="k">
            {#if fullDps}
              {stripPobText(statLabelText(r.lhs)).replace(/:\s*$/, "")}
            {:else}
              <PobText text={statLabelText(r.lhs).replace(/:\s*$/, "")} defaultColor="var(--fg-1)" />
            {/if}
          </span>
          <span class="svalue">
            <span class="v num"><PobText text={r.rhs} /></span>
            {#if pinned}<span class="pinmark" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={11} /></span>{/if}
          </span>
        </div>
      {/if}
    {/each}
  </div>
{:else if kind === "warnings" && side}
  <div class="cardbody warnings">
    {#each side.warnings as w}
      <div class="warn">{pobWarningText(w)}</div>
    {/each}
  </div>
{:else if kind === "notcounted" && side?.notCounted}
  {const nc = $derived(side.notCounted)}
  <div class="cardbody notcounted">
    {#each [...nc.items.map((x) => ({ key: x.slot, head: x.slot, sub: stripPobText(x.name), lines: x.lines })), ...nc.nodes.map((x) => ({ key: String(x.id), head: x.name ?? "", sub: "", lines: x.choose ? [m.sidebar_choice_not_picked()] : x.lines }))] as src (src.key)}
      <div class="ncsrc">
        <div class="nchead">{src.head}{#if src.sub}<span class="dim">{`, ${src.sub}`}</span>{/if}</div>
        {#each src.lines as l}<div class="ncline">{l}</div>{/each}
      </div>
    {/each}
  </div>
{/if}

<style>
  .cardbody {
    padding: 5px 10px 6px 14px;
  }
  .space {
    height: 7px;
  }
  .space.rule {
    height: 0;
    margin: 5px 0;
    border-top: 1px solid var(--line-1);
  }
  .shead {
    padding: 8px 0 3px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  .scenter {
    text-align: center;
    font-size: var(--fs-xs);
    padding: 1px 0;
  }
  .ssub {
    padding: 0 0 3px;
    font-size: var(--fs-xs);
    line-height: 14px;
    color: var(--fg-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .srow {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 10px;
    padding: 1px 0;
    font-size: var(--fs-sm);
    line-height: 17px;
    border-radius: 2px;
  }
  .srow .k {
    color: var(--fg-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .srow.total .k {
    color: var(--fg-0);
  }
  .srow.total {
    font-weight: 600;
  }
  .srow .v {
    white-space: nowrap;
    color: var(--fg-0);
  }
  .svalue {
    flex: none;
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .pinmark {
    display: grid;
    place-items: center;
    color: var(--focus);
  }
  .srow.hasbd {
    cursor: var(--cursor-arrow, default);
  }
  .srow.hasbd:hover {
    background: var(--bg-2);
    margin: 0 -6px;
    padding: 1px 6px;
  }
  .warnings {
    display: flex;
    flex-direction: column;
    padding-top: 0;
    padding-bottom: 0;
  }
  .warn {
    padding: 6px 0;
    font-size: var(--fs-sm);
    color: var(--warn);
    line-height: 1.35;
  }
  .warn + .warn {
    border-top: 1px solid var(--line-1);
  }
  .notcounted {
    display: flex;
    flex-direction: column;
    padding-top: 0;
    padding-bottom: 0;
  }
  .ncsrc {
    padding: 6px 0;
    font-size: var(--fs-xs);
    line-height: 1.35;
  }
  .ncsrc + .ncsrc {
    border-top: 1px solid var(--line-1);
  }
  .nchead {
    color: var(--fg-1);
  }
  .ncline {
    color: var(--bad);
  }
</style>
