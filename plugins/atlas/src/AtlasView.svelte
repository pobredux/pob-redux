<script lang="ts">
  import { currentGame, m, pluginHost, type Game } from "$lib/plugin-api";
  import AtlasPlanner from "./AtlasPlanner.svelte";
  import { Atlas } from "./planner.svelte";
  import type { AtlasFile } from "./types";

  const host = pluginHost("atlas");
  const game = $derived(currentGame.id);

  let loaded = $state.raw<{ game: Game; atlas: Atlas | null; error: string | null } | null>(null);

  $effect(() => {
    const g = game;
    let stale = false;
    host.json<AtlasFile>(`${g}/atlas.json`).then(
      (data) => {
        if (!stale) loaded = { game: g, atlas: new Atlas(data), error: null };
      },
      (e: unknown) => {
        if (!stale) loaded = { game: g, atlas: null, error: e instanceof Error ? e.message : String(e) };
      },
    );
    return () => {
      stale = true;
    };
  });
</script>

{#if loaded?.game === game && loaded.atlas}
  {#key loaded}
    <AtlasPlanner atlas={loaded.atlas} {host} />
  {/key}
{:else}
  <p class="state">{loaded?.game === game && loaded.error ? m.atlas_load_failed({ error: loaded.error }) : m.atlas_loading()}</p>
{/if}

<style>
  .state {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 100%;
    margin: 0;
    padding: 24px;
    color: var(--fg-2);
    text-align: center;
  }
</style>
