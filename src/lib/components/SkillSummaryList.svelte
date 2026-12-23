<script lang="ts">
  import type { BuildSummary, GemInfo, SocketGroup } from "$lib/engine.svelte";
  import { formatNumber } from "$lib/i18n/format";
  import { gemArtNames } from "$lib/item-art";
  import { m } from "$lib/paraglide/messages";
  import { parsePobText, stripPobText } from "$lib/pobtext";
  import { gameLocale } from "$lib/state/game-locale.svelte";

  type SkillRow = BuildSummary["skills"][number];

  let {
    rows,
    groups,
    art,
    game,
    spirit = null,
    limit,
    compact = false,
    onselect,
    onmore,
    ongemhover,
    onleave,
  }: {
    rows: SkillRow[];
    groups: SocketGroup[];
    art: Record<string, string>;
    game: "poe1" | "poe2";
    spirit?: { used: number; total: number; unreserved: number } | null;
    limit?: number;
    compact?: boolean;
    onselect: (group: number) => void;
    onmore?: () => void;
    ongemhover: (e: MouseEvent | FocusEvent, group: number, gemIndex: number, anchor?: Element | null) => void;
    onleave: () => void;
  } = $props();

  const groupMap = $derived(new Map(groups.map((g) => [g.index, g])));
  const shown = $derived(limit != null ? rows.slice(0, limit) : rows);

  const gemColour = (gem: GemInfo) => parsePobText(`${gem.color ?? "^7"}.`)[0]?.color ?? "var(--fg-2)";
  const fmtInt = (v: number) => formatNumber(v, { maximumFractionDigits: 0 });

  function activeGemOf(groupIndex: number, skill: string): GemInfo | undefined {
    const actives = groupMap.get(groupIndex)?.gems.filter((x) => !x.support) ?? [];
    const name = stripPobText(skill);
    return actives.find((x) => (x.name ?? x.nameSpec) === name) ?? actives[0];
  }

  function supportsOf(groupIndex: number): GemInfo[] {
    return groupMap.get(groupIndex)?.gems.filter((x) => x.support && x.enabled !== false) ?? [];
  }

  function iconOf(groupIndex: number, skill: string): string | undefined {
    const names = [
      stripPobText(skill),
      ...(groupMap.get(groupIndex)?.gems.filter((x) => !x.support).map((x) => x.nameSpec ?? x.name) ?? []),
    ].filter((x): x is string => !!x);
    return names.map((x) => art[x]).find(Boolean);
  }

  function supportIconOf(gem: GemInfo): string | undefined {
    return gemArtNames(game, gem).map((x) => art[x]).find(Boolean);
  }
</script>

