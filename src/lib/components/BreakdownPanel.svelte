<script lang="ts">
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { untrack } from "svelte";
  import { engine, type BreakdownLink, type BreakdownSection, type Tooltip } from "$lib/engine.svelte";
  import { stripPobText } from "$lib/pobtext";
  import PobText from "./PobText.svelte";
  import PobTooltip from "./PobTooltip.svelte";
  import NodeTooltip from "./NodeTooltip.svelte";
  import { m } from "$lib/paraglide/messages";
  import { calcLabel } from "$lib/pob-labels";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { build } from "$lib/state/build.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { loadTree } from "$lib/tree/load";
  import type { TNode } from "$lib/tree/model";

  let { sections }: { sections: BreakdownSection[] } = $props();

  const rangeGuide = convertFileSrc("Assets/range_guide.png", "pobasset");
  const gameUi = convertFileSrc("Assets/game_ui_small.png", "pobasset");

  type TableSection = Extract<BreakdownSection, { type: "table" }>;

  function linkIndex(section: TableSection) {
    return new Map((section.links ?? []).map((link) => [`${link.row}:${link.col}`, link]));
  }

  let itemTip = $state<{ tt: Tooltip; anchor: DOMRect } | null>(null);
  let nodeTip = $state<{ node: TNode; anchor: DOMRect } | null>(null);
  let nodeTipEl = $state<HTMLDivElement | null>(null);
  let nodePos = $state({ left: 0, top: 0 });
  const itemTipCache = new Map<string, Tooltip>();
  let tipTimer = 0;
  let tipRequest = 0;

  function showLink(event: MouseEvent | FocusEvent, link: BreakdownLink) {
    hideLink();
    const target = event.currentTarget as HTMLElement;
    const request = tipRequest;
    tipTimer = window.setTimeout(async () => {
      try {
        if (link.nodeId != null) {
          const version = build.tree?.treeVersion;
          const node = version ? (await loadTree(version)).model.nodes.get(link.nodeId) : undefined;
          if (node && request === tipRequest) nodeTip = { node, anchor: target.getBoundingClientRect() };
        } else if (link.itemId != null) {
          const key = `${build.rev}:${link.itemId}:${link.slot ?? ""}`;
          const tt = itemTipCache.get(key) ?? (await engine.itemTooltip({ itemId: link.itemId, slotName: link.slot ?? undefined }));
          itemTipCache.set(key, tt);
          if (request === tipRequest) itemTip = { tt, anchor: target.getBoundingClientRect() };
        }
      } catch {}
    }, 120);
  }

  function hideLink() {
    tipRequest++;
    clearTimeout(tipTimer);
    itemTip = null;
    nodeTip = null;
  }

  function openLink(link: BreakdownLink, label: string) {
    hideLink();
    if (link.nodeId != null) goTo("tree", { view: "tree", node: link.nodeId, name: stripPobText(label).trim() });
    else if (link.itemId != null) goTo("items", { view: "items", item: link.itemId });
  }

  $effect(() => {
    sections;
    untrack(hideLink);
  });

  $effect(() => {
    const tip = nodeTip;
    const el = nodeTipEl;
    if (!tip) return;
    const pad = 8;
    const gap = 6;
    const width = el?.offsetWidth ?? 0;
    const height = el?.offsetHeight ?? 0;
    const right = tip.anchor.right + gap;
    nodePos = {
      left: right + width <= window.innerWidth - pad ? right : Math.max(pad, tip.anchor.left - gap - width),
      top: Math.max(pad, Math.min(tip.anchor.top, window.innerHeight - height - pad)),
    };
  });

  // The breakdown popups use backdrop-filter, which would make a fixed tooltip inside them position and clip against the popup.
  function toBody(node: HTMLElement) {
    document.body.appendChild(node);
    return () => node.remove();
  }

  function visibleColumns(section: TableSection) {
    return section.cols.filter((column) => section.rows.some((row) => stripPobText(row[column.key] ?? "").trim().length > 0));
  }

  function cellWraps(value: string) {
    const text = stripPobText(value).trim();
    return text.length > 32 || (text.length > 22 && text.includes(" "));
  }

  function plainLine(line: string) {
    return stripPobText(line).trim();
  }

  function isFormulaLine(line: string) {
    const text = plainLine(line);
    return /^[=×x÷+]/.test(text) || /\s(?:=|×|x|÷)\s/.test(text);
  }

  function isNoteLine(line: string) {
    const text = plainLine(line);
    return /^\(.+\)$/.test(text) || /^note:/i.test(text);
  }

  const LEADING_CODES = /^((?:\^x[0-9a-fA-F]{6}|\^\d)*)([\s\S]*)$/;

  function locSourceCell(value: string): string {
    if (!value || !gameLocale.active) return calcLabel(value);
    const [, codes, rest] = LEADING_CODES.exec(value)!;
    const trimmed = rest.trim();
    if (!trimmed) return value;
    const passive = gameLocale.passive(trimmed);
    if (passive !== trimmed) return codes + passive;
    const unique = gameLocale.unique(trimmed);
    if (unique !== trimmed) return codes + unique;
    const gem = gameLocale.gem(trimmed);
    if (gem !== trimmed) return codes + gem;
    const base = gameLocale.base(trimmed);
    if (base !== trimmed) return codes + base;
    return calcLabel(value);
  }

  function locCell(value: string, key: string): string {
    if (!value) return value;
    if (key === "sourceName" || key === "source" || key === "name") return locSourceCell(value);
    if (key === "type" || key === "stat" || key === "flags" || key === "tags") return calcLabel(value);
    return value;
  }

  function radiusPath(radius: number) {
    if (!Number.isFinite(radius) || radius <= 0) return "";
    const points: string[] = [];
    const cos45 = Math.cos(Math.PI / 4);
    const cos35 = Math.cos(Math.PI * 0.195);
    const sin35 = Math.sin(Math.PI * 0.195);
    for (let degrees = 0; degrees <= 360; degrees += 2) {
      const angle = degrees / 180 * Math.PI;
      const x = Math.sin(angle) * radius;
      const y = Math.cos(angle) * radius;
      const cameraX = (x - y) * cos45;
      const cameraY = -5.33 - (y + x) * cos45 * cos35;
      const cameraZ = 122 + (y + x) * cos45 * sin35;
      const screenX = 240 + cameraX / cameraZ * 1.27 * 270;
      const screenY = 135 + cameraY / cameraZ * 1.27 * 270;
      points.push(`${degrees === 0 ? "M" : "L"}${screenX.toFixed(1)} ${screenY.toFixed(1)}`);
    }
    return `${points.join(" ")} Z`;
  }
