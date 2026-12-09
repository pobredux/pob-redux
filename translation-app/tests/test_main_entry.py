"""Тесты для translation_app/main.py: точка входа."""

from __future__ import annotations

import translation_app.main


def test_main_entry_imports():
    """Проверяет, что точка входа импортируется и имеет main."""
    assert callable(translation_app.main.main)
    assert translation_app.main.__name__ == "translation_app.main"
