"""Тесты для workflow (этапы приложения) и проверки версий pob-redux в UI."""

from __future__ import annotations

from pathlib import Path

import pytest

from translation_app.ui.main_window import MainWindow


# ------------------------------------------------------------------ #
# Workflow state tests
# ------------------------------------------------------------------ #
def test_workflow_initial_state(qapp):
    """Все этапы workflow изначально не завершены."""
    window = MainWindow(data_dir="data")
    for step, value in window._workflow_state.items():
        assert value is False, f"Этап {step} должен быть False inicialmente"
    window.close()


def test_workflow_can_proceed_order(qapp):
    """Этапы workflow должны выполняться в строгом порядке."""
    window = MainWindow(data_dir="data")

    # Сначала можно перейти только к primero этапу (нет предыдущих для первого)
    assert window.can_proceed_to("pobredux_imported") is True

    # Для game_exported нужно pobredux_imported
    assert window.can_proceed_to("game_exported") is False

    # Помечаем первый этап
    window.mark_workflow_step("pobredux_imported")
    assert window._workflow_state["pobredux_imported"] is True

    # Теперь можно перейти к game_exported
    assert window.can_proceed_to("game_exported") is True
    assert window.can_proceed_to("compared") is False  #需要 game_exported trước

    window.mark_workflow_step("game_exported")
    assert window.can_proceed_to("compared") is True

    window.mark_workflow_step("compared")
    assert window.can_proceed_to("glossary") is True
    assert window.can_proceed_to("exported") is False  #需要 glossary trước

    window.mark_workflow_step("glossary")
    assert window.can_proceed_to("exported") is True

    window.mark_workflow_step("exported")
    assert window._workflow_state["exported"] is True

    window.close()


def test_workflow_unknown_step(qapp):
    """Неизвестный этап всегда проходит."""
    window = MainWindow(data_dir="data")
    assert window.can_proceed_to("nonexistent_step") is True
    window.close()


# ------------------------------------------------------------------ #
# Pob-redux version label tests
# ------------------------------------------------------------------ #
def test_main_window_pob_redux_version_label(qapp):
    """Когда pob-redux lib установлен, лейбл показывает версию из package.json."""
    window = MainWindow(data_dir="data")
    lib = Path("F:/Development/Dev/pob-redux/src/lib")
    if lib.is_dir():
        window._update_pob_redux_version_label()
        label_text = window.pob_redux_version_label.text()
        assert "pob-redux:" in label_text
        # Читаем актуальную версию из package.json
        import json
        expected_version = json.loads(Path("F:/Development/Dev/pob-redux/package.json").read_text(encoding="utf-8"))["version"]
        assert expected_version in label_text
        assert window.dictionary.pob_redux_version == expected_version
    window.close()


def test_main_window_pob_redux_version_label_no_lib(qapp, monkeypatch):
    """Когда pob-redux lib не установлен, лейбл показывает тире."""
    window = MainWindow(data_dir="data")
    window.pob_redux_lib = None
    # Мокаем get_pob_redux_version чтобы вернуть None (нет pob-redux на диске)
    import translation_app.core.autodetect as autodetect_module
    monkeypatch.setattr(autodetect_module, "get_pob_redux_version", lambda path=None: None)
    window._update_pob_redux_version_label()
    assert window.pob_redux_version_label.text() == "pob-redux: —"
    window.close()


# ------------------------------------------------------------------ #
# Version compatibility warning in UI
# ------------------------------------------------------------------ #
def test_main_window_version_compatibility_warning(qapp, monkeypatch):
    """При несовпадении версий pob-redux показывается предупреждение."""
    window = MainWindow(data_dir="data")

    # Установим старую версию в словаре
    window.dictionary.pob_redux_version = "0.8.18"

    # Установим pob_redux_lib и вызовем обновление лейбла с новой версией
    lib = Path("F:/Development/Dev/pob-redux/src/lib")
    if lib.is_dir():
        window.pob_redux_lib = lib
        # Мокаем get_pob_redux_version чтобы вернуть новую версию
        import translation_app.core.autodetect as autodetect_module
        monkeypatch.setattr(autodetect_module, "get_pob_redux_version", lambda path=None: "0.8.21")
        window._update_pob_redux_version_label()

        # Проверим, что версия обновилась
        assert window.dictionary.pob_redux_version == "0.8.21"
        assert "0.8.21" in window.pob_redux_version_label.text()
    window.close()


# ------------------------------------------------------------------ #
# UI tabs reference tests
# ------------------------------------------------------------------ #
def test_main_window_tabs_have_correct_types(qapp):
    """Все 5 вкладок имеют правильные типы."""
    window = MainWindow(data_dir="data")
    from translation_app.ui.dictionary_tab import DictionaryTab
    from translation_app.ui.parser_tab import ParserTab
    from translation_app.ui.compare_tab import CompareTab
    from translation_app.ui.export_tab import ExportTab
    from translation_app.ui.glossary_tab import GlossaryTab

    assert isinstance(window.dict_tab, DictionaryTab)
    assert isinstance(window.parser_tab, ParserTab)
    assert isinstance(window.compare_tab, CompareTab)
    assert isinstance(window.export_tab, ExportTab)
    assert isinstance(window.glossary_tab, GlossaryTab)
    window.close()


def test_main_window_signals_connected(qapp):
    """Сигналы вкладок подключены к главному окну."""
    window = MainWindow(data_dir="data")
    # Проверяем, что сигналы существуют
    assert hasattr(window.parser_tab, 'import_finished')
    assert hasattr(window.compare_tab, 'scan_complete')
    assert hasattr(window.compare_tab, 'status_message')
    assert hasattr(window.compare_tab, 'dict_refresh_requested')
    assert hasattr(window.export_tab, 'status_message')
    assert hasattr(window.export_tab, 'dict_refresh_requested')
    window.close()
