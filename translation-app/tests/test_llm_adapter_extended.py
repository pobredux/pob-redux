"""Расширенные тесты для core/llm_adapter.py."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Optional
from unittest.mock import MagicMock, patch

import pytest

from translation_app.core.dictionary import MasterDictionary
from translation_app.core.llm_adapter import (
    CachedAdapter,
    DummyAdapter,
    LocalLLMAdapter,
    NIMAdapter,
    NLLBAdapter,
    OllamaAdapter,
    TranslationCache,
    build_adapter,
    build_translation_prompt,
    translate_candidate_entries,
)


class FakeAdapter:
    def __init__(self, translations: dict[str, str]):
        self.translations = translations
        self.call_count = 0
        self.last_glossary: Optional[dict[str, str]] = None
        self.last_few_shots: Optional[list[tuple[str, str]]] = None

    def translate(
        self,
        english: str,
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ):
        self.call_count += 1
        self.last_glossary = glossary
        self.last_few_shots = few_shots
        return self.translations.get(english, f"Перевод: {english}")

    def translate_batch(
        self,
        entries: list[tuple[str, str]],
        context: str = "",
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ):
        return [
            self.translate(en, context, glossary, few_shots, target_lang)
            for en, _ in entries
        ]


# ------------------------------------------------------------------ #
# TranslationCache
# ------------------------------------------------------------------ #
def test_translation_cache_get_set(tmp_path):
    cache_path = tmp_path / "cache.json"
    cache = TranslationCache(cache_path)
    cache.set("Hello", "Привет", context="mod")
    assert cache.get("Hello", context="mod") == "Привет"
    assert cache.get("Hello", context="tree") is None
    assert cache.size() == 1
    assert cache_path.is_file()


def test_translation_cache_persistence(tmp_path):
    cache_path = tmp_path / "cache.json"
    cache1 = TranslationCache(cache_path)
    cache1.set("Life", "Здоровье", context="tree")
    cache1.set("Mana", "Мана", context="tree")

    cache2 = TranslationCache(cache_path)
    assert cache2.get("Life", context="tree") == "Здоровье"
    assert cache2.get("Mana", context="tree") == "Мана"
    assert cache2.size() == 2


def test_translation_cache_empty(tmp_path):
    cache_path = tmp_path / "cache.json"
    cache = TranslationCache(cache_path)
    assert cache.get("Anything", context="mod") is None
    assert cache.size() == 0


# ------------------------------------------------------------------ #
# CachedAdapter
# ------------------------------------------------------------------ #
def test_cachedadapter_calls_adapter_once(tmp_path):
    cache_path = tmp_path / "cache.json"
    fake = FakeAdapter({"Life": "Здоровье"})
    cache = TranslationCache(cache_path)
    cached = CachedAdapter(fake, cache)

    # First call - should call adapter
    result1 = cached.translate("Life", context="tree")
    assert result1 == "Здоровье"
    assert fake.call_count == 1

    # Second call - should use cache, not call adapter
    result2 = cached.translate("Life", context="tree")
    assert result2 == "Здоровье"
    assert fake.call_count == 1  # still 1, not 2


def test_cachedadapter_bypasses_cache_with_glossary(tmp_path):
    cache_path = tmp_path / "cache.json"
    fake = FakeAdapter({"Life": "Здоровье"})
    cache = TranslationCache(cache_path)
    cached = CachedAdapter(fake, cache)

    # Without glossary - uses cache
    assert cached.translate("Life", context="tree") == "Здоровье"
    assert fake.call_count == 1

    # With glossary - bypasses cache, calls adapter again
    result = cached.translate("Life", context="tree", glossary={"Life": "Жизнь"})
    assert result == "Здоровье"  # fake ignores glossary
    assert fake.call_count == 2  # called again because glossary bypasses cache


# ------------------------------------------------------------------ #
# build_adapter with cache
# ------------------------------------------------------------------ #
def test_build_adapter_with_cache(tmp_path):
    cache_path = tmp_path / "cache.json"
    adapter = build_adapter("dummy", cache_path=cache_path)
    from translation_app.core.llm_adapter import CachedAdapter

    assert isinstance(adapter, CachedAdapter)


# ------------------------------------------------------------------ #
# build_translation_prompt
# ------------------------------------------------------------------ #
def test_build_translation_prompt_basic():
    prompt = build_translation_prompt("Increased Maximum Life", context="mod")
    assert "Increased Maximum Life" in prompt
    assert "Russian:" in prompt
    assert "English:" in prompt


def test_build_translation_prompt_with_glossary():
    prompt = build_translation_prompt(
        "Life",
        context="mod",
        glossary={"Life": "Здоровье", "Mana": "Мана"},
    )
    assert "Glossary" in prompt
    assert '"Life" -> "Здоровье"' in prompt
    assert '"Mana" -> "Мана"' in prompt


def test_build_translation_prompt_with_few_shots():
    prompt = build_translation_prompt(
        "Critical Strike",
        context="mod",
        few_shots=[("Life", "Здоровье"), ("Mana", "Мана")],
    )
    assert "Examples:" in prompt
    assert 'English: "Life"' in prompt
    assert 'Russian: "Здоровье"' in prompt
    assert 'English: "Critical Strike"' in prompt


# ------------------------------------------------------------------ #
# translate_candidate_entries with glossary/few_shots/patch_translations
# ------------------------------------------------------------------ #
def test_translate_candidate_entries():
    d = MasterDictionary()
    d.import_pairs(
        [("Life", ""), ("Mana", "")],
        category="tree",
        source="s",
        game="poe2",
        status="candidate",
    )
    d.import_pairs(
        [("Armour", "Броня")],
        category="mod",
        source="s",
        game="poe2",
        status="verified",
    )

    adapter = DummyAdapter()
    count = translate_candidate_entries(d, adapter)
    assert count == 0  # dummy returns None

    # Check that dummy doesn't change anything
    assert d.find("Life")[0].status == "candidate"
    assert d.find("Life")[0].ru == ""


def test_translate_candidate_entries_with_real_adapter():
    d = MasterDictionary()
    d.import_pairs(
        [("Life", "")],
        category="tree",
        source="s",
        game="poe2",
        status="needs-translation",
    )

    adapter = FakeAdapter({"Life": "Здоровье"})
    count = translate_candidate_entries(d, adapter)
    assert count == 1
    assert d.find("Life")[0].ru == "Здоровье"
    assert d.find("Life")[0].status == "needs-review"


def test_translate_candidate_entries_with_glossary_and_few_shots():
    d = MasterDictionary()
    d.import_pairs(
        [("Critical Strike", ""), ("Life", "")],
        category="mod",
        source="s",
        game="poe2",
        status="needs-translation",
    )

    adapter = FakeAdapter({})
    count = translate_candidate_entries(
        d,
        adapter,
        context="mod",
        glossary={"Life": "Здоровье", "Mana": "Мана"},
        few_shots=[("Life", "Здоровье"), ("Mana", "Мана")],
    )
    assert count == 2
    # FakeAdapter returns f"Перевод: {english}" regardless of glossary
    assert d.find("Critical Strike")[0].ru == "Перевод: Critical Strike"
    assert d.find("Critical Strike")[0].status == "needs-review"
    assert d.find("Life")[0].ru == "Перевод: Life"
    assert d.find("Life")[0].status == "needs-review"
    # Check glossary and few_shots were passed through
    assert adapter.last_glossary is not None
    assert "Life" in adapter.last_glossary
    assert adapter.last_glossary["Life"] == "Здоровье"
    assert adapter.last_few_shots is not None
    assert ("Life", "Здоровье") in adapter.last_few_shots


def test_translate_candidate_entries_skips_patch_translations():
    d = MasterDictionary()
    d.import_pairs(
        [("Life", "")],
        category="tree",
        source="s",
        game="poe2",
        status="needs-translation",
    )
    d.import_pairs(
        [("Mana", "Мана")],
        category="tree",
        source="s",
        game="poe2",
        status="verified",
    )

    adapter = FakeAdapter({"Life": "Здоровье", "Mana": "Мана"})
    count = translate_candidate_entries(
        d,
        adapter,
        patch_translations={"Mana": "Мана"},
    )
    # Life should be translated, Mana should be skipped (already in patch)
    assert count == 1
    assert d.find("Life")[0].ru == "Здоровье"
    assert d.find("Life")[0].status == "needs-review"
    assert d.find("Mana")[0].ru == "Мана"  # unchanged
    assert d.find("Mana")[0].status == "verified"  # unchanged


# ------------------------------------------------------------------ #
# Existing tests (unchanged)
# ------------------------------------------------------------------ #
def test_dummy_adapter_translate_batch():
    adapter = DummyAdapter()
    results = adapter.translate_batch([("A", ""), ("B", "")])
    assert results == [None, None]


# ------------------------------------------------------------------ #
# Ollama adapter
# ------------------------------------------------------------------ #
def test_build_adapter_ollama_defaults():
    adapter = build_adapter("ollama")
    assert isinstance(adapter, OllamaAdapter)
    assert adapter.endpoint == "http://localhost:11434"
    assert adapter.model == "llama3.1:8b"
    assert adapter.timeout == 60


def test_build_adapter_ollama_kwargs():
    adapter = build_adapter(
        "ollama",
        endpoint="http://custom:9999",
        model="mistral:7b",
        timeout=120,
    )
    assert isinstance(adapter, OllamaAdapter)
    assert adapter.endpoint == "http://custom:9999"
    assert adapter.model == "mistral:7b"
    assert adapter.timeout == 120


def test_build_adapter_ollama_unknown_kind_raises():
    with pytest.raises(ValueError, match="Unknown LLM adapter kind"):
        build_adapter("nonexistent")


@patch("urllib.request.urlopen")
def test_ollama_translate_success(mock_urlopen):
    mock_resp = MagicMock()
    mock_resp.read.return_value = '{"response":"Здоровье","done":true}'.encode("utf-8")
    mock_resp.__enter__.return_value = mock_resp
    mock_resp.__exit__.return_value = False
    mock_urlopen.return_value = mock_resp

    adapter = OllamaAdapter(endpoint="http://localhost:11434", model="llama3.1:8b")
    result = adapter.translate("Life", context="tree")
    assert result == "Здоровье"

    # Verify the request was made to /api/generate with stream=False
    called_req = mock_urlopen.call_args[0][0]
    assert called_req.full_url == "http://localhost:11434/api/generate"
    assert called_req.method == "POST"
    body = json.loads(called_req.data.decode("utf-8"))
    assert body["model"] == "llama3.1:8b"
    assert body["stream"] is False
    assert "Life" in body["prompt"]


@patch("urllib.request.urlopen")
def test_ollama_translate_connection_error_returns_none(mock_urlopen):
    mock_urlopen.side_effect = OSError("connection refused")

    adapter = OllamaAdapter(endpoint="http://localhost:11434", model="llama3.1:8b")
    result = adapter.translate("Life")
    assert result is None


@patch("urllib.request.urlopen")
def test_ollama_translate_empty_response_returns_none(mock_urlopen):
    mock_resp = MagicMock()
    mock_resp.read.return_value = b'{"response":"","done":true}'
    mock_resp.__enter__.return_value = mock_resp
    mock_resp.__exit__.return_value = False
    mock_urlopen.return_value = mock_resp

    adapter = OllamaAdapter(endpoint="http://localhost:11434", model="llama3.1:8b")
    result = adapter.translate("Life")
    assert result is None