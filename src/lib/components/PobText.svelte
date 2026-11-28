<script lang="ts">
  import { parsePobText } from "$lib/pobtext";
  import { parseCalcText } from "$lib/calc-colours";
  import { stripPobText } from "$lib/pobtext";
  import { locale } from "$lib/state/locale.svelte";
  import { translateForRender } from "$lib/engine.svelte";
  import { logUntranslated } from "$lib/state/rulogger.svelte";

  /** Approximated glyph width in em units (Geist variable sans-serif), shared with scripts/string-width-check.ts. */
  function charWidthDev(ch: string): number {
    const code = ch.codePointAt(0)!;
    if (code >= 0x4e00 && code <= 0x9fff) return 1.0;
    if (code >= 0x3400 && code <= 0x4dbf) return 1.0;
    if (code >= 0xf900 && code <= 0xfaff) return 1.0;
    if (code >= 0xac00 && code <= 0xd7af) return 1.0;
    if (code >= 0x0400 && code <= 0x04ff) return 0.62;
    if (code >= 0x0e00 && code <= 0x0e7f) return 0.66;
    if (code <= 0x007f) return 0.52;
    return 0.60;
  }

  /** Approximated line width in pixels at the given font size. */
  function measureTextWidthDev(text: string | null | undefined, fontSize: number): number {
    if (!text) return 0;
    let width = 0;
    for (const ch of text) width += charWidthDev(ch);
    return width * fontSize;
  }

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

  // In dual mode, skip the grey second line when there is no real translation
  // (i.e. the bridge fell back to the English original).
  const hasTrans = $derived(dual && transText && translated);

  // Dev-only QA: warn when a rendered line is likely to overflow the sidebar/tooltip
  // width limits (180px / 148px at ~13px font). Approximated from character widths;
  // see scripts/string-width-check.ts for the same measurement logic.
  $effect(() => {
    if (!import.meta.env.DEV) return;
    const devWidth = measureTextWidthDev(plain, 13);
    const devLimit = 180; // sidebar/tooltip line limit
    if (devWidth > devLimit) {
      console.warn(
        `[PobText] line likely overflows ${devLimit}px: ${Math.round(devWidth)}px — "${plain.slice(0, 60)}${
          plain.length > 60 ? "…" : ""
        }"`,
      );
    }
  });
</script>

{#if targetLang !== "en" && transText && !dual}
  {#each parsePobText(transText ?? "") as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
{:else if hasTrans}
  <div class="dual">
    {#each parsePobText(transText ?? "") as s}<span style:color={s.color ?? defaultColor ?? undefined}>{s.text}</span>{/each}
    <span class="dual-ru">{transText}</span>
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
