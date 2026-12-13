<script lang="ts">
  import { engine, type BossLibrary } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import Switcher from "./Switcher.svelte";
  import EnemyDialog from "./EnemyDialog.svelte";
  import { bossArt, tierArt, tierLabel } from "$lib/enemy";
  import { m } from "$lib/paraglide/messages";

  const enemy = $derived(build.sidebar?.enemy);
  const monster = $derived(enemy?.monster ?? null);

  let lib = $state<BossLibrary | null>(null);
  let open = $state(false);

  $effect(() => {
    if (!enemy?.hasMonsters || lib) return;
    engine
      .listBosses()
      .then((r) => (lib = r))
      .catch((e) => (build.error = String(e)));
  });

  const title = $derived(
    monster?.name ?? (enemy ? tierLabel(enemy.boss, enemy.bosses.find((b) => b.val === enemy.boss)?.label ?? enemy.boss) : ""),
  );
  const art = $derived(monster ? bossArt(monster) : tierArt(enemy?.boss ?? "None"));
  const detail = $derived(
    !enemy ? "" : enemy.penalty ? m.sidebar_enemy_detail({ level: enemy.level, penalty: enemy.penalty }) : m.sidebar_enemy_detail_none({ level: enemy.level }),
  );
</script>

{#if enemy && !build.blank}
  <div class="enemy">
    <Switcher {title} {detail} {art} label={m.sidebar_enemy_title()} sections={[]} onactivate={() => (open = true)} />
  </div>
  {#if open}
    <EnemyDialog
      {enemy}
      lib={enemy.hasMonsters ? lib : null}
      onpick={(p) => build.run(() => engine.setEnemy(p))}
      onclose={() => (open = false)}
    />
  {/if}
{/if}

<style>
  .enemy {
    margin-top: 2px;
  }
</style>
