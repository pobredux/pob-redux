<script lang="ts">
  import type { CalcEffect } from "$lib/engine.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { wheelX } from "$lib/wheel-x";
  import { calcsData as data } from "./data.svelte";
  import CalcEffectChip from "./CalcEffectChip.svelte";

  let { effects = data.effects }: { effects?: CalcEffect[] } = $props();
</script>

{#if effects.length > 0}
  <div class="effectbar" role="list" {@attach wheelX}>
    {#each effects as effect (`${effect.kind}:${effect.name}`)}
      <CalcEffectChip label={gameLocale.gem(effect.name)} art={data.effectArt[effect.artName]} count={effect.count} debuff={effect.kind === "debuff"} />
    {/each}
  </div>
{/if}

<style>
  .effectbar {
    flex: none;
    min-width: 0;
    min-height: 68px;
    display: flex;
    align-items: flex-start;
    gap: 6px;
    /* Count badges hang 8px below the icons; reserve that space plus breathing room. */
    padding: 2px 2px 18px;
    overflow-x: auto;
  }
</style>
