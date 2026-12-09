"""Optional LLM adapter for generating translations of missing strings."""

from __future__ import annotations

import json
import re
import subprocess
from dataclasses import dataclass, field
from pathlib import Path
from typing import Protocol, Optional

from .dictionary import COLOR_CODE_RE


class LLMAdapter(Protocol):
    """Interface for a translation model."""

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        """Return a translation or None if unavailable."""
        ...

    def translate_batch(
        self,
        entries: list[tuple[str, str]],
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> list[Optional[str]]:
        """Translate multiple (en, ru_current) strings."""
        return [
            self.translate(en, context, glossary, few_shots, target_lang)
            for en, _ in entries
        ]


def build_translation_prompt(
    english: str,
    context: str = "",
    glossary: Optional[dict[str, str]] = None,
    few_shots: Optional[list[tuple[str, str]]] = None,
    target_lang: str = "ru",
    target_lang_name: str = "Russian",
) -> str:
    """Build a PoE-aware translation prompt with glossary and few-shot examples.

    A (glossary): terminology from the existing dictionary is injected so the
    model reuses established translations (Life -> Здоровье, etc.).
    B (few-shot): concrete EN->RU examples are given so the model copies the
    style and terminology of approved translations.
    """
    lines: list[str] = [
        f"Translate the following Path of Exile item modifier text to {target_lang_name}.",
        "Preserve gaming terminology, colour codes (^xRRGGBB, ^N), and numeric ranges.",
        "Do not add explanations.",
        f"Translate from English to {target_lang_name}.",
    ]
    if context:
        lines.append(f"Context: {context}")

    if glossary:
        lines.append(
            "Glossary (use these exact translations for the listed English terms):"
        )
        for en, ru in sorted(glossary.items()):
            lines.append(f'  "{en}" -> "{ru}"')

    if few_shots:
        lines.append("Examples:")
        for en, ru in few_shots:
            lines.append(f'  English: "{en}"')
            lines.append(f'  {target_lang_name}: "{ru}"')

    lines.append(f'English: "{english}"')
    lines.append(f"{target_lang_name}:")
    return "\n".join(lines)


def extract_translation(response: str, target_lang: str = "ru") -> Optional[str]:
    """Extract translation from LLM response, handling various formats.

    Handles:
    - Direct translation: "Здоровье"
    - With label: "Russian: Здоровье" or "Russian: \"Здоровье\""
    - With quotes: "\"Здоровье\""
    - Multi-line: extracts first non-empty line after "Russian:"
    """
    if not response:
        return None

    # Split by lines and find the target language marker
    lines = response.strip().split("\n")

    # Look for target language marker
    target_label = f"{target_lang.capitalize()}:"
    found_target = False
    for line in lines:
        line = line.strip()
        if not line:
            continue
        if line.lower().startswith(target_label.lower()):
            # Extract text after the label
            value = line[len(target_label):].strip().strip('"')
            if value:
                return value
            found_target = True
            continue
        if found_target and line:
            # First non-empty line after target label
            value = line.strip().strip('"')
            if value:
                return value

    # Fallback: return first non-empty line that doesn't look like English
    for line in lines:
        line = line.strip().strip('"')
        if line and not line.startswith("English:") and not line.startswith("Russian:"):
            # Heuristic: if it contains Cyrillic or looks like translation
            if any(ord(c) > 127 for c in line):
                return line

    return None


class TranslationCache:
    """Persistent cache for LLM translations stored as JSON."""

    def __init__(self, cache_path: Path | str | None = None):
        self.cache_path = Path(cache_path) if cache_path else None
        self._cache: dict[str, str] = {}
        if self.cache_path and self.cache_path.is_file():
            try:
                self._cache = json.loads(self.cache_path.read_text(encoding="utf-8"))
            except (json.JSONDecodeError, OSError):
                self._cache = {}

    def get(self, english: str, context: str = "", target_lang: str = "ru") -> Optional[str]:
        key = f"{context}|||{target_lang}|||{english}"
        return self._cache.get(key)

    def set(self, english: str, ru: str, context: str = "", target_lang: str = "ru") -> None:
        key = f"{context}|||{target_lang}|||{english}"
        self._cache[key] = ru
        self._persist()

    def _persist(self) -> None:
        if self.cache_path:
            self.cache_path.parent.mkdir(parents=True, exist_ok=True)
            self.cache_path.write_text(
                json.dumps(self._cache, ensure_ascii=False, indent=2),
                encoding="utf-8",
            )

    def size(self) -> int:
        return len(self._cache)


class CachedAdapter:
    """Wrapper around any LLMAdapter that caches results to disk.

    The cache is bypassed when glossary or few_shots are supplied, because
    the same English string could translate differently depending on the
    provided terminology examples.
    """

    def __init__(self, adapter: LLMAdapter, cache: TranslationCache):
        self._adapter = adapter
        self._cache = cache

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        # Bypass cache when glossary/few_shots may change the output.
        if glossary or few_shots:
            return self._adapter.translate(
                english, context, glossary=glossary, few_shots=few_shots,
                target_lang=target_lang,
            )
        cached = self._cache.get(english, context, target_lang)
        if cached is not None:
            return cached
        ru = self._adapter.translate(
            english, context, glossary=glossary, few_shots=few_shots,
            target_lang=target_lang,
        )
        if ru:
            self._cache.set(english, ru, context, target_lang)
        return ru

    def translate_batch(
        self,
        entries: list[tuple[str, str]],
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> list[Optional[str]]:
        return [
            self.translate(en, context, glossary, few_shots, target_lang)
            for en, _ in entries
        ]


@dataclass
class DummyAdapter:
    """Fallback adapter: no LLM configured. Returns None for every string."""

    name: str = "dummy"

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        return None

    def translate_batch(
        self,
        entries: list[tuple[str, str]],
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> list[Optional[str]]:
        return [None for _ in entries]


@dataclass
class NLLBAdapter:
    """NLLB-200 model via ctranslate2 (local CPU/GPU inference)."""

    model_path: Path
    device: str = "cpu"
    compute_type: str = "int8"
    source_lang: str = "eng_Latn"
    target_lang: str = "rus_Cyrl"
    _model: Optional[object] = field(default=None, init=False, repr=False)
    _tokenizer: Optional[object] = field(default=None, init=False, repr=False)

    def _load(self):
        if self._model is not None:
            return
        try:
            import ctranslate2
            from transformers import AutoTokenizer

            self._tokenizer = AutoTokenizer.from_pretrained(str(self.model_path))
            self._model = ctranslate2.Translator(str(self.model_path), device=self.device)
        except ImportError as exc:
            raise RuntimeError(
                "ctranslate2 and transformers are required for NLLB adapter. "
                "Install: pip install ctranslate2 transformers"
            ) from exc

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        self._load()
        assert self._model is not None and self._tokenizer is not None
        # PoE terminology prefix for better context
        prefix = f"Path of Exile 2 mod translation: {english}"
        source = self._tokenizer.convert_ids_to_tokens(
            self._tokenizer.encode(prefix)
        )
        target_prefix = [self.target_lang]
        results = self._model.translate_batch([source + target_prefix])
        # Simplified: in real usage decode properly
        return None  # placeholder — full decode requires sentencepiece handling


@dataclass
class NIMAdapter:
    """NVIDIA NIM API adapter for translation."""

    base_url: str
    model: str = "nvidia/riva-translate-4b-instruct-v2"
    api_key: Optional[str] = None
    timeout: int = 30

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        import urllib.request
        import urllib.error

        prompt = build_translation_prompt(
            english, context=context, glossary=glossary,
            few_shots=few_shots, target_lang=target_lang,
            target_lang_name="Russian",
        )
        payload = json.dumps(
            {
                "model": self.model,
                "messages": [{"role": "user", "content": prompt}],
                "temperature": 0.2,
                "max_tokens": 256,
            }
        ).encode("utf-8")

        headers = {"Content-Type": "application/json"}
        if self.api_key:
            headers["Authorization"] = f"Bearer {self.api_key}"

        req = urllib.request.Request(
            f"{self.base_url.rstrip('/')}/chat/completions",
            data=payload,
            headers=headers,
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            return data["choices"][0]["message"]["content"].strip()
        except Exception:  # noqa: BLE001
            return None


@dataclass
class LocalLLMAdapter:
    """Local LLM via llama.cpp server or ctranslate2."""

    endpoint: str  # e.g. http://localhost:8080/completion
    model: str = "local"
    timeout: int = 60

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        import urllib.request
        import urllib.error

        prompt = build_translation_prompt(
            english, context=context, glossary=glossary, few_shots=few_shots,
            target_lang=target_lang, target_lang_name="Russian",
        )
        payload = json.dumps(
            {
                "prompt": prompt,
                "n_predict": 256,
                "temperature": 0.2,
                "stop": ["\n", "Английский:", "English:"],
            }
        ).encode("utf-8")

        req = urllib.request.Request(
            self.endpoint,
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            result = data.get("content", "").strip()
            return result or None
        except Exception:  # noqa: BLE001
            return None


@dataclass
class OllamaAdapter:
    """Local LLM via Ollama (http://localhost:11434).

    Uses the non-streaming ``/api/generate`` endpoint so each call returns a
    single completed translation in the ``response`` field.
    """

    endpoint: str = "http://localhost:11434"
    model: str = "llama3.1:8b"
    timeout: int = 60

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ) -> Optional[str]:
        import urllib.request
        import urllib.error

        prompt = build_translation_prompt(
            english, context=context, glossary=glossary, few_shots=few_shots,
            target_lang=target_lang, target_lang_name="Russian",
        )
        payload = json.dumps(
            {
                "model": self.model,
                "prompt": prompt,
                "stream": False,
                "temperature": 0.2,
            }
        ).encode("utf-8")

        req = urllib.request.Request(
            f"{self.endpoint.rstrip('/')}/api/generate",
            data=payload,
            headers={"Content-Type": "application/json"},
            method="POST",
        )
        try:
            with urllib.request.urlopen(req, timeout=self.timeout) as resp:
                data = json.loads(resp.read().decode("utf-8"))
            result = data.get("response", "").strip()
            return result or None
        except Exception:  # noqa: BLE001
            return None


def build_adapter(
    kind: str = "dummy",
    model_path: Optional[Path | str] = None,
    base_url: Optional[str] = None,
    api_key: Optional[str] = None,
    endpoint: Optional[str] = None,
    cache_path: Optional[Path | str] = None,
    **kwargs,
) -> LLMAdapter:
    """Build an LLM adapter.

    kind: "dummy" | "nllb" | "nim" | "local" | "llama_cpp" | "ollama"
    """
    if kind in ("dummy", "stub", "none"):
        adapter: LLMAdapter = DummyAdapter(name=kind)
    elif kind == "nllb":
        if model_path is None:
            raise ValueError("model_path required for NLLB adapter")
        adapter = NLLBAdapter(model_path=Path(model_path), **kwargs)
    elif kind == "nim":
        if base_url is None:
            raise ValueError("base_url required for NIM adapter")
        adapter = NIMAdapter(
            base_url=base_url,
            model=kwargs.get("model", "nvidia/riva-translate-4b-instruct-v2"),
            api_key=api_key,
        )
    elif kind in ("local", "llama_cpp"):
        if endpoint is None:
            raise ValueError("endpoint required for local LLM adapter")
        adapter = LocalLLMAdapter(endpoint=endpoint, timeout=kwargs.get("timeout", 60))
    elif kind == "ollama":
        adapter = OllamaAdapter(
            endpoint=endpoint or "http://localhost:11434",
            model=kwargs.get("model", "llama3.1:8b"),
            timeout=kwargs.get("timeout", 60),
        )
    else:
        raise ValueError(f"Unknown LLM adapter kind: {kind}")

    # Wrap with cache if cache_path is provided
    if cache_path:
        cache = TranslationCache(cache_path)
        adapter = CachedAdapter(adapter, cache)

    return adapter


def translate_candidate_entries(
    dictionary: MasterDictionary,
    adapter: LLMAdapter,
    context: str = "poe2 mod",
    patch_translations: Optional[dict[str, str]] = None,
    glossary: Optional[dict[str, str]] = None,
    few_shots: Optional[list[tuple[str, str]]] = None,
    target_lang: str = "ru",
) -> int:
    """Translate all entries with status='needs-translation' using the adapter.

    D (patch comparison): entries whose EN already exists in
    ``patch_translations`` are skipped — they already have a translation in
    the pob-redux .ts file.

    A (glossary) and B (few-shot): the provided glossary and few-shot examples
    are forwarded to the adapter so it reuses established terminology.

    Returns the number of entries successfully translated.
    """
    translated = 0
    for entry in dictionary.entries:
        if entry.status != "needs-translation":
            continue
        # D: skip if this English string already has a translation in the patch.
        if patch_translations and entry.en in patch_translations:
            continue
        ru = adapter.translate(
            entry.en,
            context=context,
            glossary=glossary,
            few_shots=few_shots,
            target_lang=target_lang,
        )
        if ru:
            entry.ru = ru
            entry.status = "needs-review"  # LLM output needs human review
            entry.color_codes = bool(
                entry.color_codes or COLOR_CODE_RE.search(ru)
            )
            translated += 1
    return translated