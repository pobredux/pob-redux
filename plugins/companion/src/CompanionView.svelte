<script lang="ts">
  import { onMount } from "svelte";
  import { Icon, lanServer, m, type LanStatus } from "$lib/plugin-api";

  const lan = lanServer("companion");
  let status = $state<LanStatus | null>(null);
  let busy = $state(false);
  let error = $state("");
  let showCode = $state(true);

  onMount(() => {
    lan.status().then((s) => (status = s));
    const off = lan.listen((s) => {
      if (status && s.phones > status.phones) showCode = false;
      status = s;
    });
    return () => {
      off.then((f) => f());
    };
  });

  async function start() {
    busy = true;
    error = "";
    try {
      status = await lan.start();
      showCode = true;
    } catch (e) {
      error = String(e);
    } finally {
      busy = false;
    }
  }

  async function stop() {
    busy = true;
    try {
      status = await lan.stop();
    } finally {
      busy = false;
    }
  }

  const qr = $derived(status?.qrSvg ? `data:image/svg+xml;base64,${btoa(status.qrSvg)}` : null);
</script>

<div class="companion">
  <h2>{m.companion_name()}</h2>
  <p class="intro">{m.companion_intro()}</p>

  <div class="actions">
    {#if status?.running}
      <button class="btn" disabled={busy} onclick={stop}>{m.companion_stop()}</button>
      <button class="btn ghost" onclick={() => (showCode = !showCode)}>{showCode ? m.companion_hide_code() : m.companion_show_code()}</button>
    {:else}
      <button class="btn primary" disabled={busy} onclick={start}><Icon name="device-mobile" size={14} /> {m.companion_start()}</button>
    {/if}
  </div>

  {#if error}<p class="bad">{error}</p>{/if}

  {#if status?.running}
    {#if showCode && qr}
      <img class="qr" src={qr} alt={m.companion_code_alt()} width="240" height="240" />
    {/if}
    <dl>
      <dt>{m.companion_address()}</dt>
      <dd class="mono">{status.address}</dd>
      <dt></dt>
      <dd class="num">{m.companion_phones({ count: status.phones })}</dd>
    </dl>
    <ul class="notes">
      {#if status.warnings.includes("public-network")}<li class="warn">{m.companion_warn_public()}</li>{/if}
      {#if status.warnings.includes("plain-http")}<li class="warn">{m.companion_warn_http()}</li>{/if}
      <li>{m.companion_firewall()}</li>
      <li>{m.companion_stops()}</li>
    </ul>
  {/if}
</div>

<style>
  .companion {
    padding: 16px;
    max-width: 520px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  h2 {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .intro {
    margin: 0;
    color: var(--fg-2);
  }
  .actions {
    display: flex;
    gap: 8px;
  }
  .qr {
    width: 240px;
    height: 240px;
    border: 1px solid var(--line-1);
    border-radius: 4px;
    background: #fff;
    image-rendering: pixelated;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px 12px;
    margin: 0;
  }
  dt {
    color: var(--fg-3);
  }
  dd {
    margin: 0;
  }
  .mono {
    font-family: var(--font-mono);
    user-select: text;
  }
  .num {
    font-family: var(--font-num);
    font-variant-numeric: tabular-nums;
  }
  .notes {
    margin: 0;
    padding: 12px 0 0 16px;
    border-top: 1px solid var(--line-0);
    color: var(--fg-2);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    margin: 0;
    color: var(--bad);
  }
</style>
