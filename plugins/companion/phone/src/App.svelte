<script lang="ts">
  import { onMount } from "svelte";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import { auth, unpair } from "./api";
  import { classArt } from "./art";
  import Config from "./Config.svelte";
  import { phone, type Tab } from "./data.svelte";
  import Gear from "./Gear.svelte";
  import Img from "./Img.svelte";
  import Overview from "./Overview.svelte";
  import Skills from "./Skills.svelte";
  import Tree from "./Tree.svelte";

  const TABS: { id: Tab; label: string; icon: IconName }[] = [
    { id: "overview", label: "Overview", icon: "squares-four" },
    { id: "tree", label: "Tree", icon: "graph" },
    { id: "gear", label: "Gear", icon: "sword" },
    { id: "skills", label: "Skills", icon: "diamonds-four" },
    { id: "config", label: "Config", icon: "sliders-horizontal" },
  ];
  const saved = sessionStorage.getItem("pobredux-phone-tab") as Tab | null;
  let tab = $state<Tab>(TABS.some((t) => t.id === saved) ? saved! : "overview");
  $effect(() => sessionStorage.setItem("pobredux-phone-tab", tab));

  onMount(() => phone.connect());
  $effect(() => {
    if (phone.lost && auth.paired) unpair();
  });
  $effect(() => phone.need("core"));

  const info = $derived(phone.info);
  const asc = $derived(info?.ascendClassName && info.ascendClassName !== "None" ? info.ascendClassName : null);
  const portrait = $derived.by(() => {
    if (!info) return null;
    const cls = phone.classes.find((c) => c.name === info.className);
    const ids = (name: string) => [cls?.ascendancies.find((a) => a.name === name)?.internalId, name.replace(/\s+/g, "")].filter((x): x is string => !!x);
    return classArt(phone.game, asc ? ids(asc) : [], (cls?.ascendancies ?? []).flatMap((a) => ids(a.name)));
  });
</script>

{#if !auth.token || phone.lost}
  <main class="gone">
    <h1>PoB Redux</h1>
    <p>{!phone.lost ? "This page needs the link from the QR code." : auth.paired ? "PoB Redux no longer knows this phone." : "This link no longer works because the phone server stopped or restarted."}</p>
    <p>Open Tools, then Phone, in PoB Redux and scan the code again.</p>
  </main>
{:else}
  <div class="shell">
    <header>
      {#if info}
        <Img class="portrait" src={portrait} />
        <div class="who">
          <h1>{info.name || "Unnamed build"}</h1>
          <p class="num">Level {info.level} {asc ?? info.className}</p>
        </div>
      {:else}
        <div class="who"><h1>PoB Redux</h1></div>
      {/if}
      <span class={["live", { on: phone.live }]} role="status" aria-label={phone.live ? "Connected to PoB Redux" : "Reconnecting to PoB Redux"}></span>
    </header>

    {#if phone.failed}<p class="busy" role="status">PoB Redux did not answer. Trying again.</p>{/if}

    <main class={{ flush: tab === "tree" }}>
      {#if tab === "overview"}
        <Overview />
      {:else if tab === "tree"}
        <Tree />
      {:else if tab === "gear"}
        <Gear />
      {:else if tab === "skills"}
        <Skills />
      {:else}
        <Config />
      {/if}
    </main>

    <nav aria-label="Sections">
      {#each TABS as t (t.id)}
        <button type="button" class={{ on: tab === t.id }} aria-current={tab === t.id ? "page" : undefined} onclick={() => (tab = t.id)}>
          <Icon name={t.icon} size={22} />
          <span>{t.label}</span>
        </button>
      {/each}
    </nav>
  </div>
{/if}

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100dvh;
  }
  header {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: calc(8px + env(safe-area-inset-top)) 16px 8px;
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-0);
  }
  header :global(.portrait) {
    width: 36px;
    height: 36px;
    flex: none;
    border-radius: 50%;
    background: var(--bg-2);
    object-fit: cover;
  }
  .who {
    flex: 1;
    min-width: 0;
  }
  h1 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--fg-0);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .who p {
    margin: 1px 0 0;
    font-size: 13px;
    color: var(--fg-3);
  }
  .live {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--fg-4);
  }
  .live.on {
    background: var(--ok);
  }
  .busy {
    flex: none;
    margin: 0;
    padding: 6px 16px;
    border-bottom: 1px solid var(--line-1);
    color: var(--warn);
    font-size: 13px;
  }
  main {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0 16px 24px;
    overscroll-behavior: contain;
  }
  main.flush {
    padding: 0;
    overflow: hidden;
  }
  nav {
    flex: none;
    display: grid;
    grid-template-columns: repeat(5, 1fr);
    padding-bottom: env(safe-area-inset-bottom);
    border-top: 1px solid var(--line-1);
    background: var(--bg-1);
  }
  nav button {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    min-height: 56px;
    border: 0;
    background: none;
    color: var(--fg-3);
    font: inherit;
    font-size: 11px;
  }
  nav button.on {
    color: var(--fg-0);
  }
  .gone {
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 4px;
    min-height: 100dvh;
    padding: 24px;
  }
  .gone h1 {
    font-size: 20px;
    margin-bottom: 8px;
  }
  .gone p {
    margin: 0;
    color: var(--fg-2);
    line-height: 1.45;
  }
</style>
