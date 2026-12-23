<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { tick } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { ui, NOTE_COLOURS_MAX, type NoteColour } from "$lib/state/ui.svelte";
  import NotesText from "$lib/components/NotesText.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import { block, colour, indent, link, section, toggleLines, toggleMark, type Edit } from "$lib/notes-edit";
  import { m } from "$lib/paraglide/messages";

  let text = $state("");
  let loadedFor = -1;
  let timer = 0;
  let area = $state<HTMLTextAreaElement | null>(null);
  let strip = $state<HTMLDivElement | null>(null);
  let editing = $state(false);
  let managing = $state(false);
  let tabOut = false;

  // PoB's own notes palette, from Data/Global.lua.
  const COLOURS: [string, string][] = [
    ["Normal", "^xC8C8C8"],
    ["Magic", "^x8888FF"],
    ["Rare", "^xFFFF77"],
    ["Unique", "^xAF6025"],
    ["Fire", "^xB97123"],
    ["Cold", "^x3F6DB3"],
    ["Lightning", "^xADAA47"],
    ["Chaos", "^xD02090"],
    ["Strength", "^xE05030"],
    ["Dexterity", "^x70FF70"],
    ["Intelligence", "^x7070FF"],
    ["Default", "^7"],
  ];

  type Make = (value: string, start: number, end: number) => Edit;
  const tools = $derived<{ icon: IconName; label: string; make: Make }[][]>([
    [
      { icon: "text-h", label: m.notes_tool_heading(), make: (v, s, e) => toggleLines(v, s, e, "heading") },
      { icon: "text-b", label: m.notes_tool_bold(), make: (v, s, e) => toggleMark(v, s, e, "**", m.notes_ph_bold()) },
      { icon: "code", label: m.notes_tool_code(), make: (v, s, e) => toggleMark(v, s, e, "`", m.notes_ph_code()) },
    ],
    [
      { icon: "list-bullets", label: m.notes_tool_bullets(), make: (v, s, e) => toggleLines(v, s, e, "bullet") },
      { icon: "list-numbers", label: m.notes_tool_numbers(), make: (v, s, e) => toggleLines(v, s, e, "number") },
    ],
    [
      { icon: "link", label: m.notes_tool_link(), make: (v, s, e) => link(v, s, e, m.notes_ph_link()) },
      { icon: "table", label: m.notes_tool_table(), make: (v, _, e) => block(v, e, e, table(m.notes_ph_column()), m.notes_ph_column()) },
      { icon: "minus", label: m.notes_tool_rule(), make: (v, _, e) => block(v, e, e, "---", "") },
      { icon: "caret-circle-down", label: m.notes_tool_section(), make: (v, s, e) => section(v, s, e, m.notes_ph_title()) },
    ],
  ]);

  const table = (column: string) => `| ${column} | ${column} |\n| --- | --- |\n|  |  |`;

  function run(make: Make) {
    const el = area;
    if (!el) return;
    const e = make(el.value, el.selectionStart, el.selectionEnd);
    el.focus();
    el.setSelectionRange(e.from, e.to);
    // insertText keeps the change on the text box's undo stack, which setting the value would clear.
    if (!document.execCommand("insertText", false, e.insert)) {
      el.setRangeText(e.insert, e.from, e.to, "end");
      el.dispatchEvent(new Event("input", { bubbles: true }));
    }
    el.setSelectionRange(...e.select);
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Shift" || e.key === "Control" || e.key === "Alt" || e.key === "Meta") return;
    if (e.key === "Escape") {
      tabOut = true;
      return;
    }
    const leave = tabOut;
    tabOut = false;
    if (e.key !== "Tab" || e.ctrlKey || e.altKey || e.metaKey || leave) return;
    e.preventDefault();
    run((v, s, t) => indent(v, s, t, e.shiftKey));
  }

  function setColour(i: number, patch: Partial<NoteColour>) {
    ui.setNoteColours(ui.noteColours.map((c, j) => (j === i ? { ...c, ...patch } : c)));
  }

  async function addColour() {
    ui.setNoteColours([...ui.noteColours, { name: m.notes_colour_default({ n: ui.noteColours.length + 1 }), hex: "FFFFFF" }]);
    await tick();
    const names = strip?.querySelectorAll<HTMLInputElement>("input.input");
    names?.[names.length - 1]?.select();
  }

  $effect(() => {
    const key = build.info ? build.info.name + build.info.file : null;
    if (key === null) return;
    // The engine restarts rev on load, so a drop means another build was opened.
    const rev = build.rev;
    if (loadedFor === -1 || rev < loadedFor) {
      engine.getNotes().then((r) => {
        text = r.text;
        editing = !r.text.trim();
        caret = { start: 0, end: 0 };
      });
    }
    loadedFor = rev;
  });

  $effect(() => {
    let alive = true;
    const off = listen<{ tool: string }>("mcp:changed", (e) => {
      if (!["set_notes", "rollback", "load_build", "new_build"].includes(e.payload.tool)) return;
      clearTimeout(timer);
      engine.getNotes().then((r) => {
        if (!alive) return;
        text = r.text;
        if (e.payload.tool !== "set_notes" && e.payload.tool !== "rollback") editing = !r.text.trim();
        else if (r.text.trim()) editing = false;
      });
    });
    return () => {
      alive = false;
      void off.then((f) => f());
    };
  });

  let caret = { start: 0, end: 0 };

  async function toggleEdit() {
    if (editing && area) caret = { start: area.selectionStart, end: area.selectionEnd };
    editing = !editing;
    if (editing) {
      await tick();
      area?.setSelectionRange(caret.start, caret.end);
      // keepScroll puts back where the box was scrolled; a plain focus would jump to the caret first.
      area?.focus({ preventScroll: true });
    }
  }

  function onInput() {
    clearTimeout(timer);
    timer = window.setTimeout(() => build.run(() => engine.setNotes(text), { sync: false }), 400);
  }