</script>

<div class="bd">
  {#each sections as s}
    {#if s.type === "text"}
      <div class="txt" class:big={s.size >= 16}>
        {#each s.lines as line, i}
          <div
            class="tl"
            class:lead={i === 0 && s.lines.length > 1}
            class:formula={isFormulaLine(line)}
            class:note={isNoteLine(line)}
          ><PobText text={line} calcs /></div>
        {/each}
      </div>
    {:else if s.type === "table"}
      {@const columns = visibleColumns(s)}
      {@const links = linkIndex(s)}
      <div class="tbl">
        {#if s.label}<div class="tlabel"><PobText text={calcLabel(s.label)} calcs /></div>{/if}
        <div class="table-scroll">
          <table>
            <thead>
              <tr>
                {#each columns as c}
                  <th class:r={c.right} scope="col"><PobText text={calcLabel(c.label)} calcs /></th>
                {/each}
              </tr>
            </thead>
            <tbody>
              {#each s.rows as row, rowIndex}
                <tr>
                  {#each columns as c}
                    {@const link = links.get(`${rowIndex}:${c.key}`)}
                    <td class:r={c.right} class:wrap={cellWraps(row[c.key] ?? "")}>
                      {#if link}
                        <button
                          type="button"
                          class="src-link"
                          onmouseenter={(e) => showLink(e, link)}
                          onfocus={(e) => showLink(e, link)}
                          onmouseleave={hideLink}
                          onblur={hideLink}
                          onclick={() => openLink(link, row[c.key] ?? "")}
                        ><PobText text={locCell(row[c.key] ?? "", c.key)} calcs /></button>
                      {:else}
                        <PobText text={locCell(row[c.key] ?? "", c.key)} calcs />
                      {/if}
                    </td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if s.footer}<div class="tfoot"><PobText text={calcLabel(s.footer)} calcs /></div>{/if}
      </div>
    {:else if s.type === "radius"}
      <figure class="radius">
        <div class="radius-visual">
          <img class="range-guide" src={rangeGuide} alt="" />
          <svg viewBox="0 0 480 270" aria-hidden="true">
            <path d={radiusPath(s.radius)} />
          </svg>
          <img class="game-ui" src={gameUi} alt="" />
        </div>
        <figcaption>{m.breakdown_radius({ radius: s.radius })}</figcaption>
      </figure>
    {/if}
  {/each}
  {#if sections.length === 0}
    <div class="dim small">{m.breakdown_none()}</div>
  {/if}
  <div class="hover-layer" {@attach toBody}>
    {#if itemTip}
      <PobTooltip lines={itemTip.tt.lines} header={itemTip.tt.header} runic={itemTip.tt.runic} uniqueGem={itemTip.tt.uniqueGem} itemArt={itemTip.tt.itemArt} x={itemTip.anchor.right} y={itemTip.anchor.top} anchor={itemTip.anchor} />
    {/if}
    {#if nodeTip}
      {@const id = String(nodeTip.node.id)}
      <NodeTooltip
        node={nodeTip.node}
        fixed
        bind:el={nodeTipEl}
        left={nodePos.left}
        top={nodePos.top}
        override={build.tree?.overrides?.[id]}
        notCalc={new Set(build.tree?.unsupported?.[id] ?? [])}
      />
    {/if}
  </div>
</div>

<style>
  .bd {
    display: flex;
    flex-direction: column;
    gap: 16px;
    font-size: var(--fs-xs);
    line-height: 1.5;
  }
  .txt {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 10px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-1);
    background: var(--bg-2);
  }
  .tl {
    color: var(--fg-1);
    white-space: pre-wrap;
  }
  .txt.big .tl:not(.note) {
    font-size: var(--fs-sm);
  }
  .tl.lead {
    margin-bottom: 3px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--line-1);
    color: var(--fg-0);
    font-weight: 700;
  }
  .tl.formula {
    padding-left: 8px;
    color: var(--fg-0);
    font-family: var(--font-num);
  }
  .tl.note {
    margin-top: 3px;
    color: var(--fg-2);
    font-size: var(--fs-2xs);
    font-style: italic;
  }
  .tbl {
    margin-top: 3px;
  }
  .tlabel {
    margin: 0 2px 7px;
    color: var(--fg-0);
    font-size: var(--fs-sm);
    font-weight: 700;
  }
  .table-scroll {
    overflow-x: auto;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-1);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-family: var(--font-num);
    font-size: var(--fs-2xs);
  }
  th {
    padding: 7px 9px;
    border-right: 1px solid var(--line-1);
    border-bottom: 1px solid var(--line-2);
    background: var(--bg-3);
    color: var(--fg-0);
    font-family: var(--font-ui);
    font-weight: 600;
    text-align: left;
    white-space: nowrap;
  }
  td {
    padding: 6px 9px;
    border-top: 1px solid var(--line-0);
    border-right: 1px solid var(--line-0);
    background: var(--bg-1);
    color: var(--fg-1);
    white-space: nowrap;
    vertical-align: top;
  }
  td.wrap {
    min-width: 140px;
    max-width: 300px;
    white-space: normal;
    overflow-wrap: anywhere;
    line-height: 1.4;
  }
  tbody tr:first-child td {
    border-top: 0;
  }
  tbody tr:nth-child(even) td {
    background: var(--bg-2);
  }
  tbody tr:hover td {
    background: var(--bg-hover);
  }
  th:last-child,
  td:last-child {
    border-right: 0;
  }
  .src-link {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    text-align: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .src-link:hover,
  .src-link:focus-visible {
    text-decoration: underline;
  }
  .hover-layer {
    position: fixed;
    inset: 0;
    z-index: 60;
    pointer-events: none;
  }
  .r {
    text-align: right;
  }
  .tfoot {
    margin-top: 7px;
    padding: 7px 9px;
    border-radius: var(--r-1);
    background: var(--bg-2);
    color: var(--fg-2);
    white-space: pre-wrap;
  }
  .small {
    font-size: var(--fs-xs);
  }
  .radius {
    margin: 0;
  }
  .radius-visual {
    position: relative;
    width: min(480px, 100%);
    aspect-ratio: 16 / 9;
    overflow: hidden;
    border: 1px solid var(--line-2);
    background: var(--bg-0);
  }
  .radius-visual img,
  .radius-visual svg {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }
  .range-guide {
    filter: brightness(0.75);
  }
  .radius-visual svg path {
    fill: var(--focus);
    fill-opacity: 0.33;
  }
  .game-ui {
    pointer-events: none;
  }
  .radius figcaption {
    margin-top: 6px;
    color: var(--fg-1);
    font-size: var(--fs-xs);
    font-weight: 600;
  }
</style>
