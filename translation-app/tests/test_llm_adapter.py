"""Тесты для core/llm_adapter.py: опциональный адаптер LLM."""

from __future__ import annotations

from translation_app.core.llm_adapter import DummyAdapter, build_adapter


def test_dummy_adapter_returns_none():
    adapter = DummyAdapter()
    assert adapter.translate("anything") is None
    assert adapter.translate("Life", context="mod") is None


def test_build_adapter_dummy():
    adapter = build_adapter("dummy")
    assert isinstance(adapter, DummyAdapter)
    assert adapter.translate("test") is None


def test_build_adapter_stub_is_dummy():
    adapter = build_adapter("stub")
    assert isinstance(adapter, DummyAdapter)


def test_build_adapter_unknown_raises():
    import pytest

    with pytest.raises(ValueError, match="Unknown LLM adapter kind"):
        build_adapter("nonexistent")
