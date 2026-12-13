<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import Switcher, { type SwitcherSection } from "./Switcher.svelte";
  import { m } from "$lib/paraglide/messages";

  const enemy = $derived(build.sidebar?.enemy);
  const camp = $derived(enemy?.campaign);

  const bossName = (val: string, fallback: string) =>
    ({ None: m.sidebar_enemy_none(), Boss: m.sidebar_enemy_boss(), Pinnacle: m.sidebar_enemy_pinnacle(), Uber: m.sidebar_enemy_uber() })[val] ?? fallback;

  const title = $derived(enemy ? bossName(enemy.boss, enemy.bosses.find((b) => b.val === enemy.boss)?.label ?? enemy.boss) : "");
  const detail = $derived(
    !enemy ? "" : enemy.penalty ? m.sidebar_enemy_detail({ level: enemy.level, penalty: enemy.penalty }) : m.sidebar_enemy_detail_none({ level: enemy.level }),
  );

  function set(p: { boss?: string; penalty?: number }) {
    build.run(() => engine.setEnemy(p));
  }

  const sections = $derived.by<SwitcherSection[]>(() => {
    if (!enemy) return [];
    return [
      {
        key: "enemy",
        title: m.sidebar_enemy_section(),
        options: enemy.bosses.map((b) => ({ key: b.val, label: bossName(b.val, b.label), plain: true, checked: b.val === enemy.boss, onpick: () => set({ boss: b.val }) })),
      },
      {
        key: "penalty",
        title: m.sidebar_enemy_penalty(),
        options: enemy.penalties.map((p) => ({
          key: String(p.val),
          label: p.label,
          plain: true,
          checked: p.val === enemy.penalty,
          hint: camp && p.val === camp.penalty ? m.sidebar_enemy_your_level() : undefined,
          onpick: () => set({ penalty: p.val }),
        })),
      },
    ];
  });
</script>

{#if enemy && !build.blank}
  <div class="enemy">
    <Switcher {title} {detail} icon="crosshair-simple" label={m.sidebar_enemy_title()} {sections} />
    {#if camp?.offer}
      <button
        class="offer"
        title={m.sidebar_enemy_offer_title({ level: build.info?.level ?? enemy.level, act: camp.act })}
        onclick={() => set({ boss: "None", penalty: camp.penalty })}
      >
        {m.sidebar_enemy_offer({ act: camp.act })}
      </button>
    {/if}
  </div>
{/if}

<style>
  .enemy {
    display: flex;
    flex-direction: column;
    margin-top: 2px;
  }
  .offer {
    appearance: none;
    align-self: flex-start;
    margin: -2px 0 2px 50px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-xs);
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  .offer:hover:not(:disabled) {
    color: var(--fg-0);
    text-decoration-color: currentColor;
  }
  .offer:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: 2px;
  }
</style>
