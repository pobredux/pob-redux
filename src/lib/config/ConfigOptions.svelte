<script lang="ts">
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import type { ConfigOption } from "$lib/engine.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import { configLabel } from "$lib/pob-labels";
  import { stripPobText } from "$lib/pobtext";
  import { configData as data, isChanged, listLabel } from "./data.svelte";

  let { items }: { items: ConfigOption[] } = $props();
</script>

<div class="items">
  <!-- PoB's PoE2 options repeat a var, so the var cannot be the key. -->
  {#each items as o, i (o)}
    {const v = $derived(data.config[o.var])}
    {const ph = $derived(data.placeholder[o.var])}
    {const list = $derived(data.lists[o.var] ?? o.list)}
    {#if o.group && o.group !== items[i - 1]?.group}
      <div class="ogroup"><PobText text={configLabel(o.group.replace(/:\s*$/, ""))} /></div>
    {/if}
    <label class={["opt", { set: isChanged(o, v) }]} title={o.tooltip ? configLabel(o.tooltip) : undefined}>
      <span class="olabel"><PobText text={configLabel(o.label ?? o.var)} /></span>
      {#if o.type === "check"}
        <input type="checkbox" checked={v === true} onchange={(e) => data.set(o, (e.target as HTMLInputElement).checked ? true : null)} />
      {:else if o.type === "list" && list && list.length > 8}
        <SearchSelect
          small
          width="180px"
          value={String(v ?? "")}
          options={[
            ...(list.some((x) => x.val === "") ? [] : [{ value: "", label: ph != null ? `(${stripPobText(listLabel(list.find((x) => String(x.val) === String(ph))?.label) || String(ph))})` : "—" }]),
            ...list.map((e) => ({ value: String(e.val ?? ""), label: stripPobText(listLabel(e.label) ?? "") })),
          ]}
          label={stripPobText(configLabel(o.label ?? o.var))}
          onchange={(raw) => {
            const opt = list.find((x) => String(x.val ?? "") === raw);
            data.set(o, opt ? opt.val : null);
          }}
        />
      {:else if o.type === "list" && list}
        <select
          class="select sm"
          value={v ?? ""}
          onchange={(e) => {
            const raw = (e.target as HTMLSelectElement).value;
            const opt = list.find((x) => String(x.val ?? "") === raw);
            data.set(o, opt ? opt.val : null);
          }}
        >
          {#if !list.some((x) => x.val === "")}
            <option value="">{ph != null ? `(${listLabel(list.find((x) => String(x.val) === String(ph))?.label) || ph})` : "—"}</option>
          {/if}
          {#each list as e}
            <option value={String(e.val ?? "")}>{listLabel(e.label)}</option>
          {/each}
        </select>
      {:else if o.type === "count" || o.type === "integer" || o.type === "countAllowZero"}
        <input
          class="input sm num"
          type="number"
          value={v ?? ""}
          placeholder={ph != null ? String(ph) : ""}
          onchange={(e) => {
            const s = (e.target as HTMLInputElement).value;
            data.set(o, s === "" ? null : Number(s));
          }}
        />
      {:else}
        <input
          class="input sm"
          type="text"
          value={v ?? ""}
          placeholder={ph != null ? String(ph) : ""}
          onchange={(e) => {
            const s = (e.target as HTMLInputElement).value;
            data.set(o, s === "" ? null : s);
          }}
        />
      {/if}
    </label>
  {/each}
</div>

<style>
  .items {
    display: flex;
    flex-direction: column;
  }
  .opt {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 5px 12px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
    color: var(--fg-2);
    min-height: 32px;
    cursor: var(--cursor-pointer, pointer);
  }
  .opt:last-child {
    border-bottom: 0;
  }
  .opt:hover {
    background: var(--bg-hover);
    color: var(--fg-1);
  }
  .opt.set {
    background: var(--bg-2);
    color: var(--fg-0);
  }
  .opt input[type="text"],
  .opt input[type="number"] {
    cursor: text;
  }
  .ogroup {
    padding: 10px 12px 2px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  .olabel {
    min-width: 0;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .sm {
    height: 22px;
    font-size: var(--fs-xs);
  }
  .input.sm {
    flex: none;
    width: 90px;
    text-align: right;
  }
  .select.sm {
    flex: none;
    max-width: 180px;
  }
  input[type="checkbox"] {
    accent-color: var(--fg-0);
  }
</style>
