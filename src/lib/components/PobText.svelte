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

  // Translation of PoB game entities (display-only layer). Fetched asynchronously
  // and cached by the engine; only needed when itemLanguage differs from English.
  let transText = $state<string | null>(null);
  let translated = $state<boolean>(false);

  const targetLang = $derived(locale.itemLanguage);
  const dual = $derived(locale.itemLanguageDual === "on");

  // English is the base language: nothing to translate. Also skip text that is
  // already in a non-Latin script (e.g. Cyrillic for Russian) — re-translating
  // it would only pollute the untranslated log.
  const alreadyTarget = $derived(
    targetLang === "en" ||
      /[\u0400-\u04FF]/.test(text ?? "") || // Cyrillic (Russian)
      /\p{Script=Han}/u.test(text ?? "") || // CJK (Chinese/Japanese)
      /\p{Script=Hangul}/u.test(text ?? "") || // Korean
      /\p{Script=Thai}/u.test(text ?? ""), // Thai
  );

  $effect(() => {
    const t = text;
    // Reset before any async work so a stale translation never flashes when
    // the line changes (lists re-render rows in place).
    transText = null;
    translated = false;
    if (!t || alreadyTarget) return;
    if (targetLang !== "en") {
      translateForRender(t, targetLang).then(({ text: tr, translated: ok }) => {
        // Guard against a late reply for a line that is no longer shown.
        if (text !== t) return;
        transText = tr;
        translated = ok;
        if (!ok) {
          void logUntranslated(plain);
        }
      });
    }
  });

  // In dual mode, the translated text (itemLanguage) is primary and the English
  // original is shown as an additional grey line below. Skip the second line
  // when there is no real translation (i.e. the bridge fell back to the English original).
  const hasTrans = $derived(dual && transText && translated);
</script>

{#if targetLang !== "en" && transText && !dual}
  {#each parsePobText(transText ?? "") as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
{:else if hasTrans}
  <div class="dual">
    {#each parsePobText(transText ?? "") as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
    <span class="dual-additional">{#each spans as s}<span>{s.text}</span>{/each}</span>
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
  .dual-additional {
    font-size: 0.75em;
    color: var(--fg-2);
    opacity: 0.8;
  }
</style>
