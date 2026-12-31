<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { osKeys, shortcutKey } from "$lib/keys";
  import { onMount, tick } from "svelte";
  import { chat, DEFAULT_WIDTH, experimentDelta, lookupSite, MAX_WIDTH, MIN_WIDTH, type ToolTurn } from "$lib/state/chat.svelte";
  import { POB_CODE_SITE } from "$lib/ai/lookup";
  import Icon from "$lib/components/Icon.svelte";
  import AttachmentChip from "$lib/components/AttachmentChip.svelte";
  import { overAssistant } from "$lib/ai/attachments";
  import { mentionQuery, searchMentions, splitMentions, type Mention, type MentionKind } from "$lib/ai/mentions";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import ModelPicker from "$lib/components/ModelPicker.svelte";
  import TraitsPicker from "$lib/components/TraitsPicker.svelte";
  import ChangesPicker from "$lib/components/ChangesPicker.svelte";
  import ContextMeter from "$lib/components/ContextMeter.svelte";
  import WorkingTimer from "$lib/components/WorkingTimer.svelte";
  import Markdown from "$lib/components/Markdown.svelte";
  import ThreadSidebar from "$lib/components/ThreadSidebar.svelte";
  import ProviderIcon from "$lib/components/ProviderIcon.svelte";
  import { game } from "$lib/state/game.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { build } from "$lib/state/build.svelte";
  import { HISTORY, voice } from "$lib/state/voice.svelte";
  import { handsfree } from "$lib/state/handsfree.svelte";
  import Kbd from "$lib/components/Kbd.svelte";
  import { tradeWindow } from "$lib/state/trade.svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { m } from "$lib/paraglide/messages";
  import { ui } from "$lib/state/ui.svelte";
  import { dockDrag } from "$lib/dock-drag";

  let { windowed = false }: { windowed?: boolean } = $props();

  const SIDE_KEY = "pob-redux:thread-sidebar";
  const ROOMY = 640;
  let panelWidth = $state(0);
  let panelEl = $state<HTMLElement>();
  const onLeft = $derived(ui.sidebarSide === "right");
  let sidewrap = $state<HTMLDivElement>();
  let titlesShown = $state(readTitlesShown());
  let peek = $state(false);
  const roomy = $derived(panelWidth >= ROOMY);
  const sideFull = $derived(roomy ? titlesShown : peek);
  const floating = $derived(!roomy && peek);

  function readTitlesShown() {
    try {
      return JSON.parse(localStorage.getItem(SIDE_KEY) ?? "{}")[windowed ? "windowed" : "docked"] !== false;
    } catch {
      return true;
    }
  }

  function toggleSide() {
    if (!roomy) {
      peek = !peek;
      return;
    }
    titlesShown = !titlesShown;
    try {
      const saved = JSON.parse(localStorage.getItem(SIDE_KEY) ?? "{}");
      localStorage.setItem(SIDE_KEY, JSON.stringify({ ...saved, [windowed ? "windowed" : "docked"]: titlesShown }));
    } catch {}
  }

  function closePeek(e: PointerEvent) {
    if (floating && sidewrap && !sidewrap.contains(e.target as Node)) peek = false;
  }

  function onPanelKey(e: KeyboardEvent) {
    if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
    if (!e.shiftKey && shortcutKey(e).toLowerCase() === "n") {
      e.preventDefault();
      void chat.startThread();
    } else if (e.shiftKey && (e.code === "BracketLeft" || e.code === "BracketRight")) {
      e.preventDefault();
      void chat.stepThread(e.code === "BracketLeft" ? -1 : 1);
    }
  }

  let scroller = $state<HTMLDivElement | undefined>();
  let box = $state<HTMLTextAreaElement | undefined>();
  let slashIndex = $state(0);

  // `/` at the start of an empty-ish line opens the tool menu.
  const slashQuery = $derived(
    chat.input.startsWith("/") ? chat.input.slice(1).trim().toLowerCase() : null,
  );
  const slashHits = $derived(
    slashQuery === null
      ? []
      : chat.toolNames.filter((t) => t.name.includes(slashQuery.replace(/\s+/g, "_"))).slice(0, 8),
  );

  let caret = $state(0);
  let atIndex = $state(0);
  let atClosed = $state(-1);
  const atQuery = $derived(slashQuery === null ? mentionQuery(chat.input, caret) : null);
  const atHits = $derived(atQuery && atQuery.start !== atClosed ? searchMentions(chat.mentions, atQuery.query) : []);
  const KIND: Record<MentionKind, () => string> = {
    unique: m.chat_mention_unique,
    keystone: m.chat_mention_keystone,
    notable: m.chat_mention_notable,
    skill: m.chat_mention_skill,
    support: m.chat_mention_support,
  };

  $effect(() => {
    void atHits;
    atIndex = 0;
  });

  function trackCaret() {
    caret = box?.selectionStart ?? 0;
    if (chat.input.includes("@")) void chat.loadMentions();
    if (atClosed >= 0 && chat.input[atClosed] !== "@") atClosed = -1;
  }

  async function pickMention(hit: Mention) {
    if (!atQuery) return;
    const head = `${chat.input.slice(0, atQuery.start)}@${hit.label} `;
    chat.input = head + chat.input.slice(caret).replace(/^ /, "");
    await tick();
    box?.focus();
    box?.setSelectionRange(head.length, head.length);
    caret = head.length;
  }

  $effect(() => {
    if (chat.files.some((f) => f.kind === "image")) void chat.probeImages();
  });
  $effect(() => {
    if (chat.turns.some((t) => t.kind === "user" && t.text.includes("@"))) void chat.loadMentions();
  });

  async function pickFiles() {
    const picked = await openDialog({ multiple: true, directory: false, title: m.chat_attach() }).catch(() => null);
    if (picked) await chat.addFiles(picked);
    box?.focus();
  }

  function onPaste(e: ClipboardEvent) {
    const files = [...(e.clipboardData?.files ?? [])];
    if (!files.length || e.clipboardData?.types.includes("text/plain")) return;
    e.preventDefault();
    void chat.addFiles(files);
  }

  let dropping = $state(false);
  $effect(() => {
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      const here = payload.type !== "leave" && chat.ready && overAssistant(payload.position);
      if (payload.type === "drop") {
        dropping = false;
        if (here && payload.paths.length) void chat.addFiles(payload.paths);
      } else if (payload.type === "enter") dropping = here && payload.paths.length > 0;
      else dropping = here;
    });
    return () => void off.then((f) => f());
  });

  /** Follow new output only while the reader is already at the bottom. */
  let stuck = $state(true);
  $effect(() => {
    void chat.turns;
    void chat.busy;
    void handsfree.readError;
    if (stuck && scroller) scroller.scrollTop = scroller.scrollHeight;
  });

  function onScroll() {
    if (scroller) stuck = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40;
  }

  function toEnd() {
    stuck = true;
    scroller?.scrollTo({ top: scroller.scrollHeight, behavior: "smooth" });
  }

  let expanded = $state<Record<string, boolean>>({});
  const pretty = (v: unknown) => {
    const t = typeof v === "string" ? v : JSON.stringify(v, null, 2) ?? "";
    return t.length > 20000 ? `${t.slice(0, 20000)}…` : t;
  };

  $effect(() => {
    void slashHits.length;
    slashIndex = 0;
  });

  const moved = $derived(chat.experiment ? experimentDelta(chat.experiment) : []);
  const signed = (n: number, digits = 0) => `${n > 0 ? "+" : ""}${n.toFixed(digits)}`;

  function pickTool(name: string) {
    chat.input = m.chat_use_tool({ name });
    box?.focus();
  }

  function onKeydown(e: KeyboardEvent) {
    if (e.isComposing) return;
    if (atHits.length) {
      if (e.key === "ArrowDown" || e.key === "ArrowUp") {
        e.preventDefault();
        atIndex = (atIndex + (e.key === "ArrowDown" ? 1 : -1) + atHits.length) % atHits.length;
        return;
      }
      if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
        e.preventDefault();
        void pickMention(atHits[atIndex]);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        atClosed = atQuery?.start ?? -1;
        return;
      }
    }
    if (slashHits.length) {
      if (e.key === "ArrowDown") {
        e.preventDefault();
        slashIndex = (slashIndex + 1) % slashHits.length;
        return;
      }
      if (e.key === "ArrowUp") {
        e.preventDefault();
        slashIndex = (slashIndex - 1 + slashHits.length) % slashHits.length;
        return;
      }
      if (e.key === "Tab" || (e.key === "Enter" && !e.shiftKey)) {
        e.preventDefault();
        pickTool(slashHits[slashIndex].name);
        return;
      }
      if (e.key === "Escape") {
        e.preventDefault();
        chat.input = "";
        return;
      }
    }
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      chat.send();
    }
  }

  // Drag the inner edge. Pointer capture keeps events coming even when the
  // cursor outruns the grip, which it will at speed.
  let dragging = $state(false);
  function startResize(e: PointerEvent) {
    const grip = e.currentTarget as HTMLElement;
    grip.setPointerCapture(e.pointerId);
    dragging = true;
    const startX = e.clientX;
    const startWidth = chat.width;

    const dir = onLeft ? -1 : 1;
    const move = (ev: PointerEvent) => chat.setWidth(startWidth + dir * (startX - ev.clientX));
    const end = () => {
      dragging = false;
      chat.setWidth(chat.width, true);
      grip.releasePointerCapture(e.pointerId);
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", end);
      grip.removeEventListener("pointercancel", end);
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
  }

  /** Keyboard resize, so the grip is not mouse-only. */
  function gripKey(e: KeyboardEvent) {
    const step = e.shiftKey ? 40 : 12;
    const grow = onLeft ? "ArrowRight" : "ArrowLeft";
    const shrink = onLeft ? "ArrowLeft" : "ArrowRight";
    if (e.key === grow) {
      e.preventDefault();
      chat.setWidth(chat.width + step, true);
    } else if (e.key === shrink) {
      e.preventDefault();
      chat.setWidth(chat.width - step, true);
    }
  }

  let copied = $state(-1);
  let copyTimer: ReturnType<typeof setTimeout> | undefined;
  async function copyText(index: number, text: string) {
    try {
      await writeText(text);
      copied = index;
      clearTimeout(copyTimer);
      copyTimer = setTimeout(() => (copied = -1), 1400);
    } catch (e) {
      chat.error = m.chat_copy_failed({ error: String(e) });
    }
  }

  let detailsCopied = $state(false);
  async function copyDetails() {
    try {
      await writeText(chat.diagnostics());
      detailsCopied = true;
      setTimeout(() => (detailsCopied = false), 1400);
    } catch (e) {
      chat.error = m.chat_copy_failed({ error: String(e) });
    }
  }

  onMount(() => void voice.init());

  const loudness = (l: number) => Math.min(1, Math.sqrt(l) * 3);
  let waveWidth = $state(0);
  const wave = $derived.by(() => {
    const n = Math.min(HISTORY, Math.max(8, Math.floor((waveWidth - 22) / 4)));
    return Array.from({ length: n }, (_, i) => (voice.phase === "transcribing" ? 3 : 2 + loudness(voice.levels[voice.levels.length - n + i] ?? 0) * 16));
  });

  $effect(() => {
    if (chat.busy) void voice.cancel();
  });

  let reading = $state(-1);
  async function readAloud(index: number, text: string) {
    if (reading === index) {
      handsfree.stopSpeaking();
      reading = -1;
      return;
    }
    if (handsfree.speaking) handsfree.stopSpeaking();
    reading = index;
    await handsfree.say(text);
    if (reading === index) reading = -1;
  }

  async function toggleVoice() {
    if (voice.wake) return voice.cancel();
    if (voice.phase !== "recording") return voice.start();
    const text = await voice.stop();
    if (!text) return;
    const cur = chat.input;
    chat.input = cur && !/\s$/.test(cur) ? `${cur} ${text}` : cur + text;
    await tick();
    box?.focus();
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key === "Escape" && voice.phase === "recording") {
      e.preventDefault();
      e.stopPropagation();
      void voice.cancel();
    } else if (e.key === "Escape" && floating && !e.defaultPrevented) {
      peek = false;
    }
  }

  type Speaker = { provider: string; label: string };
  function speaker(to: { provider: string; model: string } | undefined): Speaker {
    const provider = to?.provider ?? (chat.thread.provider || chat.provider);
    const model = to?.model ?? (chat.thread.model || chat.model);
    const models = provider === chat.provider ? chat.models : (chat.catalog[provider]?.models ?? []);
    return { provider, label: models.find((x) => x.id === model)?.label ?? chat.providers.find((p) => p.id === provider)?.label ?? model };
  }

  // A reply still waiting for its first output is keyed at turns.length.
  const speakers = $derived.by(() => {
    const out = new Map<number, Speaker>();
    let to: { provider: string; model: string } | undefined;
    for (let i = 0; i < chat.turns.length; i++) {
      const t = chat.turns[i];
      if (t.kind === "user") to = t.to;
      else if (i === 0 || chat.turns[i - 1].kind === "user") out.set(i, speaker(to));
    }
    if (chat.busy && chat.turns.at(-1)?.kind === "user") out.set(chat.turns.length, speaker(to));
    return out;
  });

  const summary = (t: ToolTurn) => {
    const a = t.args as Record<string, unknown> | null;
    if (!a) return "";
    return Object.entries(a)
      .slice(0, 3)
      .map(([k, v]) => `${k}=${typeof v === "object" ? JSON.stringify(v) : String(v)}`)
      .join(" ");
  };

  const recovered = $derived.by(() => {
    const ids = new Set<string>();
    chat.turns.forEach((t, i) => {
      if (t.kind !== "tool" || t.status !== "error") return;
      if (chat.turns.slice(i + 1).some((u) => u.kind === "tool" && u.name === t.name && u.status === "done")) ids.add(t.id);
    });
    return ids;
  });

  // The model mangles long trade addresses when it copies them, so the button takes the tool's own.
  const tradeLinks = $derived.by(() => {
    const out = new Map<number, Map<string, string>>();
    let links = new Map<string, string>();
    let lastBot = -1;
    const close = () => {
      if (links.size && lastBot >= 0) out.set(lastBot, links);
      links = new Map();
      lastBot = -1;
    };
    chat.turns.forEach((t, i) => {
      if (t.kind === "user") close();
      else if (t.kind === "assistant") lastBot = i;
      else if (t.kind === "tool" && t.status === "done") {
        const result = t.result as { tradeUrl?: unknown; slot?: unknown } | undefined;
        const url = result?.tradeUrl;
        if (typeof url === "string" && /^https:\/\/(?:www\.pathofexile\.com|pathofexile2\.com)\/trade/.test(url)) {
          links.set(url, typeof result?.slot === "string" ? result.slot : "");
        }
      }
    });
    if (!chat.busy) close();
    return out;
  });

  const errorHead = (e: string) => {
    const head = e.split(/;\s|\n/)[0];
    return head.length > 160 ? `${head.slice(0, 159)}…` : head;
  };
