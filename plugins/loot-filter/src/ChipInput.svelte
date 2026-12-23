<script lang="ts">
  import { Icon, m } from "$lib/plugin-api";

  let {
    values, suggestions = [], label, placeholder = "", unknown = "", onchange,
  }: {
    values: string[];
    suggestions?: string[];
    label: string;
    placeholder?: string;
    unknown?: string;
    onchange: (values: string[]) => void;
  } = $props();

  const list = $props.id();
  let text = $state("");
  let field = $state<HTMLInputElement>();
  const isStrange = (value: string) => Boolean(unknown) && suggestions.length > 0 && !suggestions.includes(value);
  const strange = $derived(values.some(isStrange));
  const options = $derived.by(() => {
    const term = text.trim().toLowerCase();
    if (term.length < 2) return [];
    return suggestions.filter((value) => value.toLowerCase().includes(term) && !values.includes(value)).slice(0, 30);
  });

  function add(value: string) {
    const parts = value.split(/[,\n]/).map((part) => part.replace(/["\\]/g, "").trim()).filter((part) => part && !values.includes(part));
    if (parts.length) onchange([...values, ...parts]);
    text = "";
    if (field) field.value = "";
  }

  function keys(event: KeyboardEvent) {
    if (event.key === "Enter" || event.key === ",") {
      event.preventDefault();
      add(text);
    } else if (event.key === "Backspace" && !text && values.length) {
      onchange(values.slice(0, -1));
    }
  }

  function input(event: Event & { currentTarget: HTMLInputElement }) {
    text = event.currentTarget.value;
    const picked = !(event instanceof InputEvent) || event.inputType === "insertReplacementText";
    if (picked && suggestions.includes(text)) add(text);
  }
</script>

<div class="chips input" role="group" aria-label={label}>
  {#each values as value}
    <span class={["chip", { strange: isStrange(value) }]}>
      {value}
      <button type="button" aria-label={m.loot_filter_remove_value({ value })} onclick={() => onchange(values.filter((other) => other !== value))}>
        <Icon name="x" size={10} />
      </button>
    </span>
  {/each}
  <input
    bind:this={field}
    list={list}
    value={text}
    aria-label={label}
    autocomplete="off"
    spellcheck="false"
    placeholder={values.length ? "" : placeholder}
    onkeydown={keys}
    oninput={input}
    onblur={() => text.trim() && add(text)}
  />
  <datalist id={list}>
    {#each options as option}
      <option value={option}></option>
    {/each}
  </datalist>
</div>
{#if strange}
  <p class="note">{unknown}</p>
{/if}

<style>
  .chips {
    height: auto;
    min-height: 30px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    padding: 3px 4px;
    cursor: text;
  }
  .chips:focus-within {
    border-color: var(--focus);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 20px;
    padding: 0 2px 0 7px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-2);
    color: var(--fg-1);
    font-size: var(--fs-xs);
  }
  .chip.strange {
    border-style: dashed;
    border-color: var(--warn);
    color: var(--warn);
  }
  .chip button {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    padding: 0;
    border: 0;
    border-radius: 3px;
    background: transparent;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .chip button:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  input {
    flex: 1;
    min-width: 90px;
    height: 22px;
    padding: 0 4px;
    border: 0;
    outline: none;
    background: transparent;
    color: var(--fg-0);
    font: inherit;
    font-size: var(--fs-sm);
  }
  .note {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--warn);
  }
  input::placeholder {
    color: var(--fg-3);
  }
</style>