<div class={["skills", { compact }]}>
  {#each shown as r, i (`${r.group}:${r.skill}:${i}`)}
    {const icon = $derived(iconOf(r.group, r.skill))}
    {const activeGem = $derived(activeGemOf(r.group, r.skill))}
    {const supports = $derived(supportsOf(r.group))}
    {#if r.press === "persistent" && (i === 0 || shown[i - 1].press !== "persistent")}
      <div class="grp">
        <span>{m.ov_persistent()}</span>
        {#if game === "poe2" && spirit}
          <span class={{ neg: spirit.unreserved < 0 }}>
            {m.ov_spirit_used({ used: fmtInt(spirit.used), total: fmtInt(spirit.total) })}
          </span>
        {/if}
      </div>
    {/if}
    <div class={["sk", { main: r.main }]} aria-current={r.main ? "true" : undefined}>
      <button
        type="button"
        class="head"
        onclick={() => onselect(r.group)}
        onmouseenter={(e) => activeGem && ongemhover(e, r.group, activeGem.index, e.currentTarget)}
        onmouseleave={onleave}
        onfocus={(e) => activeGem && ongemhover(e, r.group, activeGem.index, e.currentTarget)}
        onblur={onleave}
      >
        <span class="ic">
          {#if icon}
            <img src={icon} alt="" />
          {:else if activeGem}
            <span class="ic-dot" style:background={gemColour(activeGem)}></span>
          {/if}
        </span>
        <span class="g">{gameLocale.gem(stripPobText(r.skill))}</span>
      </button>
      {#if supports.length}
        <div class="sups">
          {#each supports as sup (sup.index)}
            {const supIcon = $derived(supportIconOf(sup))}
            <button
              type="button"
              class="sup"
              onclick={() => onselect(r.group)}
              onmouseenter={(e) => ongemhover(e, r.group, sup.index, e.currentTarget)}
              onmouseleave={onleave}
              onfocus={(e) => ongemhover(e, r.group, sup.index, e.currentTarget)}
              onblur={onleave}
            >
              <span class="sic">
                {#if supIcon}
                  <img src={supIcon} alt="" />
                {:else}
                  <span class="sic-dot" style:background={gemColour(sup)}></span>
                {/if}
              </span>
              <span class="sname">{gameLocale.gem(sup.nameSpec ?? sup.name)}</span>
            </button>
          {/each}
        </div>
      {/if}
    </div>
  {/each}
  {#if limit != null && rows.length > limit && onmore}
    <button type="button" class="more" onclick={onmore}>{m.ov_more_skills({ count: rows.length - limit })}</button>
  {/if}
</div>

<style>
  .skills {
    display: flex;
    flex-direction: column;
  }
  .grp {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 7px 12px 4px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-2);
    font-weight: 600;
  }
  .compact .grp {
    padding: 4px 10px;
    font-size: var(--fs-2xs);
    background: var(--bg-2);
  }
  .grp .neg {
    color: var(--bad);
  }
  .sk {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 12px;
    border-top: 1px solid var(--line-0);
  }
  .compact .sk {
    gap: 3px;
    padding: 5px 9px;
  }
  .sk:first-child {
    border-top: 0;
  }
  .sk.main {
    background: color-mix(in oklab, var(--c-gem) 9%, transparent);
  }
  .head {
    appearance: none;
    display: flex;
    align-items: center;
    gap: 8px;
    width: fit-content;
    max-width: 100%;
    padding: 1px 4px 1px 0;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .compact .head {
    gap: 6px;
    font-size: var(--fs-xs);
  }
  .head:hover {
    background: var(--bg-hover);
  }
  .ic {
    flex: none;
    width: 18px;
    height: 18px;
    display: grid;
    place-items: center;
  }
  .compact .ic {
    width: 16px;
    height: 16px;
  }
  .ic img {
    width: 100%;
    height: 100%;
    border-radius: 3px;
  }
  .ic-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .g {
    color: var(--c-gem);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sk.main .g {
    font-weight: 600;
  }
  .sups {
    --link: 15px;
    --row: 18px;
    --wire: var(--line-2);
    position: relative;
    display: flex;
    flex-wrap: wrap;
    gap: 2px var(--link);
    margin-left: 9px;
    padding-left: var(--link);
  }
  .compact .sups {
    --link: 12px;
    --row: 17px;
    margin-left: 8px;
  }
  .sk.main .sups {
    --wire: color-mix(in oklab, var(--c-gem) 45%, var(--line-2));
  }
  .sups::before,
  .sup::before {
    content: "";
    position: absolute;
    background: var(--wire);
    pointer-events: none;
  }
  .sups::before {
    top: -3px;
    bottom: calc(var(--row) / 2 - 1px);
    left: 0;
    width: 1px;
  }
  .sup::before {
    top: calc(var(--row) / 2);
    left: calc(var(--link) * -1);
    width: calc(var(--link) - 1px);
    height: 1px;
  }
  .sup {
    appearance: none;
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 100%;
    height: var(--row);
    padding: 1px 4px 1px 2px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    line-height: 1.35;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .compact .sup {
    gap: 3px;
    padding: 1px 3px 1px 1px;
    font-size: 11px;
    line-height: 1.3;
  }
  .sup:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .sic {
    flex: none;
    width: 14px;
    height: 14px;
    display: grid;
    place-items: center;
  }
  .compact .sic {
    width: 13px;
    height: 13px;
  }
  .sic img {
    width: 100%;
    height: 100%;
    border-radius: 2px;
    object-fit: contain;
  }
  .sic-dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }
  .sname {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .more {
    appearance: none;
    display: block;
    width: 100%;
    padding: 6px 12px 6px 38px;
    border: 0;
    border-top: 1px solid var(--line-0);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .more:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
</style>