</script>

{#snippet who(s: Speaker)}
  <div class="who"><ProviderIcon id={s.provider} size={12} /><span>{s.label}</span></div>
{/snippet}

<svelte:window onkeydown={onWindowKey} onpointerdown={closePeek} />

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside data-assistant class={["chat", { windowed, onleft: onLeft }]} bind:this={panelEl} bind:clientWidth={panelWidth} style:width={windowed ? null : `${chat.width}px`} onkeydown={onPanelKey}>
  {#if !windowed}<div
    class={["grip", { dragging }]}
    role="slider"
    aria-orientation="vertical"
    aria-label={m.chat_resize()}
    aria-valuenow={chat.width}
    aria-valuemin={MIN_WIDTH}
    aria-valuemax={MAX_WIDTH}
    tabindex="0"
    onpointerdown={startResize}
    onkeydown={gripKey}
    ondblclick={() => chat.setWidth(DEFAULT_WIDTH, true)}
    title={m.chat_resize_title()}
  ></div>{/if}
  <div class={["sidewrap", { floating }]} bind:this={sidewrap}>
    <ThreadSidebar full={sideFull} {floating} ontoggle={toggleSide} onpick={() => (peek = false)} />
  </div>
  <div class="main">
    <div
      class={["head", { movable: !windowed }]}
      {@attach !windowed && dockDrag({ panel: () => panelEl, side: () => (onLeft ? "left" : "right"), drop: (s) => ui.setSidebarSide(s === "left" ? "right" : "left") })}
    >
      <span class="title">
        <span class="tname" title={chat.thread.title || m.threads_new()}>{chat.thread.title || m.threads_new()}</span>
        {#if game.isPoe1}<span class="beta" title={m.chat_poe1_beta_title()}>{m.chat_poe1_beta()}</span>{/if}
      </span>
      <div class="acts">
        <button
          class="icon"
          title={m.chat_providers_title()}
          aria-label={m.chat_provider_settings()}
          onclick={() => chat.openSettings()}
        >
          <Icon name="gear" size={17} />
        </button>
        {#if !windowed}
          <button class="icon" onclick={() => chat.popOut()} disabled={chat.busy} title={m.chat_pop_out_title()} aria-label={m.chat_pop_out()}>
            <Icon name="arrow-square-out" size={17} />
          </button>
          <button class="icon close" onclick={() => chat.toggle()} title={osKeys(m.chat_hide_title())} aria-label={m.chat_hide()}>
            <Icon name="x-square" size={17} />
          </button>
        {/if}
      </div>
    </div>

    {#if chat.experiment}
      <div class={["trying", { warn: chat.undoWarning }]}>
        <div class="trow">
          <span class="tlabel">{m.chat_reply_changed()}</span>
          {#if moved.length}
            <span class="tdelta">
              {#each moved.slice(0, 3) as d}
                <span class={d.pct > 0 ? "up" : "down"}>{signed(d.pct, 1)}% {d.label}</span>
              {/each}
            </span>
          {:else}
            <span class="tdelta dim">{m.chat_nothing_changed()}</span>
          {/if}
          <div class="grow"></div>
          <button class="btn sm" disabled={chat.busy} onclick={() => chat.keepExperiment()}>{m.chat_keep()}</button>
          <button class="btn sm ghost" disabled={chat.busy} onclick={() => chat.undoExperiment()}>{m.chat_undo()}</button>
        </div>
        {#if chat.undoWarning}
          <div class="trow sub">
            <span>{chat.undoWarning}</span>
            <div class="grow"></div>
            <button class="btn sm" disabled={chat.busy} onclick={() => chat.undoExperiment(true)}>{m.chat_undo_anyway()}</button>
            <button class="btn sm ghost" onclick={() => (chat.undoWarning = null)}>{m.common_cancel()}</button>
          </div>
        {/if}
      </div>
    {/if}

    {#if chat.checkedAt === null}
      <div class="setup">
        <p class="dim">{m.assistant_checking()}</p>
      </div>
    {:else if !chat.ready}
      <div class="setup">
        <div class="label">{m.chat_no_provider()}</div>
        <p class="dim">{m.chat_no_provider_blurb()}</p>
        <button class="btn sm" onclick={() => chat.openSettings()}>{m.chat_open_provider_settings()}</button>
      </div>
    {:else}
      <div class="logwrap">
      <div class="log scroll-hint" {@attach scrollHint} bind:this={scroller} onscroll={onScroll}>
        {#each chat.turns as turn, i}
          {#if speakers.has(i)}{@render who(speakers.get(i)!)}{/if}
          {#if turn.kind === "user"}
            <button
              class="turn user"
              onclick={() => chat.rewindTo(i)}
              disabled={chat.busy}
              title={m.chat_edit_resend()}
            >{#if turn.spoken}<span class="spoken" title={m.chat_spoken()}><Icon name="microphone" size={11} /></span>{/if}{#each splitMentions(turn.text, chat.mentions) as part, p (p)}{#if part.mention}<span class={["at", part.mention.kind]}>{part.text}</span>{:else}{part.text}{/if}{/each}{#if turn.files?.length}<span class="files">{#each turn.files as file (file.file)}<AttachmentChip {file} thread={chat.thread} />{/each}</span>{/if}</button>
          {:else if turn.kind === "assistant"}
            <div class="botwrap">
              <div class="turn bot">
                <div class="botacts">
                  {#if handsfree.canSpeak}
                    <button
                      class={["copy", { done: reading === i }]}
                      onclick={() => readAloud(i, turn.text)}
                      title={reading === i ? m.chat_stop_reading() : m.chat_read_aloud()}
                      aria-label={reading === i ? m.chat_stop_reading() : m.chat_read_aloud()}
                    >
                      <Icon name={reading === i ? "stop" : "speaker-high"} size={12} />
                    </button>
                  {/if}
                  <button
                    class={["copy", { done: copied === i }]}
                    onclick={() => copyText(i, turn.text)}
                    title={copied === i ? m.common_copied() : m.chat_copy_reply()}
                    aria-label={m.chat_copy_reply()}
                  >
                    <Icon name={copied === i ? "check" : "copy"} size={13} />
                  </button>
                </div>
                <Markdown text={turn.text} />
              </div>
              {#each tradeLinks.get(i) ?? [] as [url, slot] (url)}
                <button class="btn sm trade" onclick={() => tradeWindow.open(url)} title={url}>
                  <Icon name="magnifying-glass" size={12} />{m.chat_open_trade()}{slot ? ` (${slot})` : ""}
                </button>
              {/each}
            </div>
          {:else}
            <div class={["tool", { err: turn.status === "error", recovered: recovered.has(turn.id) }]}>
              <button class="tline" aria-expanded={!!expanded[turn.id]} onclick={() => (expanded[turn.id] = !expanded[turn.id])}>
                <span class="ticon"><Icon name={turn.lookup ? "globe" : turn.readOnly ? "eye" : "pencil"} size={11} /></span>
                <span class="tname">{turn.name}</span>
                <span class="targs">{summary(turn)}</span>
                <span class="tstat {turn.status}">{recovered.has(turn.id) ? m.chat_tool_recovered() : turn.status}</span>
                <span class={["tcaret", { open: expanded[turn.id] }]}><Icon name="caret-right" size={9} /></span>
              </button>
              {#if expanded[turn.id]}
                <div class="tbody">
                  <div class="tlabel">{m.chat_tool_args()}</div>
                  <pre>{pretty(turn.args ?? {})}</pre>
                  {#if turn.result !== undefined}
                    <div class="tlabel">{m.chat_tool_result()}</div>
                    <pre>{pretty(turn.result)}</pre>
                  {/if}
                  {#if turn.error}
                    <div class="tlabel">{m.chat_tool_error()}</div>
                    <pre>{turn.error}</pre>
                  {/if}
                </div>
              {/if}
              {#if turn.status === "awaiting" && turn.lookup}
                <div class="approve">
                  <span>{lookupSite(turn) === POB_CODE_SITE ? m.chat_code_lookup() : m.chat_web_lookup({ site: lookupSite(turn) })}</span>
                  <button class="btn sm" onclick={() => chat.resolveApproval(turn.id, true)}>{m.chat_allow()}</button>
                  <button class="btn sm ghost" onclick={() => chat.resolveApproval(turn.id, true, true)}>{m.chat_allow_site()}</button>
                  <button class="btn sm ghost" onclick={() => chat.resolveApproval(turn.id, false)}>{m.chat_skip()}</button>
                </div>
              {:else if turn.status === "awaiting" && turn.name === "new_build" && build.loaded}
                <div class="approve">
                  <span>
                    {build.info?.unsaved
                      ? m.build_replace_message({ build: `"${build.info.name}"` })
                      : m.chat_replace_open_build({ name: build.info?.name ?? m.chat_current_build() })}
                  </span>
                  <button class="btn sm" onclick={() => chat.resolveApproval(turn.id, true)}>{m.chat_run()}</button>
                  <button class="btn sm ghost" onclick={() => chat.resolveApproval(turn.id, false)}>{m.chat_skip()}</button>
                </div>
              {:else if turn.status === "awaiting"}
                <div class="approve">
                  <span>{m.chat_changes_build()}</span>
                  <button class="btn sm" onclick={() => chat.resolveApproval(turn.id, true)}>{m.chat_run()}</button>
                  <button class="btn sm ghost" onclick={() => chat.resolveApproval(turn.id, true, true)}>{m.chat_always()}</button>
                  <button class="btn sm ghost" onclick={() => chat.resolveApproval(turn.id, false)}>{m.chat_skip()}</button>
                  <label class="always"><input type="checkbox" bind:checked={chat.allowWrites} /> {m.chat_allow_all()}</label>
                </div>
              {/if}
              {#if turn.error && !expanded[turn.id]}<div class="terr">{errorHead(turn.error)}</div>{/if}
            </div>
          {/if}
        {/each}
        {#if chat.busy}
          {#if speakers.has(chat.turns.length)}{@render who(speakers.get(chat.turns.length)!)}{/if}
          <div class="dim thinking" aria-live="polite">
            <span class="dots" aria-hidden="true"><i></i><i></i><i></i></span>
            {m.chat_working()}
            {#if chat.startedAt}<WorkingTimer since={chat.startedAt} />{/if}
          </div>
        {/if}
        {#if chat.notice}
          <div class="failed">
            <div class="notice">{chat.notice}</div>
            <div class="failacts">
              {#if chat.canContinue}
                <button class="btn sm ghost" onclick={() => chat.continueRun()} disabled={chat.busy}>{m.chat_continue()}</button>
              {/if}
              <button class="btn sm ghost" onclick={copyDetails} title={m.chat_copy_details_run_title()}>{detailsCopied ? m.common_copied() : m.chat_copy_details()}</button>
            </div>
          </div>
        {/if}
        {#if chat.error}
          <div class="failed">
            <div class="terr">{chat.error}</div>
            <div class="failacts">
              <button class="btn sm ghost" onclick={() => chat.retryLast()} disabled={chat.busy}>{m.chat_try_again()}</button>
              <button class="btn sm ghost" onclick={copyDetails} title={m.chat_copy_details_error_title()}>{detailsCopied ? m.common_copied() : m.chat_copy_details()}</button>
              <button class="btn sm ghost" onclick={() => chat.revealLog().catch((e) => (chat.error = String(e)))} title={m.chat_open_log_title()}>{m.chat_open_log()}</button>
            </div>
          </div>
        {/if}
        {#if handsfree.readError}
          <div class="failed">
            <div class="terr">{m.chat_read_aloud_failed({ error: handsfree.readError })}</div>
            <div class="failacts">
              <button class="btn sm ghost" onclick={() => (handsfree.readError = null)}>{m.common_close()}</button>
            </div>
          </div>
        {/if}
        {#if !chat.turns.length && !chat.busy}
          <div class="dim empty">
            <div class="egs">
              <button class="eg" onclick={() => { chat.input = m.chat_eg_ehp_prompt(); chat.send(); }}>{m.chat_eg_ehp()}</button>
              <button class="eg" onclick={() => { chat.input = m.chat_eg_defences_prompt(); chat.send(); }}>{m.chat_eg_defences()}</button>
              <button class="eg" onclick={() => { chat.input = m.chat_eg_resists_prompt(); chat.send(); }}>{m.chat_eg_resists()}</button>
            </div>
          </div>
        {/if}
      </div>
      {#if !stuck}
        <button class="toend" onclick={toEnd}><Icon name="arrow-down" size={11} /> {m.chat_scroll_end()}</button>
      {/if}
      </div>

      <div class="composer">
        {#if slashHits.length}
          <div class="slash scroll-hint" {@attach scrollHint}>
            <div class="slabel">{m.chat_builtin_tools({ count: chat.toolNames.length })}</div>
            {#each slashHits as t, i}
              <button class={["srow", { sel: i === slashIndex }]} onclick={() => pickTool(t.name)}>
                <span class="sname">{t.name}</span>
                <span class={["skind", { ro: t.read_only }]}>{t.read_only ? m.chat_tool_read() : m.chat_tool_write()}</span>
                <span class="sdesc">{t.description}</span>
              </button>
            {/each}
          </div>
        {/if}
        {#if atHits.length}
          <div class="slash scroll-hint" role="listbox" aria-label={m.chat_mention_list()} {@attach scrollHint}>
            {#each atHits as hit, i (hit.kind + hit.name)}
              <button class={["srow", { sel: i === atIndex }]} role="option" aria-selected={i === atIndex} onmousedown={(e) => e.preventDefault()} onclick={() => pickMention(hit)}>
                <span class={["at", hit.kind]}>{hit.label}</span>
                <span class="skind ro">{KIND[hit.kind]()}</span>
                {#if hit.detail}<span class="sdesc">{hit.kind === "unique" ? gameLocale.base(hit.detail) : hit.detail.split(" / ").map((l) => gameLocale.statLine(l)).join(" / ")}</span>{/if}
              </button>
            {/each}
          </div>
        {/if}
        {#if chat.queue.length}
          <div class="queue">
            {#each chat.queue as item (item.id)}
              <div class="qrow">
                <span class="qnext">{m.chat_queue_next()}</span>
                <button class="qtext" onclick={() => { chat.editQueued(item.id); box?.focus(); }} title={m.chat_queue_edit()}>{item.text || item.files.map((f) => f.name).join(", ")}</button>
                {#if item.text && item.files.length}<span class="qfiles"><Icon name="paperclip" size={11} />{item.files.length}</span>{/if}
                <button class="icon" onclick={() => chat.dropQueued(item.id)} title={m.chat_queue_remove()} aria-label={m.chat_queue_remove()}><Icon name="x" size={11} /></button>
              </div>
            {/each}
          </div>
        {/if}
        {#if chat.files.length || chat.attaching}
          <div class="files draft">
            {#each chat.files as file (file.file)}<AttachmentChip {file} thread={chat.thread} onremove={() => chat.removeFile(file.file)} />{/each}
            {#if chat.attaching}<span class="dim small">{m.chat_attaching()}</span>{/if}
          </div>
        {/if}
        {#if voice.phase !== "idle"}
          <div class={["listen", { working: voice.phase === "transcribing" }]}>
            <span class="wave" aria-hidden="true" bind:clientWidth={waveWidth}>
              {#each wave as h, i (i)}<i style:height="{h}px" style:--i={i % 16}></i>{/each}
            </span>
            {#if voice.phase === "recording"}
              {#if voice.since}<span class="ltime"><WorkingTimer since={voice.since} /></span>{/if}
              <button class="btn sm ghost lcancel" onclick={() => voice.cancel()}>{m.common_cancel()} <Kbd keys="Esc" /></button>
            {:else}
              <span class="ltext" aria-live="polite">{m.chat_voice_working()}</span>
            {/if}
          </div>
        {/if}
        <textarea
          bind:this={box}
          class="ta"
          rows="2"
          hidden={voice.phase !== "idle"}
          placeholder={chat.busy ? m.chat_placeholder_busy() : m.chat_placeholder()}
          bind:value={chat.input}
          onkeydown={onKeydown}
          oninput={trackCaret}
          onkeyup={trackCaret}
          onclick={trackCaret}
          onpaste={onPaste}
          onfocus={() => chat.touch()}
        ></textarea>
        <div class="bar">
          <div class="left">
            <ModelPicker />
            {#if chat.supportsEffort || chat.supportsFast}
              <span class="sep"></span>
              <TraitsPicker />
            {/if}
            <span class="sep"></span>
            <ChangesPicker />
          </div>
          <div class="right">
            {#if chat.needsWarm && chat.warmNote}
              <span class="warm {chat.warm}" title={chat.warmDetail || m.chat_warm_title()}>
                <span class="wdot"></span>{chat.warmNote}
              </span>
            {/if}
            <ContextMeter />
            <button class="mic" onclick={pickFiles} title={m.chat_attach_title()} aria-label={m.chat_attach()}><Icon name="paperclip" size={14} /></button>
            {#if voice.ready && !chat.busy}
              <button
                class={["mic", { rec: voice.phase === "recording", wait: voice.phase === "transcribing" }]}
                style:--lvl={loudness(voice.level)}
                onclick={toggleVoice}
                disabled={voice.phase === "transcribing"}
                aria-pressed={voice.phase === "recording"}
                title={voice.phase === "recording" ? m.chat_voice_stop() : voice.phase === "transcribing" ? m.chat_voice_working() : m.chat_voice_start()}
                aria-label={voice.phase === "recording" ? m.chat_voice_stop() : m.chat_voice_start()}
              >
                <Icon name={voice.phase === "recording" ? "stop" : "microphone"} size={voice.phase === "recording" ? 12 : 14} />
              </button>
            {/if}
            {#if chat.busy}
              <button class="send stop" onclick={() => chat.stop()} title={m.chat_stop()} aria-label={m.chat_stop()}>
                <Icon name="stop" size={12} />
              </button>
            {/if}
            {#if !chat.busy || chat.canSend}
              <button class="send" onclick={() => chat.send()} disabled={!chat.canSend || chat.warm === "loading" || chat.warm === "priming"} title={chat.warm === "loading" || chat.warm === "priming" ? m.chat_waiting_model() : chat.busy ? m.chat_send_after() : m.chat_send()} aria-label={chat.busy ? m.chat_send_after() : m.chat_send()}>
                <Icon name="arrow-up" size={13} />
              </button>
            {/if}
          </div>
        </div>
        {#if chat.imagesBlocked}<div class="terr small">{m.chat_images_blocked()}</div>{/if}
        {#if chat.attachError}<div class="terr small">{chat.attachError}</div>{/if}
        {#if chat.modelsError}<div class="terr small">{chat.modelsError}</div>{/if}
        {#if voice.error}<div class="terr small">{voice.error}</div>{/if}
      </div>
    {/if}
  </div>
  {#if dropping}<div class="drop">{m.chat_drop()}</div>{/if}
</aside>

<style>
  .chat {
    position: relative;
    display: flex;
    flex: none;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    overflow: hidden;
  }
  .chat.windowed {
    flex: 1;
    min-height: 0;
    border: 0;
    border-radius: 0;
  }
  .sidewrap {
    position: relative;
    display: flex;
    flex: none;
    min-height: 0;
    border-right: 1px solid var(--line-1);
  }
  .sidewrap.floating {
    width: 44px;
  }
  .main {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  /* Sits over the border, wider than it looks so it is easy to grab. */
  .grip {
    position: absolute;
    top: 0;
    bottom: 0;
    left: -3px;
    width: 7px;
    z-index: 10;
    cursor: col-resize;
    touch-action: none;
  }
  .chat.onleft .grip {
    left: auto;
    right: -3px;
  }
  .grip:hover::after,
  .grip:focus-visible::after,
  .grip.dragging::after {
    content: "";
    position: absolute;
    inset: 0 3px;
    background: var(--focus);
  }
  .grip:focus-visible {
    outline: none;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line-1);
  }
  .head.movable {
    cursor: grab;
  }
  .acts {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .tname {
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-0);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .beta {
    padding: 0 5px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    color: var(--fg-2);
    font-size: var(--fs-2xs);
    line-height: 16px;
    white-space: nowrap;
  }
  .icon {
    display: grid;
    place-items: center;
    width: 28px;
    height: 26px;
    padding: 0;
    background: none;
    border: 1px solid transparent;
    border-radius: var(--r-1);
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .icon:hover:not(:disabled),
  .icon.on {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .icon.close:hover:not(:disabled) {
    color: var(--bad);
  }
  .icon:disabled {
    opacity: var(--fade-off);
  }
  .setup {
    padding: 14px;
  }
  .setup p {
    font-size: var(--fs-xs);
    line-height: 1.55;
    margin: 6px 0 12px;
  }
  .logwrap {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .toend {
    position: absolute;
    bottom: 8px;
    left: 50%;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 3px 10px;
    background: var(--bg-2);
    border: 1px solid var(--line-2);
    border-radius: 999px;
    box-shadow: var(--shadow-pop);
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .toend:hover {
    color: var(--fg-0);
  }
  .log {
    flex: 1;
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .turn {
    font-size: var(--fs-md);
    line-height: 1.55;
    white-space: pre-wrap;
    word-break: break-word;
  }
  /* A button so it is reachable by keyboard, styled as the message bubble. */
  .user {
    align-self: flex-end;
    max-width: 85%;
    margin-top: 8px;
    background: var(--bg-active);
    border: 1px solid var(--line-2);
    border-radius: var(--r-2) var(--r-2) var(--r-1) var(--r-2);
    padding: 6px 10px;
    font: inherit;
    color: var(--fg-0);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .user:first-child {
    margin-top: 0;
  }
  .user:hover:not(:disabled) {
    background: color-mix(in oklab, var(--bg-active), var(--fg-0) 7%);
  }
  .who {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 2px 0 -4px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .user:focus-visible {
    border-color: var(--focus);
    outline: none;
  }
  .user:disabled {
    cursor: var(--cursor-arrow, default);
  }
  .failed {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .failed .terr,
  .failed .notice {
    flex: 1 1 100%;
  }
  .failacts {
    display: flex;
    gap: 6px;
    margin-left: auto;
  }
  .trade {
    margin-top: 8px;
    gap: 6px;
  }
  .bot {
    display: flow-root;
    color: var(--fg-0);
    white-space: normal;
  }
  /* The app turns selection off globally; text worth copying opts back in. */
  .bot,
  .tbody pre,
  .terr,
  .notice {
    user-select: text;
  }
  .botacts {
    float: right;
    display: flex;
    gap: 4px;
    margin: 0 0 0 8px;
  }
  .copy {
    display: grid;
    place-items: center;
    width: 22px;
    height: 20px;
    padding: 0;
    background: var(--bg-2);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    color: var(--fg-3);
    /* Faint rather than hidden: a hover-only control goes unfound. */
    opacity: 0.3;
    transition: opacity 90ms linear;
    cursor: var(--cursor-pointer, pointer);
  }
  .botwrap:hover .copy,
  .copy:focus-visible,
  .copy.done {
    opacity: 1;
  }
  .copy:hover {
    color: var(--fg-0);
  }
  .copy.done {
    color: var(--ok);
  }
  .spoken {
    display: inline-grid;
    margin-right: 6px;
    color: var(--fg-2);
    vertical-align: -1px;
  }
  .tool {
    border-left: 2px solid var(--line-2);
    padding: 3px 0 3px 8px;
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }
  .tool.err {
    border-left-color: var(--bad);
  }
  .tline {
    display: flex;
    gap: 6px;
    align-items: center;
    width: 100%;
    padding: 0;
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .tline:hover .tname {
    color: var(--fg-0);
  }
  .ticon,
  .tcaret {
    display: grid;
    place-items: center;
    color: var(--fg-3);
    flex: none;
  }
  .tcaret {
    transition: transform 120ms ease;
  }
  .tcaret.open {
    transform: rotate(90deg);
  }
  .tbody {
    margin: 4px 0 2px 17px;
  }
  .tlabel {
    color: var(--fg-3);
    font-family: var(--font-ui);
    font-size: var(--fs-2xs);
    margin: 4px 0 2px;
  }
  .tbody pre {
    margin: 0;
    max-height: 240px;
    overflow: auto;
    padding: 6px 8px;
    background: var(--bg-2);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    color: var(--fg-1);
    font-size: var(--fs-2xs);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .tname {
    color: var(--fg-1);
  }
  .targs {
    color: var(--fg-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    flex: 1;
  }
  .tstat {
    color: var(--fg-3);
    font-size: var(--fs-2xs);
  }
  .tstat.done {
    color: var(--ok);
  }
  .tstat.error {
    color: var(--bad);
  }
  .tool.err.recovered {
    border-left-color: var(--warn);
  }
  .tool.recovered .tstat.error {
    color: var(--warn);
  }
  .tool.recovered .terr {
    color: var(--fg-3);
  }
  .tstat.awaiting {
    color: var(--warn);
  }
  .approve {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    margin-top: 5px;
    color: var(--warn);
    font-size: var(--fs-2xs);
  }
  .approve > span {
    flex: 1 0 100%;
  }
  .always {
    display: flex;
    align-items: center;
    gap: 3px;
    color: var(--fg-3);
  }
  .terr {
    color: var(--bad);
    font-size: var(--fs-xs);
    word-break: break-word;
  }
  .notice {
    color: var(--warn);
    font-size: var(--fs-xs);
    line-height: 1.45;
  }
  .thinking {
    font-size: var(--fs-xs);
    display: flex;
    align-items: center;
    gap: 6px;
  }
  /* Three dots pulsing in sequence, in the text colour: the same beat as the
     status bar pulse so the two indicators read as one system. */
  .dots {
    display: inline-flex;
    gap: 3px;
    margin-left: 4px;
  }
  .dots i {
    width: 4px;
    height: 4px;
    border-radius: 50%;
    background: currentColor;
    animation: pulse 1.2s ease-in-out infinite;
  }
  .dots i:nth-child(2) {
    animation-delay: 0.2s;
  }
  .dots i:nth-child(3) {
    animation-delay: 0.4s;
  }
  .empty {
    font-size: var(--fs-sm);
    line-height: 1.5;
  }
  .egs {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-top: 10px;
  }
  .eg {
    text-align: left;
    background: none;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    padding: 4px 7px;
    cursor: var(--cursor-pointer, pointer);
  }
  .eg:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }

  /* Composer: one bordered card holding the box and its controls. */
  .composer {
    container: composer / inline-size;
    position: relative;
    margin: 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-2);
  }
  .composer:focus-within {
    border-color: var(--line-2);
  }
  .listen {
    display: flex;
    align-items: center;
    gap: 8px;
    box-sizing: border-box;
    height: calc(3 * var(--fs-md) + 13px);
    padding: 9px 8px 4px 10px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .wave {
    display: flex;
    flex: 1 1 0;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
    min-width: 72px;
    height: 28px;
    padding: 0 12px;
    overflow: hidden;
    border-radius: 999px;
    background: var(--bg-0);
  }
  .wave i {
    flex: none;
    width: 2px;
    border-radius: 1px;
    background: var(--fg-0);
    transition: height 70ms linear;
  }
  .listen.working .wave i {
    animation: pulse 1.2s ease-in-out infinite;
    animation-delay: calc(var(--i) * 75ms);
  }
  .ltext {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ltime {
    flex: none;
    color: var(--fg-3);
  }
  .lcancel {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
  }
  .ta[hidden] {
    display: none;
  }
  .ta {
    display: block;
    width: 100%;
    box-sizing: border-box;
    resize: none;
    background: none;
    border: 0;
    outline: none;
    color: var(--fg-0);
    font-family: var(--font-ui);
    font-size: var(--fs-md);
    line-height: 1.5;
    padding: 9px 10px 4px;
    field-sizing: content;
    min-height: calc(3em + 13px);
    max-height: 200px;
  }
  .ta::placeholder {
    color: var(--fg-3);
  }
  .drop {
    position: absolute;
    inset: 0;
    z-index: 20;
    display: grid;
    place-items: center;
    border: 2px dashed var(--focus);
    border-radius: inherit;
    background: color-mix(in oklab, var(--bg-1) 88%, transparent);
    color: var(--fg-0);
    font-size: var(--fs-md);
    pointer-events: none;
  }
  .files {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .user .files:not(:first-child) {
    margin-top: 6px;
  }
  .composer > .terr {
    padding: 0 10px 8px;
  }
  .files.draft {
    padding: 8px 10px 0;
  }
  .at {
    color: var(--fg-0);
    font-weight: 600;
  }
  .at.unique {
    color: var(--c-unique);
  }
  .queue {
    display: flex;
    flex-direction: column;
    padding: 4px 6px 4px 10px;
    border-bottom: 1px solid var(--line-1);
    font-size: var(--fs-xs);
  }
  .qrow {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .qnext {
    flex: none;
    color: var(--fg-3);
  }
  .qtext {
    flex: 1;
    min-width: 0;
    padding: 3px 0;
    overflow: hidden;
    border: 0;
    background: none;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    text-overflow: ellipsis;
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
  }
  .qtext:hover {
    color: var(--fg-0);
  }
  .qfiles {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 3px;
    color: var(--fg-3);
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    padding: 4px 6px 6px 4px;
  }
  .left {
    display: flex;
    align-items: center;
    gap: 1px;
    min-width: 0;
    flex: 1;
  }
  .right {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
  }
  .sep {
    width: 1px;
    height: 14px;
    margin: 0 3px;
    background: var(--line-1);
    flex: none;
  }
  .grow {
    flex: 1;
  }
  .warm {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-2xs);
    color: var(--fg-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 200px;
  }
  .wdot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    background: var(--fg-3);
    flex: 0 0 auto;
  }
  .warm.loading .wdot,
  .warm.priming .wdot {
    background: var(--warn);
    animation: pulse 1.2s ease-in-out infinite;
  }
  .warm.ready .wdot {
    background: var(--ok);
  }
  .warm.failed .wdot {
    background: var(--bad);
  }
  .trying {
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-2);
    font-size: var(--fs-2xs);
  }
  .trying.warn .tlabel {
    color: var(--warn);
  }
  .trow {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 8px;
  }
  .trow.sub {
    border-top: 1px solid var(--line-1);
    color: var(--warn);
  }
  .tlabel {
    color: var(--fg-2);
  }
  .tdelta {
    display: flex;
    gap: 7px;
    font-family: var(--font-num);
  }
  .tdelta .up {
    color: var(--ok);
  }
  .tdelta .down {
    color: var(--bad);
  }
  .tdelta.dim {
    color: var(--fg-3);
  }
  .send {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    background: var(--fg-0);
    border: 0;
    border-radius: 50%;
    color: var(--bg-1);
    cursor: var(--cursor-pointer, pointer);
    transition: transform 100ms ease;
  }
  .send:hover:not(:disabled) {
    transform: scale(1.06);
  }
  .send:disabled {
    background: var(--bg-3);
    color: var(--fg-4);
    cursor: var(--cursor-arrow, default);
  }
  .mic {
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 50%;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .mic:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .mic.rec {
    color: var(--fg-0);
    border-color: var(--bad);
    box-shadow: 0 0 0 calc(var(--lvl, 0) * 5px) color-mix(in oklab, var(--bad) 35%, transparent);
    transition: box-shadow 60ms linear;
  }
  .mic.wait {
    cursor: var(--cursor-arrow, default);
    animation: pulse 1.2s ease-in-out infinite;
  }
  .send.stop {
    background: var(--bg-3);
    border: 1px solid var(--line-2);
    color: var(--fg-0);
  }

  .slash {
    position: absolute;
    bottom: calc(100% + 6px);
    left: 0;
    right: 0;
    max-height: 260px;
    overflow-y: auto;
    background-color: var(--bg-2);
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    padding: 4px;
    z-index: 5;
  }
  .slabel {
    color: var(--fg-3);
    font-size: var(--fs-2xs);
    padding: 3px 6px 5px;
  }
  .srow {
    display: block;
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    border-radius: var(--r-1);
    padding: 4px 6px;
    color: var(--fg-1);
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .srow:hover,
  .srow.sel {
    background: var(--bg-hover);
  }
  .sname {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    color: var(--fg-0);
  }
  .skind {
    font-family: var(--font-ui);
    font-size: var(--fs-2xs);
    color: var(--warn);
    margin-left: 6px;
  }
  .skind.ro {
    color: var(--fg-3);
  }
  .sdesc {
    display: block;
    color: var(--fg-3);
    font-size: var(--fs-2xs);
    line-height: 1.4;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
