"""Тесты для ui/main_window.py: создание главного окна и меню."""

from __future__ import annotations

from pathlib import Path

import pytest

from translation_app.ui.main_window import MainWindow


def test_main_window_creates_with_entries(qapp):
    window = MainWindow(data_dir="data")
    assert window.windowTitle() == "PoE: Словарь и патчер переводов"
    assert len(window.dictionary.entries) > 0
    assert window.tabs.count() == 5
    window.close()


def test_main_window_tabs(qapp):
    window = MainWindow(data_dir="data")
    tab_names = [window.tabs.tabText(i) for i in range(window.tabs.count())]
    assert tab_names == ["Словари", "Парсинг", "Проверка", "Экспорт", "Глоссарий"]
    window.close()


def test_main_window_pob_redux_version_label(qapp):
    """When pob-redux lib is set, version label shows the package.json version."""
    window = MainWindow(data_dir="data")
    # Explicitly set the pob-redux lib path (auto-detect may not find it in CI)
    lib = Path("F:/Development/Dev/pob-redux/src/lib")
    if lib.is_dir():
        window._update_pob_redux_version_label()
        label_text = window.pob_redux_version_label.text()
        assert "pob-redux:" in label_text
        # Read actual version from package.json
        import json
        expected_version = json.loads(Path("F:/Development/Dev/pob-redux/package.json").read_text(encoding="utf-8"))["version"]
        assert expected_version in label_text
        assert window.dictionary.pob_redux_version == expected_version
    window.close()
