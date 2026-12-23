<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { openUrl } from "$lib/engine.svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { clearKey, openTerminal, setAgentPath, setBase, setKey, type ProviderStatus } from "$lib/ai/providers";
  import { chat } from "$lib/state/chat.svelte";
  import ProviderIcon from "$lib/components/ProviderIcon.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";

  let selected = $state(chat.provider);
  const p = $derived(chat.providers.find((x) => x.id === selected) ?? chat.providers[0]);

  let error = $state<string | null>(null);
  let checking = $state(false);
  let notes = $state<Record<string, string>>({});
  let location = $state("");
  let keyDraft = $state("");
  let filter = $state("");
  let copied = $state("");
  let now = $state(Date.now());

  const version = (v: string | null | undefined) => v?.match(/\d+(?:\.\d+)+/)?.[0] ?? "";

  function host(url: string) {
    try {
      return new URL(url).host;
    } catch {
      return url;
    }
  }

  function isLocalHost(url: string) {
    try {
      const h = new URL(url).hostname;
      return h === "localhost" || h === "127.0.0.1" || h === "::1";
    } catch {
      return false;
    }
  }

  function status(x: ProviderStatus): { text: string; tone: "ok" | "warn" | "bad" } {
    const a = x.agent;
    if (!a && !x.base_url) return { text: m.assistant_status_no_address(), tone: "warn" };
    if (!a && x.needs_key && !x.has_key) return { text: m.assistant_status_no_key(), tone: "warn" };
    if (!a) return { text: x.default_base && isLocalHost(x.base_url!) ? m.assistant_status_local() : host(x.base_url!), tone: "ok" };
    if (!a.checked) return { text: m.status_off(), tone: "warn" };
    if (!a.installed) return { text: m.assistant_status_missing(), tone: "bad" };
    if (a.error) return { text: m.assistant_status_broken(), tone: "bad" };
    if (a.signed_in === false) return { text: m.assistant_status_signed_out(), tone: "warn" };
    if (a.signed_in && a.account === "ANTHROPIC_API_KEY") return { text: m.assistant_status_api_key_env(), tone: "warn" };
    if (a.signed_in && a.api_key) return { text: m.assistant_status_api_key(), tone: "warn" };
    if (a.signed_in) return { text: a.account ? m.assistant_status_signed_in({ account: a.account }) : m.assistant_status_signed_in_plain(), tone: "ok" };
    return { text: m.assistant_status_installed(), tone: "ok" };
  }

  const checked = $derived.by(() => {
    if (!chat.checkedAt) return "";
    const s = Math.round((now - chat.checkedAt) / 1000);
    return s < 30 ? m.assistant_checked_now() : s < 3600 ? m.assistant_checked_minutes({ minutes: Math.max(1, Math.round(s / 60)) }) : m.assistant_checked_hours({ hours: Math.round(s / 3600) });
  });

  const models = $derived(chat.catalog[p?.id ?? ""]);
  const listed = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const all = models?.models ?? [];
    return q ? all.filter((x) => x.label.toLowerCase().includes(q) || x.id.toLowerCase().includes(q)) : all;
  });
  const shownCount = $derived((models?.models ?? []).filter((x) => !chat.isHidden(p?.id ?? "", x.id)).length);

  function select(id: string) {
    selected = id;
    filter = "";
    location = "";
    keyDraft = "";
    error = null;
    const x = chat.providers.find((y) => y.id === id);
    if (x?.ready) void chat.loadCatalog(id);
  }

  async function run(fn: () => Promise<unknown>) {
    error = null;
    try {
      await fn();
    } catch (e) {
      error = String(e);
    }
  }

  async function recheckAll() {
    checking = true;
    await run(async () => {
      await chat.refreshProviders(true);
      await chat.refreshModels();
      if (p?.ready) void chat.loadCatalog(p.id);
    });
    checking = false;
  }

  /** After a terminal opens, look again every few seconds until the provider changes or five minutes pass. */
  function watch(id: string) {
    const before = JSON.stringify(chat.providers.find((x) => x.id === id)?.agent);
    const until = Date.now() + 5 * 60_000;
    const tick = async () => {
      await chat.refreshProviders(true, id);
      const after = chat.providers.find((x) => x.id === id);
      if (JSON.stringify(after?.agent) !== before) {
        delete notes[id];
        if (after?.ready) void chat.loadCatalog(id, true);
        if (id === chat.provider) await chat.refreshModels();
        return;
      }
      if (Date.now() < until) setTimeout(tick, 4000);
    };
    setTimeout(tick, 4000);
  }

  function terminal(x: ProviderStatus, action: "install" | "login") {
    void run(async () => {
      const cmd = await openTerminal(x.id, action);
      notes[x.id] = action === "install" ? m.assistant_terminal_install({ command: cmd }) : m.assistant_terminal_login({ command: cmd });
      watch(x.id);
    });
  }

  function saveLocation(x: ProviderStatus) {
    void run(async () => {
      if (x.agent) await setAgentPath(x.id, location);
      else await setBase(x.id, location);
      location = "";
      if (x.agent) await chat.refreshProviders(true, x.id);
      else await reconnect(x.id);
      if (x.id === chat.provider) await chat.refreshModels();
    });
  }

  async function reconnect(id: string) {
    await chat.refreshProviders();
    if (chat.providers.find((y) => y.id === id)?.ready) void chat.loadCatalog(id, true);
    else delete chat.catalog[id];
  }

  function saveKey(x: ProviderStatus, remove = false) {
    void run(async () => {
      if (remove) await clearKey(x.id);
      else await setKey(x.id, keyDraft);
      keyDraft = "";
      await reconnect(x.id);
      if (x.id === chat.provider) await chat.refreshModels();
    });
  }

  async function copy(key: string, text: string) {
    await writeText(text).catch(() => {});
    copied = key;
    setTimeout(() => (copied = ""), 1400);
  }

  $effect(() => {
    if (p?.ready && !chat.catalog[p.id]) void chat.loadCatalog(p.id);
  });
