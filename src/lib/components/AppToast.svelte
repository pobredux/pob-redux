<script lang="ts">
  import { fade } from "svelte/transition";
  import { listen } from "@tauri-apps/api/event";
  import { treeArt } from "$lib/state/tree-art.svelte";
  import { gameData } from "$lib/state/game-data.svelte";
  import { gpu } from "$lib/state/gpu.svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { webview } from "$lib/state/webview.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";

  void treeArt.init();
  void gameData.init();

  type Toast = {
    key: string;
    kind: "downloading" | "failed" | "done" | "restart" | "warn";
    title: string;
    done?: number;
    total?: number;
    detail?: string;
    action?: { label: string; run: () => void };
    close?: () => void;
  };

  const openDiagnostics = () => {
    appOptions.section = "about";
    appOptions.open = true;
    webview.crash = null;
  };

  let keychainWarning = $state<string | null>(null);
  $effect(() => {
    let off: (() => void) | null = null;
    let live = true;
    void listen<string>("keychain:warning", (e) => {
      if (live) keychainWarning = e.payload;
    }).then((unlisten) => {
      if (live) off = unlisten;
      else unlisten();
    });
    return () => {
      live = false;
      off?.();
    };
  });

  const toast = $derived.by((): Toast | null => {
    const art = treeArt.status;
    const data = gameData.status;
    const crash = webview.crash;
    if (keychainWarning) {
      return {
        key: "keychain-warning",
        kind: "warn",
        title: m.keychain_blocked_title(),
        detail: m.keychain_blocked_detail(),
        close: () => (keychainWarning = null),
      };
    }
    if (crash) {
      const file = crash.module?.split(/[\\/]/).pop();
      return {
        key: "webview-crash",
        kind: "warn",
        title: m.webview_crash_title(),
        detail: file ? m.webview_crash_blocked({ file }) : m.webview_crash_detail(),
        action: { label: m.webview_crash_report(), run: openDiagnostics },
        close: () => (webview.crash = null),
      };
    }
    if (art?.state === "downloading") return { key: "art", kind: "downloading", title: m.download_tree_art(), done: art.done, total: art.total };
    if (art?.state === "failed") return { key: "art-failed", kind: "failed", title: m.download_tree_art_failed(), detail: m.download_tree_art_failed_detail() };
    if (data?.state === "downloading") return { key: "data", kind: "downloading", title: m.download_game_data(), done: data.done, total: data.total };
    if (data?.state === "failed") return { key: "data-failed", kind: "failed", title: m.download_game_data_failed(), detail: m.download_game_data_failed_detail() };
    if (gpu.needsRestart && gpu.status && !(appOptions.open && appOptions.section === "general"))
      return { key: `restart-${gpu.status.mode}-${JSON.stringify(gpu.status.options)}`, kind: "restart", title: m.graphics_restart_toast() };
    if (webview.old)
      return {
        key: `webview-old-${webview.old}`,
        kind: "warn",
        title: m.webview_old_title(),
        detail: m.webview_old_detail({ version: webview.old }),
        action: { label: m.webview_old_get(), run: () => webview.getRuntime() },
        close: () => webview.dismissOld(),
      };
    if (gameData.justDone) return { key: "data-done", kind: "done", title: m.download_game_data_done() };
    if (treeArt.justDone) return { key: "art-done", kind: "done", title: m.download_tree_art_done() };
    return null;
  });

  let dismissed = $state<string | null>(null);
  let noticeHeld = $state<number | null>(null);
  $effect(() => {
    const notice = ui.notice;
    if (!notice || noticeHeld === notice.id) return;
    const timer = setTimeout(() => ui.clearNotice(notice.id), 4500);
    return () => clearTimeout(timer);
  });
  const mb = (bytes: number) => (bytes / 1048576).toFixed(1);
</script>

{#if ui.notice}
  {const notice = $derived(ui.notice)}
  <div
    class="toast notice"
    role="status"
    aria-live="polite"
    transition:fade={{ duration: 150 }}
    onpointerenter={() => (noticeHeld = notice.id)}
    onpointerleave={() => (noticeHeld = null)}
  >
    <span class="title">{notice.text}</span>
    <button class="toast-close" aria-label={m.download_dismiss()} title={m.download_dismiss()} onclick={() => ui.clearNotice(notice.id)}>
      <Icon name="x" size={12} />
    </button>
  </div>
{/if}

{#if toast && toast.key !== dismissed}
  <div class={["toast", { failed: toast.kind === "failed" || toast.kind === "warn" }]} role="status" aria-live="polite" transition:fade={{ duration: 150 }}>
    <div class="head">
      {#if toast.kind === "done"}<span class="ok"><Icon name="check" size={13} /></span>{/if}
      <span class="title">{toast.title}</span>
      {#if toast.kind === "downloading" && toast.total}
        <span class="num">{mb(toast.done ?? 0)} / {mb(toast.total)} MB</span>
      {/if}
      <button class="toast-close" aria-label={m.download_dismiss()} title={m.download_dismiss()} onclick={() => {
          toast.close?.();
          dismissed = toast.key;
        }}>
        <Icon name="x" size={12} />
      </button>
    </div>
    {#if toast.kind === "downloading"}
      <div class="track"><div class="fill" style:width="{toast.total ? ((toast.done ?? 0) / toast.total) * 100 : 0}%"></div></div>
      <div class="detail">{m.download_once()}</div>
    {:else if toast.kind === "failed"}
      <div class="detail">{toast.detail}</div>
      <div class="actions">
        <button
          class="btn sm"
          onclick={() => {
            dismissed = null;
            treeArt.retry();
          }}>{m.download_retry()}</button
        >
      </div>
    {:else if toast.kind === "warn"}
      <div class="detail">{toast.detail}</div>
      {#if toast.action}
        <div class="actions"><button class="btn sm" onclick={toast.action.run}>{toast.action.label}</button></div>
      {/if}
    {:else if toast.kind === "restart"}
      <div class="actions">
        <button class="btn sm" onclick={() => gpu.restart()}>{m.update_restart()}</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .toast.failed {
    border-color: color-mix(in oklab, var(--warn) 55%, var(--line-1));
  }
  .toast.notice {
    grid-template-columns: 1fr auto;
    align-items: center;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .title {
    flex: 1;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--fg-0);
  }
  .failed .title {
    color: var(--warn);
  }
  .ok {
    display: inline-flex;
    color: var(--ok);
  }
  .num {
    font-family: var(--font-num);
    color: var(--fg-1);
  }
  .track {
    height: 4px;
    border-radius: 2px;
    background: var(--bg-3);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--focus);
    transition: width 120ms linear;
  }
  .detail {
    color: var(--fg-2);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
</style>
