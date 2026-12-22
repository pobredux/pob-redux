<script lang="ts">
  import type { ConfigOption } from "$lib/engine.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { num, phone } from "./data.svelte";

  $effect(() => phone.need("config"));

  const norm = (v: unknown) => (v === undefined || v === null || v === false ? null : String(v));
  const label = (o: ConfigOption) => stripPobText(o.label ?? o.var).replace(/:\s*$/, "");
  function show(o: ConfigOption, v: unknown): string {
    if (o.type === "check") return v ? "On" : "Off";
    if (v === undefined || v === null) return "Not set";
    if (o.type === "list") return stripPobText(o.list?.find((x) => x.val === v)?.label ?? String(v));
    if (typeof v === "number") return num(v, Number.isInteger(v) ? 0 : 2);
    return String(v);
  }

  const sections = $derived.by(() => {
    const cfg = phone.config?.config ?? {};
    const out = new Map<string, { o: ConfigOption; value: string }[]>();
    const seen = new Set<string>();
    for (const o of phone.options ?? []) {
      const v = cfg[o.var];
      if (!o.type || seen.has(o.var) || norm(v) === norm(o.defaultState)) continue;
      seen.add(o.var);
      const key = o.section ?? "Other";
      if (!out.has(key)) out.set(key, []);
      out.get(key)!.push({ o, value: show(o, v) });
    }
    return [...out].map(([title, rows]) => ({ title, rows }));
  });
  const setName = $derived.by(() => {
    const c = phone.config;
    if (!c || c.sets.length < 2) return null;
    return c.sets.find((s) => s.active)?.title ?? `Set ${c.activeConfigSet}`;
  });
</script>

{#if !phone.config || !phone.options}
  <p class="wait">Loading configuration…</p>
{:else}
  {#if setName}<p class="set">Configuration set: <span>{setName}</span></p>{/if}
  {#if !sections.length}
    <p class="wait">Every option is at its default.</p>
  {:else}
    <p class="lead">Set by you</p>
    {#each sections as sec (sec.title)}
      <h2>{sec.title}</h2>
      <dl>
        {#each sec.rows as r (r.o.var)}
          <div>
            <dt>{label(r.o)}</dt>
            <dd class={{ num: r.o.type === "count" || r.o.type === "integer" }}>{r.value}</dd>
          </div>
        {/each}
      </dl>
    {/each}
  {/if}
{/if}

<style>
  .wait {
    color: var(--fg-3);
    margin: 16px 0;
  }
  .set {
    margin: 16px 0 0;
    color: var(--fg-2);
    font-size: 14px;
  }
  .set span {
    color: var(--fg-0);
  }
  .lead {
    margin: 16px 0 0;
    font-size: 15px;
    font-weight: 600;
    color: var(--fg-0);
  }
  h2 {
    margin: 16px 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  dl {
    margin: 0;
    border-top: 1px solid var(--line-1);
  }
  dl div {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 16px;
    padding: 9px 0;
    border-bottom: 1px solid var(--line-1);
    font-size: 14px;
  }
  dt {
    color: var(--fg-1);
    min-width: 0;
  }
  dd {
    margin: 0;
    color: var(--fg-0);
    text-align: right;
    flex: none;
    max-width: 50%;
  }
</style>
