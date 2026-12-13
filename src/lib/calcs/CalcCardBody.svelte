<script lang="ts">
  import type { CalcSection } from "$lib/engine.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { sideHint } from "$lib/side-hint";
  import { calcLabel } from "$lib/pob-labels";
  import { m } from "$lib/paraglide/messages";
  import { calcsData as data, type CalcActor } from "./data.svelte";
  import { calcsUi } from "./ui.svelte";
  import CalcEffectChip from "./CalcEffectChip.svelte";
  import {
    calcCellText,
    calcRowLabel,
    calcSubsectionLabel,
    calcWords,
    chargeArtName,
    compactHitDamage,
    currentChargeCount,
    damageTakenHeroes,
    isAttributeRequirementRow,
    isHitDamageHero,
    isPromotedDamageTakenSubsection,
    isSkillHitDamageRow,
    matcher,
    subsectionHasContent,
  } from "./format";

  let { sec, needle = "", actor }: { sec: CalcSection; needle?: string; actor?: CalcActor } = $props();

  const ui = calcsUi();
  const match = $derived(matcher(needle));
  const head = $derived(sec.subSections[0]!);
  const damageHeroes = $derived(damageTakenHeroes(sec).filter((hero) => !needle || match.sectionHit(sec) || match.hit(hero.label)));
  const bodySubSections = $derived(
    sec.subSections.filter((sub) => subsectionHasContent(sub) && !isPromotedDamageTakenSubsection(sec, sub.label) && (!needle || match.subHit(sec, sub))),
  );
</script>

