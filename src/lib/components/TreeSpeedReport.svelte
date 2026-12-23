<script lang="ts">
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { m } from "$lib/paraglide/messages";
  import { verdict, type PhaseStats, type SpeedResult } from "$lib/tree/speed";

  let { result, report, gpu, onclose }: { result: SpeedResult; report: string; gpu: boolean; onclose: () => void } = $props();

  let copied = $state(false);

  const rows = $derived<[string, PhaseStats][]>([
    [m.tree_speed_pan(), result.pan],
    [m.tree_speed_zoom(), result.zoom],
    [m.tree_speed_hover(), result.hover],
  ]);
  const words = $derived({ ok: m.tree_speed_ok(), warn: m.tree_speed_warn(), bad: m.tree_speed_bad() });
  const sharp = $derived(result.steps.some((s) => s == null) ? null : Math.max(...(result.steps as number[])));

  async function copy() {
    await writeText(report).catch(() => {});
    copied = true;
  }
</script>

<div class="modal" role="presentation" onclick={onclose}>
  <div
    class="panel dialog"
    role="dialog"
    aria-modal="true"
    aria-label={m.tree_speed_title()}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => {
      if (e.key === "Escape") onclose();
    }}
  >
    <div class="label">{m.tree_speed_title()}</div>
    <dl>
      {#each rows as [name, p] (name)}
        {const v = $derived(verdict(p, result.display))}
        <div class="line">
          <dt>{name}</dt>
          <dd class="num">{m.tree_speed_fps({ fps: Math.round(p.fps) })}</dd>
          <dd class={v}>{words[v]}</dd>
        </div>
      {/each}
      <div class="line">
        <dt>{m.tree_speed_sharp()}</dt>
        <dd class="num">{sharp == null ? m.tree_speed_sharp_never() : m.tree_speed_ms({ ms: Math.round(sharp) })}</dd>
        <dd></dd>
      </div>
    </dl>
    <p class="dim">{gpu ? m.tree_speed_mode_gpu() : m.tree_speed_mode_tiles()} · <span class="num">{m.tree_speed_display({ hz: Math.round(result.display) })}</span></p>
    <div class="actions">
      {#if copied}<span class="dim" role="status">{m.common_copied()}</span>{/if}
      <button class="btn primary" onclick={copy} {@attach (node) => node.focus()}>{m.tree_speed_copy()}</button>
      <button class="btn ghost" onclick={onclose}>{m.common_close()}</button>
    </div>
  </div>
</div>

<style>
  .modal {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
  }
  .dialog {
    width: 360px;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: 1fr auto 5em;
    gap: 6px 16px;
    font-size: var(--fs-sm);
  }
  .line {
    display: contents;
  }
  dt {
    color: var(--fg-1);
  }
  dd {
    margin: 0;
    text-align: right;
  }
  dd.num {
    color: var(--fg-0);
  }
  .ok {
    color: var(--ok);
  }
  .warn {
    color: var(--warn);
  }
  .bad {
    color: var(--bad);
  }
  p {
    margin: 0;
    font-size: var(--fs-xs);
  }
  .actions {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
    align-items: center;
  }
</style>
