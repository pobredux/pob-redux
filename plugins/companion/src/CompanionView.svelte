<script lang="ts">
  import { onMount } from "svelte";
  import { formatDate, Icon, lanServer, m, writeClipboard, type LanStatus } from "$lib/plugin-api";

  const lan = lanServer("companion");
  let status = $state<LanStatus | null>(null);
  let busy = $state(false);
  let error = $state("");
  let showCode = $state(true);
  let copied = $state(false);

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

  async function forget(phone?: string) {
    status = await lan.forget(phone);
  }

  async function stop() {
    busy = true;
    try {
      status = await lan.stop();
    } finally {
      busy = false;
    }
  }

  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  async function copy() {
    if (!status?.address) return;
    await writeClipboard(status.address);
    copied = true;
    clearTimeout(copyTimer);
    copyTimer = setTimeout(() => (copied = false), 1500);
  }

  const qr = $derived(status?.qrSvg ? `data:image/svg+xml;base64,${btoa(status.qrSvg)}` : null);
  const warnings = $derived(
    status?.running
      ? [
          status.warnings.includes("address-changed") && m.companion_warn_moved(),
          status.warnings.includes("public-network") && m.companion_warn_public(),
          status.warnings.includes("plain-http") && m.companion_warn_http(),
        ].filter((w) => w !== false)
      : [],
  );
</script>

<div class="companion">
  <header class="top">
    <div class="lead">
      <h2>{m.companion_name()}</h2>
      <p class="intro">{m.companion_intro()}</p>
    </div>
    {#if status?.running}
      <button class="btn" disabled={busy} onclick={stop}>{m.companion_stop()}</button>
    {:else}
      <button class="btn primary" disabled={busy} onclick={start}><Icon name="device-mobile" size={14} /> {m.companion_start()}</button>
    {/if}
  </header>

  {#if error}<p class="bad">{error}</p>{/if}

  {#if status?.running}
    <section class="live" aria-label={m.companion_running()}>
      <div class="code">
        {#if showCode && qr}
          <img class="qr" src={qr} alt={m.companion_code_alt()} width="200" height="200" />
          <button class="btn ghost sm" onclick={() => (showCode = false)}>{m.companion_hide_code()}</button>
        {:else}
          <div class="qr hidden">
            <Icon name="device-mobile" size={24} />
            <button class="btn sm" onclick={() => (showCode = true)}>{m.companion_show_code()}</button>
          </div>
        {/if}
      </div>

      <div class="facts">
        <p class="state"><span class="dot" aria-hidden="true"></span>{m.companion_running()}</p>
        <dl>
          <dt>{m.companion_address()}</dt>
          <dd class="address">
            <span class="mono">{status.address}</span>
            <button class="icon-btn" title={copied ? m.companion_copied() : m.companion_copy()} aria-label={m.companion_copy()} onclick={copy}>
              <Icon name={copied ? "check" : "copy"} size={14} />
            </button>
          </dd>
          <dt>{m.companion_connected()}</dt>
          <dd class="num">{status.phones}</dd>
        </dl>
        {#if warnings.length}
          <ul class="warns">
            {#each warnings as w (w)}<li>{w}</li>{/each}
          </ul>
        {/if}
      </div>
    </section>
  {/if}

  {#if status?.paired.length}
    <section class="paired" aria-labelledby="companion-paired">
      <div class="head">
        <h3 id="companion-paired">{m.companion_paired()}</h3>
        {#if status.paired.length > 1}<button class="btn sm ghost" onclick={() => forget()}>{m.companion_forget_all()}</button>{/if}
      </div>
      <ul>
        {#each status.paired as p (p.id)}
          <li>
            <Icon name="device-mobile" size={16} />
            <span class="name">{p.name}</span>
            <span class="used">{m.companion_last_used({ date: formatDate(p.lastUsed * 1000, { dateStyle: "medium" }) })}</span>
            <button class="btn sm ghost" onclick={() => forget(p.id)}>{m.companion_forget()}</button>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if status?.running}
    <ul class="notes">
      <li>{m.companion_home_screen()}</li>
      <li>{m.companion_firewall()}</li>
      <li>{m.companion_stops()}</li>
    </ul>
  {/if}
</div>

<style>
  .companion {
    padding: 20px 24px;
    max-width: 760px;
    display: flex;
    flex-direction: column;
    gap: 20px;
  }
  .top {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 24px;
  }
  .lead {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-width: 60ch;
  }
  h2 {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .intro {
    margin: 0;
    color: var(--fg-2);
    line-height: 1.5;
  }
  .top > .btn {
    flex: none;
  }
  .live {
    display: flex;
    flex-wrap: wrap;
    gap: 24px;
    padding: 20px;
    border: 1px solid var(--line-1);
    border-radius: 6px;
    background: var(--bg-1);
  }
  .code {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    flex: none;
  }
  .qr {
    width: 200px;
    height: 200px;
    border-radius: 4px;
    background: #fff;
    image-rendering: pixelated;
  }
  .qr.hidden {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    border: 1px dashed var(--line-2);
    background: none;
    color: var(--fg-3);
  }
  .facts {
    flex: 1;
    min-width: 260px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    font-weight: 600;
    color: var(--fg-0);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--ok);
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    align-items: center;
    gap: 8px 16px;
    margin: 0;
  }
  dt {
    color: var(--fg-3);
  }
  dd {
    margin: 0;
    color: var(--fg-0);
  }
  .address {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .mono {
    font-family: var(--font-mono);
    user-select: text;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .icon-btn {
    display: inline-flex;
    padding: 4px;
    border: 0;
    border-radius: 4px;
    background: none;
    color: var(--fg-3);
  }
  .icon-btn:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .num {
    font-family: var(--font-num);
    font-variant-numeric: tabular-nums;
  }
  .warns {
    margin: 0;
    padding: 10px 12px;
    list-style: none;
    border-left: 2px solid var(--warn);
    background: var(--bg-2);
    border-radius: 0 4px 4px 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    color: var(--fg-1);
    line-height: 1.45;
  }
  .paired {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .paired .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }
  h3 {
    margin: 0;
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .paired ul {
    margin: 0;
    padding: 0;
    list-style: none;
    border: 1px solid var(--line-1);
    border-radius: 6px;
  }
  .paired li {
    display: grid;
    grid-template-columns: auto 1fr auto auto;
    align-items: center;
    gap: 12px;
    padding: 8px 8px 8px 12px;
    color: var(--fg-3);
  }
  .paired li + li {
    border-top: 1px solid var(--line-0);
  }
  .name {
    color: var(--fg-0);
  }
  .used {
    font-size: var(--fs-sm);
  }
  .notes {
    margin: 0;
    padding: 0 0 0 16px;
    color: var(--fg-3);
    font-size: var(--fs-sm);
    line-height: 1.5;
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-width: 70ch;
  }
  .bad {
    margin: 0;
    color: var(--bad);
  }
</style>
