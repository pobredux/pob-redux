<script lang="ts">
  import { untrack } from "svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import type { BossEntry, BossLibrary, SidebarEnemy } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { tierArt, tierLabel } from "$lib/enemy";
  import { m } from "$lib/paraglide/messages";

  let {
    enemy,
    lib,
    onpick,
    onclose,
  }: {
    enemy: SidebarEnemy;
    lib: BossLibrary | null;
    onpick: (p: { boss?: string; penalty?: number; monster?: string }) => void;
    onclose: () => void;
  } = $props();

  let search = $state("");

  const monster = $derived(enemy.monster);
  const camp = $derived(enemy.campaign);
  const offer = $derived(camp && (monster || enemy.boss !== "None" || enemy.penalty !== camp.penalty) ? camp : null);

  const groups = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const out: { act: number; bosses: BossEntry[] }[] = [];
    for (const b of lib?.bosses ?? []) {
      if (q && !b.name.toLowerCase().includes(q) && !b.area.toLowerCase().includes(q)) continue;
      let g = out.at(-1);
      if (g?.act !== b.act) out.push((g = { act: b.act, bosses: [] }));
      g.bosses.push(b);
    }
    return out;
  });

  const anchor = untrack(() => enemy.monster?.id ?? lib?.bosses.find((b) => b.act === enemy.act)?.id ?? null);

  const reveal = (node: HTMLElement) => node.scrollIntoView({ block: "center" });
  const focus = (node: HTMLElement) => node.focus();
</script>

{#snippet resist(value: number, element: string)}
  <span class="r num {element}" class:zero={value === 0}>{value}%</span>
{/snippet}

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<div class="modal">
  <div class="panel dialog enemydlg" class:full={!!lib} role="dialog" aria-modal="true" aria-label={m.enemy_dialog_title()}>
    <div class="head">
      <span class="label">{m.enemy_dialog_title()}</span>
      {#if offer}
        <button
          class="btn ghost sm"
          title={m.sidebar_enemy_offer_title({ level: build.info?.level ?? enemy.level, act: offer.act })}
          onclick={() => onpick({ boss: "None", penalty: offer.penalty })}
        >
          {m.sidebar_enemy_offer({ act: offer.act })}
        </button>
      {/if}
    </div>

    <div class="tiers">
      {#each enemy.bosses as t (t.val)}
        <button class="tier" class:on={!monster && t.val === enemy.boss} aria-pressed={!monster && t.val === enemy.boss} onclick={() => onpick({ boss: t.val })}>
          <img src={tierArt(t.val)} alt="" />
          <span>{tierLabel(t.val, t.label)}</span>
        </button>
      {/each}
    </div>

    <div class="row">
      <span class="sub">{m.sidebar_enemy_penalty()}</span>
      <span class="seg">
        {#each enemy.penalties as p (p.val)}
          <button class:on={p.val === enemy.penalty} aria-pressed={p.val === enemy.penalty} onclick={() => onpick({ penalty: p.val })}>{p.label}</button>
        {/each}
      </span>
    </div>

    {#if lib}
      <div class="row">
        <span class="sub">{m.bosses_title()}</span>
        <input class="input grow" placeholder={m.bosses_search()} aria-label={m.bosses_search()} bind:value={search} {@attach focus} />
      </div>

      <div class="list">
        <div class="grid hdr" aria-hidden="true">
          <span>{m.bosses_col_boss()}</span>
          <span class="r">{m.ov_level()}</span>
          <span class="r">{m.ov_armour()}</span>
          <span class="r">{m.ov_evasion()}</span>
          <span class="r">{m.ov_fire()}</span>
          <span class="r">{m.ov_cold()}</span>
          <span class="r">{m.ov_lightning()}</span>
          <span class="r">{m.ov_chaos()}</span>
        </div>
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each groups as g (g.act)}
            <div class="gh">{g.act >= 10 ? m.bosses_endgame() : m.bosses_act({ act: g.act })}</div>
            {#each g.bosses as b (b.id)}
              <button
                class="grid row"
                class:on={b.id === monster?.id}
                aria-pressed={b.id === monster?.id}
                onclick={() => onpick({ monster: b.id })}
                {@attach b.id === anchor && reveal}
              >
                <span class="nm">
                  <span class="bn">{b.name}</span>
                  {#if b.pinnacle}<span class="tag">{m.bosses_pinnacle()}</span>{/if}
                  <span class="ar">{b.area}</span>
                </span>
                <span class="r num">{b.level}</span>
                <span class="r num">{b.armour}</span>
                <span class="r num">{b.evasion}</span>
                {@render resist(b.fire, "fire")}
                {@render resist(b.cold, "cold")}
                {@render resist(b.lightning, "lightning")}
                {@render resist(b.chaos, "chaos")}
              </button>
            {/each}
          {:else}
            <div class="dim small pad">{m.common_nothing_matches()}</div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="foot">
      {#if lib?.version}<span class="dim small">{m.bosses_note({ version: lib.version })}</span>{/if}
      <button class="btn primary" onclick={onclose}>{m.common_close()}</button>
    </div>
  </div>
</div>

<style>
  .modal {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
    z-index: 6;
  }
  .enemydlg {
    width: 780px;
    max-width: calc(100vw - 48px);
    max-height: 84vh;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .enemydlg.full {
    height: min(84vh, 860px);
  }
  .head,
  .row,
  .foot {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .head,
  .foot {
    justify-content: space-between;
  }
  .foot {
    margin-top: -4px;
  }
  .foot .btn {
    margin-left: auto;
  }
  .sub {
    flex: none;
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .row .grow {
    flex: 1;
  }
  .tiers {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 8px;
  }
  .tier {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .tier img {
    flex: none;
    width: 32px;
    height: 32px;
  }
  .tier:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .tier.on {
    border-color: var(--line-3, var(--line-2));
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .seg {
    display: inline-flex;
    flex-wrap: wrap;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .seg button {
    padding: 4px 10px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    cursor: var(--cursor-pointer, pointer);
  }
  .seg button:hover {
    color: var(--fg-0);
  }
  .seg button.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .list {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: -6px;
  }
  .grid {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 44px 60px 60px 46px 46px 66px 50px;
    align-items: baseline;
    gap: 8px;
  }
  .hdr {
    padding: 0 10px;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .r {
    text-align: right;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .gh {
    position: sticky;
    top: 0;
    padding: 6px 10px 4px;
    font-size: var(--fs-xs);
    font-weight: 600;
    color: var(--fg-2);
    background: var(--bg-1);
    border-bottom: 1px solid var(--line-0);
  }
  .row.grid {
    width: 100%;
    padding: 4px 10px;
    background: none;
    border: 0;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .row.grid:hover,
  .row.grid:focus-visible {
    outline: none;
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .row.grid.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .nm {
    display: flex;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
    white-space: nowrap;
  }
  .bn {
    flex: none;
  }
  .ar {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .tag {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .fire {
    color: var(--c-fire);
  }
  .cold {
    color: var(--c-cold);
  }
  .lightning {
    color: var(--c-lightning);
  }
  .chaos {
    color: var(--c-chaos);
  }
  .zero {
    color: var(--fg-3);
  }
  .pad {
    padding: 8px 10px;
  }
</style>
