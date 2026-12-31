<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import { appOptions } from "$lib/state/options.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import type { CampaignReward } from "$lib/engine.svelte";
  import { configData as data } from "./data.svelte";
  import { withReward } from "./rewards";

  const rewards = $derived(data.rewards?.rewards ?? []);
  const taken = $derived(data.rewards?.taken ?? "");
  const saved = $derived(appOptions.values?.campaignRewards ?? "");
  const stats = (lines: string[]) => lines.map((l) => gameLocale.statLine(l)).join(", ");

  function change(r: CampaignReward, effect: number | null) {
    data.setRewards(withReward(rewards, r.id, effect));
  }
</script>

{#if !rewards.length}
  {#if data.rewards}<p class="empty">{m.config_rewards_old_tree()}</p>{/if}
{:else}
  <div class="bar">
    <button class="btn sm" disabled={rewards.every((r) => r.taken)} onclick={() => data.setRewards("all")}>{m.config_rewards_all()}</button>
    <button class="btn sm ghost" disabled={!taken} onclick={() => data.setRewards("")}>{m.config_rewards_none()}</button>
    {#if saved && saved !== taken}
      <button class="btn sm ghost" onclick={() => data.setRewards(saved)}>{m.config_rewards_use_default()}</button>
    {/if}
  </div>
  <label class="row default">
    <span>{m.config_rewards_default()}</span>
    <input type="checkbox" checked={!!taken && saved === taken} disabled={!taken} onchange={(e) => void appOptions.set({ campaignRewards: e.currentTarget.checked ? taken : "" })} />
  </label>
  {#each rewards as r (r.id)}
    {#if r.options.length}
      <label class={["row pick", { set: r.taken }]} title={r.source.join("\n")}>
        <span class="name">{gameLocale.passive(r.name)}</span>
        <select class="select sm" value={r.taken ? String(r.effect) : ""} onchange={(e) => change(r, e.currentTarget.value ? Number(e.currentTarget.value) : null)}>
          <option value="">{m.config_rewards_not_taken()}</option>
          {#each r.options as o (o.effect)}<option value={String(o.effect)}>{stats(o.stats)}</option>{/each}
        </select>
      </label>
    {:else}
      <label class={["row", { set: r.taken }]} title={r.source.join("\n")}>
        <span class="text"><span class="name">{gameLocale.passive(r.name)}</span><span class="stats">{stats(r.stats)}</span></span>
        <input type="checkbox" checked={r.taken} onchange={(e) => change(r, e.currentTarget.checked ? 0 : null)} />
      </label>
    {/if}
  {/each}
{/if}

<style>
  .bar {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 8px 12px;
  }
  .row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 5px 12px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-2);
    min-height: 32px;
    cursor: var(--cursor-pointer, pointer);
  }
  .row:hover {
    background: var(--bg-hover);
    color: var(--fg-1);
  }
  .row.set {
    background: var(--bg-2);
    color: var(--fg-0);
  }
  .row.default {
    color: var(--fg-1);
    border-bottom: 1px solid var(--line-1);
  }
  .row.pick {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    padding-bottom: 7px;
  }
  .text {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.35;
  }
  .stats {
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .select.sm {
    width: 100%;
    height: 22px;
    font-size: var(--fs-xs);
  }
  input[type="checkbox"] {
    flex: none;
    accent-color: var(--fg-0);
  }
  .empty {
    margin: 0;
    padding: 12px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
</style>
