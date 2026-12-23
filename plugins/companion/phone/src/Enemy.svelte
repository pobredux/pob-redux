<script lang="ts">
  import type { BossEntry } from "$lib/engine.svelte";
  import { bossArt, tierArt } from "$lib/enemy-art";
  import Choice, { type Option } from "./Choice.svelte";
  import { phone } from "./data.svelte";
  import Picker from "./Picker.svelte";
  import Sheet from "./Sheet.svelte";

  $effect(() => phone.need("sidebar"));

  const TIERS: Record<string, string> = { None: "Normal monster", Boss: "Boss", Pinnacle: "Pinnacle boss", Uber: "Uber pinnacle boss" };

  let open = $state(false);
  let search = $state("");

  const enemy = $derived(phone.enemy);
  const monster = $derived(enemy?.monster ?? null);
  const tierName = (val: string, label: string) => TIERS[val] ?? label;
  const title = $derived(monster?.name ?? (enemy ? tierName(enemy.boss, enemy.bosses.find((b) => b.val === enemy.boss)?.label ?? enemy.boss) : ""));
  const detail = $derived(
    !enemy ? "" : enemy.penalty ? `Level ${enemy.level}, ${enemy.penalty}% resistance penalty` : `Level ${enemy.level}, no resistance penalty`,
  );
  const camp = $derived(enemy?.campaign ?? null);
  const offer = $derived(camp && enemy && (monster || enemy.boss !== "None" || enemy.penalty !== camp.penalty) ? camp : null);

  const split = (label: string) => label.match(/^(.*?)\s*\((.+)\)$/)?.slice(1) ?? [label, ""];

  const pick = async (p: { boss?: string; penalty?: number; monster?: string }, close = true) => {
    if ((await phone.change("set_enemy", p)) && close) open = false;
  };

  const tiers = $derived<Option[]>(
    (enemy?.bosses ?? []).map((t) => ({
      key: t.val,
      label: tierName(t.val, t.label),
      src: tierArt(t.val),
      checked: !monster && t.val === enemy?.boss,
      onpick: () => pick({ boss: t.val }),
    })),
  );

  const groups = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const out: { act: number; bosses: BossEntry[] }[] = [];
    for (const b of phone.bosses ?? []) {
      if (q && !b.name.toLowerCase().includes(q) && !b.area.toLowerCase().includes(q)) continue;
      let g = out.at(-1);
      if (g?.act !== b.act) out.push((g = { act: b.act, bosses: [] }));
      g.bosses.push(b);
    }
    return out;
  });
  const bossOptions = (list: BossEntry[]): Option[] =>
    list.map((b) => ({
      key: b.id,
      label: b.name,
      tag: b.pinnacle ? "Pinnacle" : undefined,
      detail: `${b.area}, level ${b.level}`,
      src: bossArt(b),
      checked: b.id === monster?.id,
      onpick: () => pick({ monster: b.id }),
    }));
</script>

{#if enemy}
  <Picker src={monster ? bossArt(monster) : tierArt(enemy.boss)} {title} {detail} label="Enemy" onclick={() => (open = true)} />
{/if}

<Sheet bind:open title="Enemy">
  {#if enemy}
    {#if offer}
      <button type="button" class="offer" onclick={() => pick({ boss: "None", penalty: offer.penalty })}>
        Use Act {offer.act} settings
        <span>A normal monster at your level, with the Act {offer.act} resistance penalty</span>
      </button>
    {/if}
    <Choice title="Enemy type" options={tiers} />
    {#if enemy.penalties.length > 1}
      <h3>Your resistance penalty</h3>
      <div class="seg" role="group" aria-label="Your resistance penalty">
        {#each enemy.penalties as p (p.val)}
          {const [name, pct] = $derived(split(p.label))}
          <button type="button" class={{ on: p.val === enemy.penalty }} aria-pressed={p.val === enemy.penalty} onclick={() => pick({ penalty: p.val }, false)}>
            <span>{name}</span>{#if pct}<span class="pct num">{pct}</span>{/if}
          </button>
        {/each}
      </div>
    {/if}
    {#if phone.bosses?.length}
      <h3>Bosses</h3>
      <input class="search" type="search" placeholder="Search bosses or areas" aria-label="Search bosses or areas" bind:value={search} />
      {#each groups as g (g.act)}
        <Choice title={g.act >= 10 ? "Endgame" : `Act ${g.act}`} options={bossOptions(g.bosses)} />
      {:else}
        <p class="none">No boss matches.</p>
      {/each}
    {/if}
    {#if phone.error}<p class="bad" role="alert">{phone.error}</p>{/if}
  {/if}
</Sheet>

<style>
  h3 {
    margin: 18px 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  .offer {
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 100%;
    margin-bottom: 14px;
    padding: 10px 12px;
    border: 1px solid var(--line-2);
    border-radius: 8px;
    background: var(--bg-2);
    color: var(--fg-0);
    font: inherit;
    font-size: 15px;
    font-weight: 600;
    text-align: left;
  }
  .offer span {
    font-size: 13px;
    font-weight: 400;
    color: var(--fg-3);
  }
  .seg {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 1px;
    border: 1px solid var(--line-1);
    border-radius: 8px;
    background: var(--line-1);
    overflow: hidden;
  }
  .seg button {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 1px;
    min-height: 52px;
    border: 0;
    background: var(--bg-1);
    color: var(--fg-2);
    font: inherit;
    font-size: 14px;
  }
  .seg button:last-child:nth-child(4n + 3) {
    grid-column: span 2;
  }
  .seg .pct {
    font-size: 12px;
    color: var(--fg-3);
  }
  .seg button.on {
    background: var(--bg-3);
    color: var(--fg-0);
    font-weight: 600;
  }
  .seg button.on .pct {
    color: var(--fg-1);
  }
  .search {
    width: 100%;
    min-height: 44px;
    margin-bottom: 4px;
    padding: 0 12px;
    border: 1px solid var(--line-1);
    border-radius: 8px;
    background: var(--bg-0);
    color: var(--fg-0);
    font: inherit;
    font-size: 16px;
  }
  .none {
    color: var(--fg-3);
    font-size: 14px;
  }
  .bad {
    margin: 12px 0 0;
    color: var(--bad);
    font-size: 14px;
  }
</style>
