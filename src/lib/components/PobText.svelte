<script lang="ts">
  import { parsePobText } from "$lib/pobtext";
  import { parseCalcText } from "$lib/calc-colours";
  import { stripPobText } from "$lib/pobtext";
  import { locale } from "$lib/state/locale.svelte";
  import { translateForRender } from "$lib/engine.svelte";
  import { logUntranslated } from "$lib/state/rulogger.svelte";

  let {
    text,
    defaultColor = null,
    calcs = false,
  }: { text: string | null | undefined; defaultColor?: string | null; calcs?: boolean } = $props();

  const spans = $derived(calcs ? parseCalcText(text ?? "") : parsePobText(text ?? ""));
  const plain = $derived(stripPobText(text ?? ""));

  // Russian translation (display-only layer). Fetched asynchronously and cached
  // by the engine; only needed for RU / DUAL itemLanguage modes.
  let ruText = $state<string | null>(null);
  let ruTranslated = $state<boolean>(false);

  // Text that already contains Cyrillic is Russian already: render it as-is and
  // never send it to the translator (that would only pollute the untranslated
  // log with paraglide labels and other localized strings).
  const alreadyRu = $derived(/[\u0400-\u04FF]/.test(text ?? ""));

  $effect(() => {
    const mode = locale.itemLanguage;
    const t = text;
    // Reset before any async work so a stale translation never flashes when
    // the line changes (lists re-render rows in place).
    ruText = null;
    ruTranslated = false;
    if (!t || alreadyRu) return;
    if (mode === "RU" || mode === "DUAL") {
      translateForRender(t).then(({ text: ru, translated }) => {
        // Guard against a late reply for a line that is no longer shown.
        if (text !== t) return;
        ruText = ru;
        ruTranslated = translated;
        if (!translated) {
          void logUntranslated(plain);
        }
      });
    }
  });

  // In DUAL mode, skip the grey Russian line when there is no real translation
  // (i.e. the bridge fell back to the English original).
  const hasRu = $derived(locale.itemLanguage === "DUAL" && ruText && ruTranslated);
</script>

{#if locale.itemLanguage === "RU" && ruText}
  {#each parsePobText(ruText) as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
{:else if locale.itemLanguage === "DUAL" && hasRu}
  <div class="dual">
    {#each spans as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
    <span class="dual-ru">{ruText}</span>
  </div>
{:else}
  {#each spans as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
{/if}

<style>
  .dual {
    display: flex;
    flex-direction: column;
    gap: 1px;
    line-height: 1.2;
  }
  .dual-ru {
    font-size: 0.75em;
    color: var(--fg-2);
    opacity: 0.8;
  }
</style>
