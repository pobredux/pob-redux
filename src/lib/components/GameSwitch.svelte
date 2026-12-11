<script lang="ts">
  import { build } from "$lib/state/build.svelte";
  import { game, GAMES, GAME_LABEL, GAME_SHORT } from "$lib/state/game.svelte";
  import { m } from "$lib/paraglide/messages";
</script>

<div class="games" role="group" aria-label={m.builds_game()}>
  {#each GAMES as g (g)}
    <button
      class="gb"
      class:on={game.current === g}
      aria-pressed={game.current === g}
      aria-label={GAME_LABEL[g]}
      title={GAME_LABEL[g]}
      disabled={game.switching || build.busy > 0}
      onclick={() => game.choose(g)}
    >
      {GAME_SHORT[g]}
    </button>
  {/each}
</div>

<style>
  .games {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-0);
  }
  .gb {
    appearance: none;
    height: 24px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .gb:hover:not(:disabled) {
    color: var(--fg-0);
  }
  .gb.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .gb:disabled:not(.on) {
    opacity: var(--fade-off);
    cursor: var(--cursor-arrow, default);
  }
  .gb:focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
</style>
