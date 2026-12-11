<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import { openUrl, type EngineStatus, type AppPaths } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { chat } from "$lib/state/chat.svelte";
  import { handsfree } from "$lib/state/handsfree.svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { osKeys } from "$lib/keys";
  import { m } from "$lib/paraglide/messages";

  let { status, paths }: { status: EngineStatus | null; paths: AppPaths | null } = $props();

  const DISCORD_URL = "https://discord.pobredux.com/";
  let version = $state("");
  getVersion().then((v) => (version = v)).catch(() => {});

  const engineIssue = $derived(status != null && status.state !== "ready");
  const stateColor = $derived(status?.state === "error" ? "var(--bad)" : "var(--warn)");

  function engineStateLabel(state: string | undefined): string {
    switch (state) {
      case "booting": return m.status_engine_booting();
      case "ready": return m.status_engine_ready();
      case "error": return m.status_engine_error();
      case "stopped": return m.status_engine_stopped();
      default: return state ?? "…";
    }
  }
</script>

<footer class="statusbar">
  {#if version}
    <button
      type="button"
      class="seg ver"
      title={m.settings_about()}
      onclick={() => {
        appOptions.section = "about";
        appOptions.open = true;
      }}
    >
      <span class="num">v{version}</span>
    </button>
  {/if}
  {#if paths?.sync}
    <div class="seg" title={paths.sync.upstream_commit}>
      <span class="dim">PoB</span>
      <span class="num">{paths.sync.upstream_version}</span>
    </div>
  {/if}
  {#if engineIssue}
    <div class="seg">
      <span class="dot" style:background={stateColor} class:pulse={status?.state === "booting"}></span>
      <span>{engineStateLabel(status?.state)}</span>
    </div>
  {/if}
  <div class="grow"></div>
  {#if build.error}
    <button class="seg err" onclick={() => build.clearError()} title={`${build.error}\n\n${m.status_dismiss()}`}>
      <span>{build.error}</span>
    </button>
  {:else if build.notice}
    <div class="seg ok"><span>{build.notice}</span></div>
  {/if}
  {#if handsfree.listening}
    <span class="seg dim wake" class:hot={handsfree.state === "capturing"} title={handsfree.state === "capturing" ? m.status_wake_capturing() : m.status_wake_title()}><Icon name="ear" size={13} /></span>
  {/if}
  <button
    class="seg iconbtn"
    class:on={chat.open && !appOptions.open}
    onclick={() => {
      if (appOptions.open && chat.open) appOptions.open = false;
      else chat.toggle();
    }}
    title={osKeys(m.status_assistant_title())}
    aria-label={m.status_assistant()}
  >
    <Icon name="chat-text" size={15} />
  </button>
  <button
    class="seg iconbtn discord"
    onclick={() => openUrl(DISCORD_URL).catch(() => {})}
    title={m.status_discord_title()}
    aria-label={m.status_discord()}
  >
    <Icon name="discord-logo" size={15} />
  </button>
</footer>

<style>
  .statusbar {
    height: var(--statusbar-h);
    display: flex;
    align-items: stretch;
    background: var(--bg-1);
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .seg {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border-right: 1px solid var(--line-0);
    white-space: nowrap;
    appearance: none;
    background: none;
    border-top: 0;
    border-bottom: 0;
    border-left: 0;
    color: inherit;
    font: inherit;
  }
  .grow {
    flex: 1;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
  }
  .pulse {
    animation: pulse 1.2s ease-in-out infinite;
  }
  /* `.seg` is a flex row with side padding meant for text. For a lone icon that
     leaves it off-axis, so centre it explicitly on a fixed width. */
  .iconbtn {
    justify-content: center;
    width: 34px;
    padding: 0;
    border-left: 1px solid var(--line-0);
    border-right: 0;
    color: var(--fg-2);
  }
  .iconbtn:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-2);
  }
  .iconbtn.discord,
  .iconbtn.discord:hover:not(:disabled) {
    color: #5865f2;
  }
  .err {
    color: var(--bad);
    border-left: 1px solid var(--line-0);
    cursor: var(--cursor-pointer, pointer);
    max-width: 50vw;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ok {
    color: var(--ok);
    border-left: 1px solid var(--line-0);
    max-width: 50vw;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .wake.hot {
    color: var(--ok);
  }
  .seg.on {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .ver:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
</style>
