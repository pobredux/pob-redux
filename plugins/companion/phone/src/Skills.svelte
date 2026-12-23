<script lang="ts">
  import type { GemInfo, SocketGroup, Tooltip } from "$lib/engine.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { call } from "./api";
  import { skillArt } from "./art";
  import { phone } from "./data.svelte";
  import Img from "./Img.svelte";
  import Pob from "./Pob.svelte";
  import Sheet from "./Sheet.svelte";
  import Tip from "./Tip.svelte";

  $effect(() => phone.need("core"));
  $effect(() => phone.need("skills"));

  const press = $derived(new Map((phone.summary?.skills ?? []).map((r) => [r.group, r.press])));
  const main = $derived(phone.skills?.mainSocketGroup ?? phone.info?.mainSocketGroup ?? 0);
  const kind = (g: SocketGroup) => (g.grantedBy ? "granted" : press.get(g.index) === "persistent" ? "persistent" : "active");
  const sections = $derived.by(() => {
    const groups = (phone.skills?.socketGroups ?? []).filter((g) => g.gems.length);
    const order = (g: SocketGroup) => Number(g.index !== main) * 2 + Number(!g.enabled);
    const pick = (k: string) => groups.filter((g) => kind(g) === k).sort((a, b) => order(a) - order(b) || a.index - b.index);
    return [
      { title: "Active", groups: pick("active") },
      { title: "Always on", groups: pick("persistent") },
      { title: "From items and passives", groups: pick("granted") },
    ].filter((s) => s.groups.length);
  });

  let expanded = $state<Set<number>>(new Set());
  const isOpen = (g: SocketGroup) => (expanded.has(g.index) ? g.index !== main : g.index === main);
  const toggle = (g: SocketGroup) => {
    const next = new Set(expanded);
    if (next.has(g.index)) next.delete(g.index);
    else next.add(g.index);
    expanded = next;
  };

  const activeGem = (g: SocketGroup) => g.gems.find((x) => !x.support) ?? g.gems[0];
  const title = (g: SocketGroup) => g.displayLabel ?? g.label ?? activeGem(g)?.name ?? activeGem(g)?.nameSpec ?? `Group ${g.index}`;
  const supports = (g: SocketGroup) => g.gems.filter((x) => x.support).length;
  const gemLine = (x: GemInfo) => [x.level != null ? `Level ${x.level}` : null, x.quality ? `${x.quality}% quality` : null].filter(Boolean).join(", ");

  let open = $state(false);
  let sheetTitle = $state("");
  let tip = $state<Tooltip | null | "error">(null);
  async function show(g: SocketGroup, x: GemInfo) {
    sheetTitle = x.name ?? x.nameSpec ?? "Gem";
    tip = null;
    open = true;
    try {
      tip = await call<Tooltip>("gem_tooltip", { groupIndex: g.index, gemIndex: x.index });
    } catch {
      tip = "error";
    }
  }
</script>

{#if !phone.skills}
  <p class="wait">Loading skills…</p>
{:else if !sections.length}
  <p class="wait">This build has no skills yet.</p>
{:else}
  {#each sections as sec (sec.title)}
    <h2>{sec.title}</h2>
    <ul class="groups">
      {#each sec.groups as g (g.index)}
        {const on = $derived(isOpen(g))}
        <li class={{ off: !g.enabled }}>
          <button type="button" class="head" aria-expanded={on} onclick={() => toggle(g)}>
            <Img class="gicon" src={skillArt(phone.game, [activeGem(g)?.name ?? "", title(g)])} />
            <span class="what">
              <span class="name">{title(g)}</span>
              <span class="meta">
                {#if g.index === main}<span class="main">Main</span>{/if}
                {supports(g) === 1 ? "1 support" : `${supports(g)} supports`}{#if !g.enabled}, off{/if}
              </span>
            </span>
            <Icon name={on ? "caret-down" : "caret-right"} size={16} />
          </button>
          {#if on}
            <ul class="gems">
              {#each g.gems as x (x.index)}
                <li class={{ off: !x.enabled }}>
                  <button type="button" onclick={() => show(g, x)} class={{ support: x.support }}>
                    <span class="gname"><Pob text={`${x.color ?? ""}${x.name ?? x.nameSpec ?? "Unknown gem"}`} /></span>
                    <span class="gl num">{gemLine(x)}</span>
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </li>
      {/each}
    </ul>
  {/each}
{/if}

<Sheet bind:open title={sheetTitle}>
  <Tip {tip} />
</Sheet>

<style>
  .wait {
    color: var(--fg-3);
    margin: 16px 0;
  }
  h2 {
    margin: 20px 0 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .groups {
    border-top: 1px solid var(--line-1);
  }
  .groups > li {
    border-bottom: 1px solid var(--line-1);
  }
  .off {
    opacity: var(--fade-off);
  }
  .head {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 56px;
    padding: 6px 2px;
    border: 0;
    background: none;
    font: inherit;
    color: var(--fg-0);
    text-align: left;
  }
  .head :global(svg) {
    color: var(--fg-3);
    flex: none;
  }
  :global(.gicon) {
    width: 36px;
    height: 36px;
    flex: none;
    border-radius: 4px;
    background: var(--bg-2);
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .name {
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--fg-3);
  }
  .main {
    padding: 0 6px;
    border: 1px solid var(--line-2);
    border-radius: 4px;
    color: var(--fg-1);
    font-size: 12px;
    line-height: 18px;
  }
  .gems {
    padding: 0 0 8px 46px;
  }
  .gems button {
    display: flex;
    flex-direction: column;
    gap: 1px;
    width: 100%;
    min-height: 44px;
    justify-content: center;
    padding: 4px 0;
    border: 0;
    border-top: 1px solid var(--line-0);
    background: none;
    font: inherit;
    text-align: left;
  }
  .gname {
    font-size: 14px;
  }
  .support .gname {
    padding-left: 10px;
  }
  .gl {
    font-size: 12px;
    color: var(--fg-3);
  }
  .support .gl {
    padding-left: 10px;
  }
</style>