</script>

<div class="bar" {@attach () => {
  const id = setInterval(() => (now = Date.now()), 30_000);
  return () => clearInterval(id);
}}>
  <button class="btn sm ghost" disabled={checking} onclick={recheckAll} title={m.provider_check_again()}>
    <span class={["spin", { on: checking }]}><Icon name="arrows-clockwise" size={11} /></span>
    {checking ? m.assistant_checking() : checked || m.provider_check_again()}
  </button>
</div>

<div class="wrap">
<div class="panes">
  <div class="list" role="listbox" aria-label={m.assistant_providers()}>
    {#each chat.providers as x (x.id)}
      {const st = $derived(status(x))}
      {const on = $derived(!chat.disabled.includes(x.id))}
      <div class={["item", { sel: x.id === p?.id, off: !on }]}>
        <button class="pick" role="option" aria-selected={x.id === p?.id} onclick={() => select(x.id)}>
          <span class="icon"><ProviderIcon id={x.id} size={16} /></span>
          <span class="meta">
            <span class="top">
              <span class="name">{x.label}</span>
              {#if version(x.agent?.version)}<span class="ver">v{version(x.agent?.version)}</span>{/if}
            </span>
            <span class="status"><span class="dot {st.tone}"></span>{st.text}</span>
          </span>
        </button>
        <input class="switch" type="checkbox" role="switch" checked={on} aria-label={m.assistant_offer({ name: x.label })} title={m.assistant_offer({ name: x.label })} onchange={(e) => chat.setEnabled(x.id, (e.target as HTMLInputElement).checked)} />
      </div>
    {/each}
  </div>

  {#if p}
    {const st = $derived(status(p))}
    <div class="detail">
      <div class="dhead">
        <ProviderIcon id={p.id} size={18} />
        <span class="dname">{p.label}</span>
        {#if version(p.agent?.version)}<span class="ver">v{version(p.agent?.version)}</span>{/if}
        <span class="grow"></span>
        {#if p.id === chat.provider}
          <span class="badge"><span class="dot {p.ready ? 'ok' : 'warn'}"></span>{m.assistant_in_use()}</span>
        {:else}
          <button class="btn sm" disabled={!p.ready || chat.disabled.includes(p.id)} onclick={() => chat.setProvider(p.id)}>{m.provider_use()}</button>
        {/if}
      </div>

      <h3 class="sub">{m.assistant_setup()}</h3>
      <div class="rows">
        {#if p.agent && !p.agent.checked}
          <div class="opt col"><span class="hint">{m.assistant_switched_off({ name: p.label })}</span></div>
        {:else if p.agent}
          <div class="opt">
            <span>
              {m.assistant_program()}
              <span class="hint mono">{p.agent.installed ? p.agent.path : m.assistant_program_missing()}</span>
            </span>
            <div class="acts">
              {#if p.install_command}
                <button class={["btn", "sm", { ghost: p.agent.installed }]} onclick={() => terminal(p, "install")}>{p.agent.installed ? m.assistant_reinstall() : m.assistant_install()}</button>
              {/if}
            </div>
          </div>
          {#if !p.agent.installed && p.install_command}
            <div class="opt col">
              <span class="hint">{m.assistant_install_hint()}</span>
              <div class="cmdrow">
                <code class="cmd">{p.install_command}</code>
                <button class="btn sm ghost" onclick={() => copy(`i-${p.id}`, p.install_command!)}>{copied === `i-${p.id}` ? m.common_copied() : m.common_copy()}</button>
              </div>
              {#if p.install}<button class="link" onclick={() => openUrl(p.install!)}>{m.provider_install_link({ name: p.label })}</button>{/if}
            </div>
          {:else if !p.agent.installed}
            <div class="opt col"><span class="hint">{m.assistant_no_build({ name: p.label })}</span></div>
          {/if}
          {#if p.agent.installed}
            <div class="opt">
              <span>
                {m.assistant_account()}
                <span class={["hint", { warn: st.tone !== "ok" }]}>{p.agent.error ?? st.text}</span>
              </span>
              <div class="acts">
                {#if p.login}
                  <button class={["btn", "sm", { ghost: p.agent.signed_in !== false && !p.agent.api_key }]} onclick={() => terminal(p, "login")}>{p.agent.api_key ? m.assistant_sign_in_plan() : p.agent.signed_in ? m.assistant_sign_in_again() : m.assistant_sign_in()}</button>
                {/if}
              </div>
            </div>
          {/if}
          {#if notes[p.id]}
            <div class="opt col"><span class="hint">{notes[p.id]}</span></div>
          {/if}
        {/if}
        <div class="opt">
          <span>
            {p.agent ? m.assistant_path() : m.assistant_address()}
            <span class="hint">{p.agent ? m.provider_path_hint({ name: p.id }) : p.default_base ? m.provider_base_hint({ base: p.default_base }) : m.provider_server_hint()}</span>
          </span>
          <div class="acts">
            <input
              class="input mono addr"
              bind:value={location}
              placeholder={p.agent ? m.provider_path_placeholder() : (p.base_url ?? "http://localhost:4000/v1")}
              aria-label={p.agent ? m.assistant_path() : m.assistant_address()}
              onkeydown={(e) => e.key === "Enter" && (location.trim() || !p.agent) && saveLocation(p)}
            />
            <button class={["btn", "sm", { ghost: p.agent || p.base_url }]} disabled={!location.trim() && (!!p.agent || !p.base_url)} onclick={() => saveLocation(p)}>{m.common_save()}</button>
          </div>
        </div>
        {#if !p.agent}
          <div class="opt">
            <span>
              {m.experimental_key()}
              <span class={["hint", { mono: p.has_key }]}>
                {p.has_key ? `···${p.key_hint}` : p.needs_key ? m.provider_key_required() : m.provider_key_optional()}
                {#if p.keys_url && !p.has_key}
                  {" "}
                  <button class="link" onclick={() => openUrl(p.keys_url!)}>{m.provider_get_key()}</button>
                {/if}
              </span>
            </span>
            <div class="acts">
              <input
                class="input addr"
                type="password"
                bind:value={keyDraft}
                placeholder={p.has_key ? m.provider_replace_key() : m.provider_paste_key()}
                aria-label={m.experimental_key()}
                onkeydown={(e) => e.key === "Enter" && keyDraft.trim() && saveKey(p)}
              />
              <button class={["btn", "sm", { ghost: !p.needs_key || p.has_key }]} disabled={!keyDraft.trim()} onclick={() => saveKey(p)}>{m.common_save()}</button>
              {#if p.has_key}
                <button class="btn sm ghost" onclick={() => saveKey(p, true)}>{m.provider_remove()}</button>
              {/if}
            </div>
          </div>
        {/if}
      </div>

      <h3 class="sub">
        {m.assistant_models()}
        {#if models?.models.length}<span class="count">{m.assistant_models_count({ shown: shownCount, total: models.models.length })}</span>{/if}
      </h3>
      <div class="rows">
        {#if !p.ready}
          <div class="opt col"><span class="hint">{m.assistant_models_need_setup({ name: p.label })}</span></div>
        {:else if models?.loading && !models.models.length}
          <div class="opt col"><span class="hint">{m.chat_loading_models()}</span></div>
        {:else if models?.error}
          <div class="opt col"><span class="hint warn mono">{models.error}</span></div>
        {:else if models?.models.length}
          <div class="opt filter">
            <input class="input" bind:value={filter} placeholder={m.assistant_filter_models()} />
            <div class="acts">
              <button class="btn sm ghost" onclick={() => chat.setHidden(p.id, listed.map((x) => x.id), false)}>{m.assistant_show_all()}</button>
              <button class="btn sm ghost" onclick={() => chat.setHidden(p.id, listed.filter((x) => !(p.id === chat.provider && x.id === chat.model)).map((x) => x.id), true)}>{m.assistant_hide_all()}</button>
            </div>
          </div>
          <div class="mlist scroll-hint" {@attach scrollHint}>
            {#each listed as x (x.id)}
              {const inUse = $derived(p.id === chat.provider && x.id === chat.model)}
              <label class={["mrow", { unavail: !!x.unavailable }]} title={x.note ?? undefined}>
                <span class="mname">{x.label}</span>
                {#if x.label.toLowerCase() !== x.id.toLowerCase()}<span class="mid">{x.id}</span>{/if}
                <span class="grow"></span>
                <span class={["tags", { warn: !!x.unavailable }]}>
                  {[
                    x.unavailable ? m.assistant_tag_unavailable() : "",
                    !x.unavailable && x.note ? m.assistant_tag_free() : "",
                    x.fast ? m.assistant_tag_fast() : "",
                    x.efforts.length ? m.assistant_tag_reasoning() : "",
                  ].filter(Boolean).join(", ")}
                </span>
                <input
                  class="switch"
                  type="checkbox"
                  role="switch"
                  checked={!chat.isHidden(p.id, x.id)}
                  disabled={inUse}
                  title={inUse ? m.assistant_model_in_use() : m.assistant_model_show()}
                  onchange={(e) => chat.setHidden(p.id, [x.id], !(e.target as HTMLInputElement).checked)}
                />
                {#if x.note}<span class={["mnote", { warn: !!x.unavailable }]}>{x.note}</span>{/if}
              </label>
            {/each}
          </div>
        {:else}
          <div class="opt col"><span class="hint">{m.chat_no_models()}</span></div>
        {/if}
      </div>
    </div>
  {/if}
</div>

</div>

{#if error}<div class="err mono">{error}</div>{/if}

<style>
  .bar {
    display: flex;
    justify-content: flex-end;
    margin: -8px 0 8px;
  }
  .spin {
    display: inline-grid;
    place-items: center;
  }
  .spin.on {
    animation: turn 900ms linear infinite;
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  .wrap {
    container: panes / inline-size;
  }
  .panes {
    display: grid;
    grid-template-columns: minmax(220px, 260px) 1fr;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    min-height: 420px;
  }
  .list {
    border-right: 1px solid var(--line-1);
    padding: 4px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 8px;
    border-radius: var(--r-1);
  }
  .item:hover {
    background: var(--bg-hover);
  }
  .item.sel {
    background: var(--bg-active);
  }
  .item.off .pick {
    opacity: 0.55;
  }
  .pick {
    display: flex;
    align-items: flex-start;
    gap: 10px;
    flex: 1;
    min-width: 0;
    padding: 9px 8px;
    background: none;
    border: 0;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .icon {
    display: grid;
    place-items: center;
    margin-top: 1px;
    color: var(--fg-0);
  }
  .meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: 6px;
    min-width: 0;
  }
  .name {
    color: var(--fg-0);
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .ver {
    font-family: var(--font-num);
    font-size: var(--fs-2xs);
    color: var(--fg-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    flex: none;
    background: var(--fg-3);
  }
  .dot.ok {
    background: var(--ok);
  }
  .dot.warn {
    background: var(--warn);
  }
  .dot.bad {
    background: var(--bad);
  }
  .detail {
    padding: 14px 16px 16px;
    min-width: 0;
  }
  .dhead {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--fg-0);
    padding-bottom: 12px;
    border-bottom: 1px solid var(--line-1);
  }
  .dname {
    font-size: var(--fs-lg);
    font-weight: 600;
  }
  .grow {
    flex: 1;
  }
  .badge {
    white-space: nowrap;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 2px 9px;
    border: 1px solid var(--line-1);
    border-radius: 999px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .sub {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin: 16px 2px 8px;
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--fg-1);
  }
  .count {
    font-size: var(--fs-2xs);
    color: var(--fg-3);
    font-weight: 400;
  }
  .rows {
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-0);
  }
  .opt {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    min-height: 46px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .opt:last-child {
    border-bottom: 0;
  }
  .opt {
    flex-wrap: wrap;
  }
  .opt > span {
    flex: 1 1 200px;
    min-width: 0;
  }
  @container panes (max-width: 720px) {
    .panes {
      grid-template-columns: minmax(0, 1fr);
    }
    .list {
      border-right: 0;
      border-bottom: 1px solid var(--line-1);
    }
  }
  .opt.col {
    flex-direction: column;
    align-items: stretch;
    gap: 6px;
    min-height: 0;
  }
  .opt.col > span {
    flex: none;
  }
  .hint {
    display: block;
    margin-top: 2px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    word-break: break-word;
  }
  .hint.mono {
    font-family: var(--font-mono);
    word-break: break-all;
  }
  .hint.warn {
    color: var(--warn);
  }
  .acts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    max-width: 100%;
  }
  .cmdrow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .cmd {
    flex: 1;
    min-width: 0;
    padding: 4px 8px;
    background: var(--bg-2);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--fg-0);
    word-break: break-all;
  }
  .link {
    align-self: flex-start;
    background: none;
    border: 0;
    padding: 0;
    color: var(--focus);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .link:hover {
    text-decoration: underline;
  }
  .input.addr {
    width: 200px;
  }
  .opt.filter .input {
    flex: 1;
    max-width: 260px;
  }
  .mlist {
    max-height: 360px;
    overflow-y: auto;
  }
  .mrow {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .mrow:last-child {
    border-bottom: 0;
  }
  .mrow:hover {
    background: var(--bg-hover);
  }
  .mrow.unavail {
    opacity: 0.65;
  }
  .mname {
    color: var(--fg-0);
    white-space: nowrap;
  }
  .mid {
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
    color: var(--fg-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .tags {
    font-size: var(--fs-2xs);
    color: var(--fg-3);
    white-space: nowrap;
  }
  .tags.warn {
    color: var(--warn);
  }
  .mnote {
    flex-basis: 100%;
    font-size: var(--fs-2xs);
    color: var(--fg-2);
    line-height: 1.35;
  }
  .mnote.warn {
    color: var(--warn);
  }
  .err {
    margin-top: 8px;
    color: var(--bad);
    font-size: var(--fs-xs);
    white-space: pre-wrap;
  }
</style>