</script>

<div class="page">
  <div class="toolbar">
    {#each tools as group, g (g)}
      {#each group as t (t.icon)}
        <button class="tool" disabled={!editing} title={t.label} aria-label={t.label} onclick={() => run(t.make)}><Icon name={t.icon} size={15} /></button>
      {/each}
      <span class="vr"></span>
    {/each}
    {#each COLOURS as [name, code] (name)}
      <button class="swatch" disabled={!editing} title={m.notes_insert({ name, code })} onclick={() => run((v, s, e) => colour(v, s, e, code))}>
        <PobText text={code + name} />
      </button>
    {/each}
    {#each ui.noteColours as c, i (i)}
      <button class="swatch" disabled={!editing} title={m.notes_insert({ name: c.name, code: `^x${c.hex}` })} onclick={() => run((v, s, e) => colour(v, s, e, `^x${c.hex}`))}>
        <PobText text={`^x${c.hex}${c.name}`} />
      </button>
    {/each}
    <button class={["tool", { on: managing }]} aria-pressed={managing} title={m.notes_colours_title()} aria-label={m.notes_colours()} onclick={() => (managing = !managing)}>
      <Icon name="palette" size={15} />
    </button>
    <span class="vr"></span>
    <button class={["btn sm", { on: editing }]} aria-pressed={editing} title={m.notes_edit_title()} onclick={toggleEdit}>{m.notes_edit()}</button>
  </div>
  {#if managing}
    <div class="colours" role="group" aria-label={m.notes_colours()} bind:this={strip}>
      {#each ui.noteColours as c, i (i)}
        <div class="colour">
          <input class="pick" type="color" value={`#${c.hex}`} aria-label={m.notes_colour_pick({ name: c.name })} oninput={(e) => setColour(i, { hex: e.currentTarget.value.slice(1) })} />
          <input
            class="input name"
            value={c.name}
            maxlength="40"
            aria-label={m.notes_colour_name()}
            onchange={(e) => setColour(i, { name: e.currentTarget.value.trim() || c.name })}
            onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
          <button class="tool" title={m.notes_colour_remove({ name: c.name })} aria-label={m.notes_colour_remove({ name: c.name })} onclick={() => ui.setNoteColours(ui.noteColours.filter((_, j) => j !== i))}>
            <Icon name="x" size={12} />
          </button>
        </div>
      {/each}
      <button class="btn sm" disabled={ui.noteColours.length >= NOTE_COLOURS_MAX} onclick={addColour}><Icon name="plus" size={12} />{m.notes_colour_add()}</button>
    </div>
  {/if}
  {#if editing}
    <textarea
      class="notes selectable"
      {@attach keepScroll("notes:edit")}
      bind:this={area}
      bind:value={text}
      oninput={onInput}
      onkeydown={onKey}
      placeholder={m.notes_placeholder()}
    ></textarea>
    <details class="syntax dim">
      <summary>{m.notes_formatting()}</summary>
      <div>{m.notes_syntax()}</div>
      <div>{m.notes_tab_hint()}</div>
      <pre>{m.notes_example({ anchor: "{#campaign}" })}</pre>
    </details>
  {:else}
    <div class="notes preview selectable scroll-hint" {@attach scrollHint} {@attach keepScroll("notes:preview")}>
      {#if text.trim()}<NotesText {text} />{:else}<span class="dim">{m.notes_empty()}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .toolbar,
  .colours {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 4px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .colours {
    gap: 8px;
  }
  .vr {
    width: 1px;
    height: 16px;
    margin: 0 4px;
    background: var(--line-1);
  }
  .tool {
    appearance: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 24px;
    padding: 0;
    border: 1px solid transparent;
    border-radius: var(--r-1);
    background: none;
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .tool:hover:not(:disabled) {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .tool.on {
    border-color: color-mix(in oklab, var(--focus) 55%, var(--line-2));
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .tool:disabled {
    opacity: var(--fade-off);
    cursor: var(--cursor-arrow, default);
  }
  .swatch {
    appearance: none;
    background: none;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    padding: 2px 7px;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .swatch:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .swatch:disabled {
    opacity: var(--fade-off);
    cursor: var(--cursor-arrow, default);
  }
  .colour {
    display: flex;
    align-items: center;
    gap: 4px;
  }
  .pick {
    width: 24px;
    height: 22px;
    padding: 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: none;
    cursor: var(--cursor-pointer, pointer);
  }
  .pick::-webkit-color-swatch-wrapper {
    padding: 2px;
  }
  .pick::-webkit-color-swatch {
    border: 0;
    border-radius: 2px;
  }
  .name {
    width: 12ch;
    height: 22px;
    font-size: var(--fs-xs);
  }
  .syntax {
    padding: 4px 20px;
    border-top: 1px solid var(--line-0);
    background: var(--bg-1);
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
  }
  .syntax summary {
    cursor: pointer;
  }
  .syntax pre {
    margin-block: 0.35rem 0;
    white-space: pre-wrap;
  }
  .notes.preview {
    container: notes / inline-size;
    font-family: var(--font-ui);
    font-size: var(--fs-lg);
    line-height: 1.6;
    overflow: auto;
  }
  .notes {
    flex: 1;
    border: 0;
    outline: none;
    resize: none;
    background: var(--bg-0);
    color: var(--fg-0);
    padding: 16px 20px;
    font-family: var(--font-mono);
    font-size: var(--fs-sm);
    line-height: 1.55;
    tab-size: 4;
  }
  .notes::placeholder {
    font-family: var(--font-ui);
  }
</style>
