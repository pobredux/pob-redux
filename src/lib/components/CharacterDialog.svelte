<script lang="ts">
  import { untrack } from "svelte";
  import ClassBackdrop from "./ClassBackdrop.svelte";
  import Icon from "./Icon.svelte";
  import { engine, type ClassChangeCheck, type ClassInfo } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { game, GAME_LABEL } from "$lib/state/game.svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";

  let { mode, folder = null, onclose }: { mode: "new" | "ascendancy"; folder?: string | null; onclose: () => void } = $props();

  const info = build.info;
  const isNew = untrack(() => mode === "new");
  let classId = $state<number | null>(isNew ? null : (info?.classId ?? 0));
  let ascId = $state(isNew ? 0 : (info?.ascendClassId ?? 0));
  let secondaryId = $state(isNew ? 0 : (info?.secondaryAscendClassId ?? 0));
  let level = $state(isNew ? (appOptions.values?.defaultCharLevel ?? 1) : (info?.level ?? 1));
  let auto = $state(isNew ? false : (info?.levelAuto ?? false));
  let busy = $state(false);
  let fromPreview = $state(false);
  let latestClasses = $state<ClassInfo[] | null>(null);
  let previewClasses = $state<ClassInfo[]>([]);

  const latest = untrack(() => (isNew ? (build.meta?.latestTreeVersion ?? null) : null));
  const preview = untrack(() => (isNew ? (build.meta?.previewTreeVersions.at(-1) ?? null) : null));
  if (latest) build.classesOf(latest).then((c) => (latestClasses = c)).catch(() => {});
  if (preview) build.classesOf(preview).then((c) => (previewClasses = c)).catch(() => {});

  const version = $derived(latest && latestClasses ? latest : (build.tree?.treeVersion ?? ""));
  const classList = $derived(latestClasses ?? build.classes);
  const extraClasses = $derived(previewClasses.filter((p) => !classList.some((c) => c.name === p.name)));
  const classCount = $derived(classList.length + extraClasses.length);
  const artVersion = $derived(fromPreview && preview ? preview : version);
  const cls = $derived(classId == null ? null : ((fromPreview ? extraClasses : classList).find((c) => c.id === classId) ?? null));
  const asc = $derived(cls?.ascendancies.find((a) => a.id === ascId) ?? null);
  const classNames = $derived(classList.map((c) => c.name));
  const gameName = $derived(GAME_LABEL[game.current]);

  let check = $state<ClassChangeCheck | null>(null);
  let checking = $state(false);
  let keep = $state<"connect" | "reset">("connect");
  let checkSeq = 0;
  const apart = $derived(check != null && check.classId === classId && !check.connected);

  async function changeClass(id: number) {
    const seq = ++checkSeq;
    check = null;
    checking = false;
    keep = "connect";
    pickClass(id);
    if (!info || id === info.classId) return;
    checking = true;
    try {
      const r = await engine.classChangeCheck(id);
      if (seq !== checkSeq) return;
      check = r;
      if (r.pathNodes == null) keep = "reset";
    } finally {
      if (seq === checkSeq) checking = false;
    }
  }

  const canSubmit = $derived(
    mode === "new"
      ? classId != null
      : !!info &&
          !checking &&
          (classId !== info.classId ||
            ascId !== info.ascendClassId ||
            secondaryId !== (info.secondaryAscendClassId ?? 0) ||
            auto !== info.levelAuto ||
            (!auto && level !== info.level)),
  );

  const refund = $derived(
    mode === "ascendancy" && !!info?.ascendClassName && (classId !== info.classId || ascId !== info.ascendClassId) && info.points.ascUsed > 0,
  );

  type AttrKey = "str" | "dex" | "int";
  const ATTR_COLOR: Record<AttrKey, string> = {
    str: "var(--c-life)",
    dex: "var(--c-gem)",
    int: "var(--c-mana)",
  };
  const ATTR_LABEL: Record<AttrKey, string> = {
    str: "Strength",
    dex: "Dexterity",
    int: "Intelligence",
  };

  function primaryAttrs(c: ClassInfo | null | undefined): AttrKey[] {
    if (!c) return [];
    const vals: [AttrKey, number][] = [
      ["str", c.str ?? 0],
      ["dex", c.dex ?? 0],
      ["int", c.int ?? 0],
    ];
    const max = Math.max(...vals.map(([, v]) => v));
    if (max <= 0) return [];
    return vals.filter(([, v]) => v >= max * 0.9).map(([k]) => k);
  }

  const accentBg = $derived.by(() => {
    const attrs = primaryAttrs(cls);
    if (attrs.length === 0) return "var(--fg-1)";
    if (attrs.length === 1) return ATTR_COLOR[attrs[0]];
    return `linear-gradient(90deg, ${attrs.map((a) => ATTR_COLOR[a]).join(", ")})`;
  });

  const accentSolid = $derived.by(() => {
    const attrs = primaryAttrs(cls);
    return attrs.length ? ATTR_COLOR[attrs[0]] : "var(--line-2)";
  });

  const attrFocusLabel = $derived(
    primaryAttrs(cls)
      .map((a) => gameLocale.clientLabel(ATTR_LABEL[a]))
      .join(" / "),
  );

  function pickClass(id: number, isPreview = false) {
    if (id === classId && isPreview === fromPreview) return;
    classId = id;
    fromPreview = isPreview;
    ascId = 0;
  }

  async function apply() {
    if (busy || !canSubmit || classId == null) return;
    busy = true;
    try {
      if (mode === "new") {
        const created = await build.newBuild(undefined, folder ?? undefined, false);
        if (!created) return;
        if (fromPreview && preview && cls) {
          await build.convertTree(false, preview, true);
          const target = build.classes.find((c) => c.name === cls.name);
          const targetAsc = target?.ascendancies.find((a) => a.name === asc?.name);
          if (target) await build.selectClass(target.id, targetAsc?.id ?? 0);
        } else if (classId !== created.classId || ascId !== created.ascendClassId) {
          await build.selectClass(classId, ascId);
        }
        if (secondaryId !== (created.secondaryAscendClassId ?? 0)) {
          await build.selectClass(undefined, undefined, secondaryId);
        }
        if (auto !== build.info?.levelAuto) await build.setLevelAuto(auto);
        if (!auto && level !== build.info?.level) await build.setLevel(level);
        build.view = "tree";
        onclose();
        return;
      }
      const now = build.info;
      if (!now) return;
      if (classId !== now.classId) await build.selectClass(classId, ascId, undefined, keep === "connect");
      else if (ascId !== now.ascendClassId) await build.selectClass(undefined, ascId);
      if (secondaryId !== (now.secondaryAscendClassId ?? 0)) await build.selectClass(undefined, undefined, secondaryId);
      if (auto !== build.info?.levelAuto) await build.setLevelAuto(auto);
      if (!auto && level !== build.info?.level) await build.setLevel(level);
      onclose();
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && !busy && onclose()} />

<div class="overlay" role="presentation" onclick={() => !busy && onclose()}>
  <div
    class={["modal", { narrow: mode === "ascendancy" }]}
    role="dialog"
    aria-modal="true"
    aria-label={mode === "new" ? m.char_new_title() : m.char_asc_title()}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Enter" && canSubmit && !busy && apply()}
  >
    <div class="mhead">
      <span class="mtitle">{mode === "new" ? m.char_new_title() : m.char_asc_title()}</span>
      <span class="mgame">{gameName}</span>
      {#if mode === "new" && folder}
        <span class="folder small">{folder}</span>
      {/if}
      <button class="close" type="button" aria-label={m.common_close()} disabled={busy} onclick={onclose}>
        <Icon name="x" size={14} />
      </button>
    </div>

    <div class="hero scope-dark" style:--hero-accent={accentSolid}>
      <div class="hero-media">
        {#if cls}
          <ClassBackdrop version={artVersion} mode="hero" className={cls.name} ascendancy={asc?.name ?? null} />
        {:else if classNames.length}
          <ClassBackdrop {version} mode="montage" montage={classNames} />
        {/if}
      </div>
      <div class="hero-scrim" aria-hidden="true"></div>
      <div class="hero-content">
        <div class="hero-eyebrow">
          <span>{gameName}</span>
          {#if cls}
            <span class="sep">·</span>
            <span>{gameLocale.className(cls.name)}</span>
          {/if}
          {#if cls && fromPreview && preview}
            <span class="sep">·</span>
            <span>{m.char_preview({ version: preview.replace("_", ".") })}</span>
          {/if}
        </div>
        <div class="hero-title">{asc ? gameLocale.className(asc.name) : cls ? gameLocale.className(cls.name) : m.char_choose_class()}</div>
        <div class="hero-rule" style:background={accentBg}></div>
        {#if cls && (cls.str != null || cls.dex != null || cls.int != null)}
          <div class="hero-stats">
            {#if cls.str != null}<span class="stat"><span class="dot str"></span><span class="k">{gameLocale.clientLabel("Str")}</span><span class="num">{cls.str}</span></span>{/if}
            {#if cls.dex != null}<span class="stat"><span class="dot dex"></span><span class="k">{gameLocale.clientLabel("Dex")}</span><span class="num">{cls.dex}</span></span>{/if}
            {#if cls.int != null}<span class="stat"><span class="dot int"></span><span class="k">{gameLocale.clientLabel("Int")}</span><span class="num">{cls.int}</span></span>{/if}
            {#if !asc}
              <span class="stat-sep">·</span>
              <span class="k">{m.char_base_class()}</span>
            {/if}
          </div>
        {:else}
          <div class="hero-hint">{m.char_choose_class_hint()}</div>
        {/if}
      </div>
    </div>

    <div class="body">
      {#if mode === "new"}
        <div class="section">
          <div class="shead">
            <span class="stitle">{m.char_class()}</span>
            {#if attrFocusLabel}<span class="dim xs">{attrFocusLabel}</span>{/if}
          </div>
          {#snippet classCard(c: ClassInfo, previewOf: string | null)}
            {const attrs = $derived(primaryAttrs(c))}
            {const selected = $derived(c.id === classId && fromPreview === !!previewOf)}
            <button class={["art-card cls-card scope-dark", { on: selected }]} type="button" disabled={busy} onclick={() => pickClass(c.id, !!previewOf)}>
              <div class="card-media">
                <ClassBackdrop version={previewOf ?? version} mode="class" className={c.name} />
              </div>
              <div class="card-scrim" aria-hidden="true"></div>
              {#if previewOf}
                <span class="tag">{m.char_preview({ version: previewOf.replace("_", ".") })}</span>
              {/if}
              {#if selected}
                <span class="check" aria-hidden="true"><Icon name="check" size={10} /></span>
              {/if}
              <div class="card-foot">
                <span class="cname">{gameLocale.className(c.name)}</span>
                {#if attrs.length}
                  <span class="dots" aria-hidden="true">
                    {#each attrs as a (a)}<span class="dot {a}"></span>{/each}
                  </span>
                {/if}
              </div>
            </button>
          {/snippet}
          <div class={["cls-grid", { two: classCount > 8 }]} style:--cols={Math.max(1, classCount > 8 ? Math.ceil(classCount / 2) : classCount)}>
            {#each classList as c (c.id)}
              {@render classCard(c, null)}
            {/each}
            {#each extraClasses as c (c.id)}
              {@render classCard(c, preview)}
            {/each}
          </div>
        </div>
      {/if}

      {#if mode === "ascendancy"}
        <label class="row">
          <span class="stitle">{m.char_class()}</span>
          <select class="select" value={classId} disabled={busy} onchange={(e) => changeClass(Number(e.currentTarget.value))}>
            {#each classList as c (c.id)}
              <option value={c.id}>{gameLocale.className(c.name)}</option>
            {/each}
          </select>
        </label>
        {#if apart && check && cls}
          <div class="note apart" role="radiogroup" aria-labelledby="class-apart">
            <p id="class-apart">{m.char_class_apart({ name: gameLocale.className(cls.name) })}</p>
            {#if check.pathNodes != null}
              <label class="opt">
                <input type="radio" name="class-tree" value="connect" bind:group={keep} disabled={busy} />
                {m.char_connect_path({ count: check.pathNodes })}
              </label>
            {/if}
            <label class="opt">
              <input type="radio" name="class-tree" value="reset" bind:group={keep} disabled={busy} />
              {m.char_reset_tree({ count: check.used })}
            </label>
          </div>
        {/if}
      {/if}

      {#if cls}
        <div class="section">
          <div class="shead">
            <span class="stitle">{m.char_ascendancy()}</span>
            <span class="dim xs">{gameLocale.className(cls.name)}</span>
          </div>
          <div class="asc-grid">
            <button
              class={["art-card asc-card none-card scope-dark", { on: ascId === 0 }]}
              type="button"
              disabled={busy}
              onclick={() => (ascId = 0)}
              ondblclick={() => canSubmit && apply()}
            >
              <span class="none-dash" aria-hidden="true">—</span>
              <div class="none-copy">
                <span class="aname">{m.sidebar_ascendancy_none()}</span>
                <span class="asub">{m.char_base_class()}</span>
              </div>
              {#if ascId === 0}
                <span class="check" aria-hidden="true"><Icon name="check" size={10} /></span>
              {/if}
            </button>
            {#each cls.ascendancies as a (a.id)}
              {const selected = $derived(a.id === ascId)}
              <button
                class={["art-card asc-card scope-dark", { on: selected }]}
                type="button"
                disabled={busy}
                onclick={() => (ascId = a.id)}
                ondblclick={() => {
                  ascId = a.id;
                  apply();
                }}
              >
                <div class="card-media">
                  <ClassBackdrop version={artVersion} mode="ascendancy" className={cls.name} ascendancy={a.name} />
                </div>
                <div class="card-scrim" aria-hidden="true"></div>
                {#if selected}
                  <span class="check" aria-hidden="true"><Icon name="check" size={10} /></span>
                {/if}
                <div class="card-foot">
                  <span class="aname">{gameLocale.className(a.name)}</span>
                </div>
              </button>
            {/each}
          </div>
        </div>
      {/if}

      {#if cls && build.secondaryAscendancies.length}
        <label class="row">
          <span class="stitle">{m.sidebar_second_ascendancy()}</span>
          <select class="select" bind:value={secondaryId} disabled={busy}>
            <option value={0}>{m.sidebar_ascendancy_none()}</option>
            {#each build.secondaryAscendancies as a (a.id)}
              <option value={a.id}>{gameLocale.className(a.name)}</option>
            {/each}
          </select>
        </label>
      {/if}

      {#if refund && info}
        <p class="note">{m.char_refund({ count: info.points.ascUsed, name: gameLocale.className(info.ascendClassName) })}</p>
      {/if}
    </div>

    <div class="foot">
      <span class="summary small">
        {#if asc && cls}
          <span class="sum-hi">{gameLocale.className(asc.name)}</span><span class="dim"> · {gameLocale.className(cls.name)}</span>
        {:else if cls}
          <span class="sum-hi">{gameLocale.className(cls.name)}</span>
        {:else}
          <span class="dim">{m.char_choose_class()}</span>
        {/if}
      </span>
      {#if mode === "new"}
        <div class="lvl-ctl">
          <span class="dim xs">{m.sidebar_level()}</span>
          <input class="input num lvl" type="number" min="1" max="100" bind:value={level} disabled={auto || busy} />
          <button
            class={["btn sm auto", { on: auto }]}
            aria-pressed={auto}
            type="button"
            disabled={busy}
            title={auto ? m.sidebar_level_auto_on() : m.sidebar_level_auto_off()}
            onclick={() => (auto = !auto)}
          >
            {m.sidebar_level_auto()}
          </button>
        </div>
      {/if}
      <span class="grow"></span>
      <button class="btn sm ghost" type="button" disabled={busy} onclick={onclose}>{m.common_cancel()}</button>
      {#if mode === "new"}
        <button class="btn sm primary act" type="button" disabled={busy || !canSubmit} onclick={apply}>{m.char_start()}</button>
      {:else}
        <button class="btn sm primary act" type="button" disabled={busy || !canSubmit} onclick={apply}>{m.char_apply()}</button>
      {/if}
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 120;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--backdrop);
    backdrop-filter: blur(4px);
  }
  .modal {
    width: 860px;
    max-width: 94vw;
    max-height: 92vh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
  }
  .modal.narrow {
    width: 680px;
  }
  .mhead {
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 11px 16px;
    border-bottom: 1px solid var(--line-0);
  }
  .mtitle {
    font-size: var(--fs-md);
    font-weight: 600;
    color: var(--fg-0);
  }
  .mgame {
    font-size: var(--fs-sm);
    color: var(--fg-3);
  }
  .folder {
    padding: 1px 7px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-2);
    color: var(--fg-2);
  }
  .close {
    margin-left: auto;
    align-self: center;
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .close:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .hero {
    position: relative;
    height: 184px;
    flex: none;
    overflow: hidden;
    background: #0d0d10;
    border-bottom: 1px solid color-mix(in oklch, var(--hero-accent) 42%, var(--line-0));
  }
  .hero-media {
    position: absolute;
    inset: 0;
    opacity: 0.92;
  }
  .hero-scrim {
    position: absolute;
    inset: 0;
    background:
      linear-gradient(90deg, #0d0d10 0%, rgb(13 13 16 / 0.94) 24%, rgb(13 13 16 / 0.52) 48%, rgb(13 13 16 / 0.08) 76%, rgb(13 13 16 / 0.25) 100%),
      linear-gradient(to top, rgb(13 13 16 / 0.8) 0%, transparent 42%);
    pointer-events: none;
  }
  .hero-content {
    position: relative;
    z-index: 1;
    height: 100%;
    padding: 20px 24px;
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    gap: 6px;
    max-width: 56%;
  }
  .hero-eyebrow {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .sep {
    color: var(--fg-3);
  }
  .hero-title {
    font-size: 26px;
    font-weight: 700;
    line-height: 1.1;
    letter-spacing: -0.02em;
    color: var(--fg-0);
  }
  .hero-rule {
    width: 38px;
    height: 2.5px;
    border-radius: 2px;
    margin: 2px 0 3px;
  }
  .hero-stats {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .hero-stats .k {
    color: var(--fg-3);
  }
  .stat {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .stat-sep {
    color: var(--fg-4);
  }
  .hero-hint {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .dot {
    width: 5px;
    height: 5px;
    border-radius: 50%;
    flex: none;
  }
  .dot.str {
    background: var(--c-life);
  }
  .dot.dex {
    background: var(--c-gem);
  }
  .dot.int {
    background: var(--c-mana);
  }
  .body {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 14px 18px 16px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }
  .section {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .shead {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
  }
  .stitle {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-1);
  }
  .xs {
    font-size: var(--fs-xs);
  }
  .cls-grid {
    display: grid;
    grid-template-columns: repeat(var(--cols), minmax(0, 1fr));
    gap: 7px;
  }
  .asc-grid {
    display: grid;
    grid-template-columns: 112px repeat(auto-fit, minmax(150px, 1fr));
    gap: 8px;
  }
  .art-card {
    position: relative;
    appearance: none;
    padding: 0;
    overflow: hidden;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: #101014;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
    transition:
      border-color 0.14s ease,
      box-shadow 0.14s ease;
  }
  .cls-card {
    height: 116px;
  }
  .cls-grid.two .cls-card {
    height: 92px;
  }
  .asc-card {
    height: 132px;
  }
  .card-media {
    position: absolute;
    inset: 0;
    filter: brightness(0.62) saturate(0.72);
    transform: scale(1);
    transition:
      filter 0.16s ease,
      transform 0.22s ease;
  }
  .art-card:hover:not(:disabled) {
    border-color: var(--line-2);
  }
  .art-card:hover:not(:disabled) .card-media {
    filter: brightness(0.95) saturate(1);
    transform: scale(1.04);
  }
  .art-card.on {
    border-color: var(--fg-0);
    box-shadow: inset 0 0 0 1px var(--fg-0);
  }
  .art-card.on .card-media {
    filter: brightness(1.05) saturate(1.08);
  }
  .card-scrim {
    position: absolute;
    inset: 0;
    background: linear-gradient(to top, rgb(8 8 11 / 0.92) 0%, rgb(8 8 11 / 0.36) 44%, transparent 78%);
    pointer-events: none;
  }
  .card-foot {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 4px;
    padding: 7px 8px;
  }
  .cname,
  .aname {
    font-size: var(--fs-sm);
    font-weight: 600;
    line-height: 1.15;
    color: var(--fg-1);
    text-shadow: 0 1px 3px rgb(0 0 0 / 0.8);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .art-card:hover .cname,
  .art-card:hover .aname,
  .art-card.on .cname,
  .art-card.on .aname {
    color: var(--fg-0);
  }
  .tag {
    position: absolute;
    top: 6px;
    left: 6px;
    z-index: 2;
    padding: 1px 5px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: rgb(8 8 11 / 0.72);
    color: var(--fg-1);
    font-size: var(--fs-xs);
    line-height: 1.4;
    white-space: nowrap;
  }
  .dots {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    flex: none;
  }
  .check {
    position: absolute;
    top: 6px;
    right: 6px;
    z-index: 2;
    width: 18px;
    height: 18px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--fg-0);
    color: #0d0d10;
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.55);
  }
  .none-card {
    display: flex;
    flex-direction: column;
    justify-content: flex-end;
    padding: 9px 10px;
    background: #101014;
  }
  .none-card:hover:not(:disabled) {
    background: #17171d;
  }
  .none-card.on {
    background: #1a1a21;
  }
  .none-dash {
    position: absolute;
    top: 34%;
    left: 50%;
    transform: translate(-50%, -50%);
    font-size: 18px;
    color: var(--fg-3);
  }
  .none-copy {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .asub {
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .row .select {
    width: 220px;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 18px;
    background: var(--bg-0);
    border-top: 1px solid var(--line-0);
  }
  .summary {
    color: var(--fg-2);
    white-space: nowrap;
  }
  .sum-hi {
    color: var(--fg-0);
    font-weight: 600;
  }
  .lvl-ctl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding-left: 12px;
    border-left: 1px solid var(--line-0);
  }
  .lvl {
    width: 54px;
    height: 25px;
    text-align: center;
  }
  .lvl::-webkit-inner-spin-button {
    display: none;
  }
  .auto {
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
  }
  .act {
    min-width: 84px;
  }
  .grow {
    flex: 1;
  }
  .note {
    margin: 0;
    padding: 8px 10px;
    border: 1px solid var(--warn);
    border-radius: var(--r-1);
    font-size: var(--fs-sm);
    color: var(--warn);
  }
  .apart {
    display: grid;
    gap: 6px;
  }
  .apart p {
    margin: 0;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  @media (max-width: 720px) {
    .cls-grid {
      grid-template-columns: repeat(4, minmax(0, 1fr));
    }
    .asc-grid {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }
</style>