<div class="cardbody">
  {#if sec.id === "HitDamage"}
    <div class="hit-heroes">
      {#each sec.subSections as sub (sub.index)}
        {#each sub.rows.filter((row) => isHitDamageHero(sec, row) && match.rowShown(sec, sub, row)) as row (row.index)}
          {@const cell = row.cells[0]}
          {#if cell}
            {@const pinned = ui.pinned(sec, sub.index, row.index, cell.index, actor)}
            <button
              class="stat-hero"
              class:link={cell.hasBreakdown}
              class:pinned
              aria-pressed={pinned}
              disabled={!cell.hasBreakdown}
              onmouseenter={(e) => cell.hasBreakdown && ui.show(e.currentTarget, sec, sub.index, row.index, cell.index, stripPobText(calcLabel(row.label ?? "")), false, actor)}
              onmouseleave={() => ui.leave()}
              onclick={(e) => ui.show(e.currentTarget, sec, sub.index, row.index, cell.index, stripPobText(calcLabel(row.label ?? "")), true, actor)}
            >
              {#if pinned}<span class="pinmark hero-pin" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={12} /></span>{/if}
              <span class="stat-hero-label"><PobText text={calcLabel(row.label ?? "")} /></span>
              <span class="stat-hero-value num"><PobText text={cell.text} /></span>
            </button>
          {/if}
        {/each}
      {/each}
    </div>
  {/if}
  {#if damageHeroes.length > 0}
    <div class="damage-heroes">
      {#each damageHeroes as hero (hero.key)}
        {@const pinned = ui.pinned(sec, hero.sub, hero.row, hero.col, actor)}
        <button
          class="stat-hero"
          class:link={hero.hasBreakdown}
          class:pinned
          aria-pressed={pinned}
          disabled={!hero.hasBreakdown}
          onmouseenter={(e) => hero.hasBreakdown && ui.show(e.currentTarget, sec, hero.sub, hero.row, hero.col, stripPobText(hero.label), false, actor)}
          onmouseleave={() => ui.leave()}
          onclick={(e) => ui.show(e.currentTarget, sec, hero.sub, hero.row, hero.col, stripPobText(hero.label), true, actor)}
        >
          {#if pinned}<span class="pinmark hero-pin" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={12} /></span>{/if}
          <span class="stat-hero-label"><PobText text={hero.label} /></span>
          <span class="stat-hero-value num"><PobText text={hero.value} /></span>
        </button>
      {/each}
    </div>
  {/if}
  {#each bodySubSections as sub, si (sub.index)}
    {@const cols = Math.max(1, ...sub.rows.map((r) => r.cells.length))}
    {@const chargeArt = chargeArtName(sec, sub.label)}
    <div class="subsection" class:charge-subsection={chargeArt != null}>
      {#if sub.index !== head.index}
        <div class="subhead" class:first={si === 0} class:match={match.hit(sub.label)}>
          <span class="sublabel"><PobText text={calcSubsectionLabel(sec, sub.label)} /></span>
          {#if sub.extra && !(sec.id === "DamageTaken" && sub.label === 'Effective "Health" Pool')}
            <span class="extra num"><PobText text={calcWords(sub.extra)} /></span>
          {/if}
        </div>
      {/if}
      <div class="tablewrap side-hint">
        <div class="rows" class:wide={cols > 1} class:hscroll={cols > 1} style:--cols={cols} style:--colw={`${Math.round((sub.colWidth ?? 95) * 0.72)}px`} {@attach cols > 1 && sideHint}>
          {#each sub.rows.filter((row) => !isHitDamageHero(sec, row) && !isAttributeRequirementRow(sec, row) && (!row.label || match.rowShown(sec, sub, row))) as row, ri (row.index)}
            <div class="crow" class:small={row.textSize != null && row.textSize < 16} class:head={ri === 0 && !row.label && row.cells.length > 1} class:match={match.hit(row.label)}>
              <span class="rlabel">{#if row.label}<PobText text={calcRowLabel(sec, row.label)} />{/if}</span>
              {#each row.cells as cell, i (cell.index)}
                {@const span = cols > 1 && i === row.cells.length - 1 && row.cells.length < cols}
                {@const pinned = ui.pinned(sec, sub.index, row.index, cell.index, actor)}
                <button
                  class="cell num"
                  class:link={cell.hasBreakdown}
                  class:pinned
                  class:span
                  aria-pressed={pinned}
                  disabled={!cell.hasBreakdown}
                  title={isSkillHitDamageRow(sec, row) && !cell.hasBreakdown ? stripPobText(calcWords(cell.text)) : undefined}
                  style:grid-column={span ? `${i + 2} / -1` : null}
                  onmouseenter={(e) => cell.hasBreakdown && ui.show(e.currentTarget, sec, sub.index, row.index, cell.index, stripPobText(`${calcLabel(sub.label)}: ${calcLabel(row.label ?? "")}`), false, actor)}
                  onmouseleave={() => ui.leave()}
                  onclick={(e) => ui.show(e.currentTarget, sec, sub.index, row.index, cell.index, stripPobText(`${calcLabel(sub.label)}: ${calcLabel(row.label ?? "")}`), true, actor)}
                >
                  <span class="ct">
                    {#if cell.text}
                      {#if isSkillHitDamageRow(sec, row)}
                        {compactHitDamage(cell.text)}
                      {:else}
                        <PobText text={calcCellText(sec, sub, row, cell.index, cell.text)} />
                      {/if}
                    {/if}
                  </span>
                  {#if pinned}<span class="pinmark cell-pin" title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={10} /></span>{/if}
                </button>
              {/each}
            </div>
          {/each}
        </div>
      </div>
      {#if chargeArt}
        <CalcEffectChip charge label={stripPobText(calcLabel(sub.label))} art={data.effectArt[chargeArt]} count={currentChargeCount(sub)} />
      {/if}
    </div>
  {/each}
</div>

<style>
  .extra {
    font-size: var(--fs-xs);
    color: var(--fg-0);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cardbody {
    padding: 0;
  }
  .hit-heroes,
  .damage-heroes {
    display: grid;
    gap: 8px;
    padding: 10px 12px 4px;
  }
  .hit-heroes {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .hit-heroes .stat-hero:only-child {
    grid-column: 1 / -1;
  }
  .damage-heroes {
    grid-template-columns: repeat(6, minmax(0, 1fr));
  }
  @container (width < 900px) {
    .damage-heroes {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  @container (width < 520px) {
    .damage-heroes {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
  .stat-hero {
    appearance: none;
    position: relative;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 10px 12px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-2);
    color: var(--fg-0);
    font: inherit;
    text-align: center;
  }
  .stat-hero-label {
    color: var(--fg-2);
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .stat-hero.pinned .stat-hero-label {
    max-width: calc(100% - 18px);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    transform: translateX(-7px);
  }
  .stat-hero-value {
    max-width: 100%;
    font-size: 22px;
    font-weight: 700;
    line-height: 1.15;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .stat-hero.link {
    cursor: var(--cursor-pointer, pointer);
  }
  .stat-hero.link:hover {
    border-color: var(--line-2);
    background: var(--bg-hover);
  }
  .subhead {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 8px;
    padding: 8px 12px 4px 14px;
    margin-top: 6px;
    border-top: 1px solid var(--line-0);
  }
  .subhead.first {
    border-top: 0;
  }
  .subsection {
    min-width: 0;
  }
  .charge-subsection {
    position: relative;
  }
  .charge-subsection .rows {
    padding-right: 82px;
  }
  .sublabel {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  /* One grid per subsection, so a table's columns line up across its rows as PoB draws them. */
  .rows {
    display: grid;
    grid-template-columns: minmax(130px, max-content) minmax(0, 1fr);
    column-gap: 8px;
    align-items: baseline;
    padding: 6px 12px 8px 14px;
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  .tablewrap {
    --side-fade-bg: var(--bg-1);
  }
  .tablewrap::before {
    display: none;
  }
  .rows.wide {
    grid-template-columns: minmax(130px, 1.35fr) repeat(var(--cols), minmax(max-content, 1fr));
    column-gap: 0;
    overflow-x: auto;
  }
  .crow {
    display: contents;
  }
  .crow.small {
    font-size: var(--fs-xs);
  }
  .crow.head > * {
    color: var(--fg-2);
    font-size: var(--fs-xs);
    padding-bottom: 4px;
    border-bottom: 1px solid var(--line-0);
  }
  .crow.head > .rlabel {
    border-bottom: 0;
  }
  .wide .crow:nth-child(even) > * {
    background: var(--bg-2);
  }
  .rlabel {
    grid-column: 1;
    padding: 2px 0;
    color: var(--fg-2);
  }
  .wide .rlabel {
    position: sticky;
    left: 0;
    z-index: 1;
    align-self: stretch;
    padding: 2px 8px 2px 6px;
    background: var(--bg-1);
    /* Sticky stops at the scroller's padding edge, so the shadow covers the padding strip. */
    box-shadow: -14px 0 0 var(--bg-1);
  }
  .crow.match > .rlabel,
  .subhead.match .sublabel {
    color: var(--fg-0);
    background: color-mix(in oklab, var(--focus) 22%, var(--bg-1));
  }
  .cell {
    appearance: none;
    position: relative;
    border: 0;
    background: none;
    padding: 2px 4px;
    color: var(--fg-0);
    font-size: inherit;
    line-height: inherit;
    text-align: left;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rows:not(.wide) .cell {
    white-space: normal;
    overflow: visible;
  }
  .wide .cell {
    padding: 2px 10px 2px 8px;
    text-align: right;
    overflow: visible;
  }
  .wide .cell.span {
    text-align: left;
  }
  /* Keep PoB's value-column floor inside the cell. */
  .wide .ct {
    display: inline-block;
    min-width: var(--colw);
  }
  .cell.link {
    cursor: var(--cursor-pointer, pointer);
    border-radius: 3px;
  }
  .cell.link:hover {
    color: var(--focus);
    background: var(--bg-hover);
  }
  .pinmark {
    display: grid;
    place-items: center;
    color: var(--focus);
  }
  .hero-pin {
    position: absolute;
    top: 6px;
    right: 6px;
  }
  .cell-pin {
    position: absolute;
    top: 50%;
    right: 5px;
    transform: translateY(-50%);
  }
  /* Sit inside the 10px right padding so pinned numbers stay on their column. */
  .wide .cell-pin {
    right: 0;
  }
</style>
