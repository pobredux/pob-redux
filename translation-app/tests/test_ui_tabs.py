"""Базовые тесты для ui-вкладок: создание виджетов без падений."""

from __future__ import annotations

from translation_app.core.dictionary import MasterDictionary
from translation_app.ui.compare_tab import CompareTab
from translation_app.ui.dictionary_tab import DictionaryTab
from translation_app.ui.export_tab import ExportTab
from translation_app.ui.glossary_tab import GlossaryTab
from translation_app.ui.parser_tab import ParserTab


def test_dictionary_tab_creation(qapp):
    d = MasterDictionary()
    tab = DictionaryTab(d)
    assert tab.table.rowCount() == 0
    assert tab.dictionary is d
    tab.close()


def test_parser_tab_creation(qapp):
    d = MasterDictionary()
    from translation_app.ui.main_window import MainWindow

    mw = MainWindow(data_dir="data")
    tab = ParserTab(d, mw)
    assert tab.dictionary is d
    assert tab.source_combo.count() >= 3
    mw.close()


def test_compare_tab_creation(qapp):
    d = MasterDictionary()
    from translation_app.ui.main_window import MainWindow

    mw = MainWindow(data_dir="data")
    tab = CompareTab(d, mw)
    assert tab.table.rowCount() == 0
    mw.close()


def test_export_tab_creation(qapp):
    d = MasterDictionary()
    from translation_app.ui.main_window import MainWindow

    mw = MainWindow(data_dir="data")
    tab = ExportTab(d, mw)
    assert tab.chk_mod.isChecked()
    assert tab.chk_tree.isChecked()
    mw.close()


def test_glossary_tab_creation(qapp):
    d = MasterDictionary()
    from translation_app.ui.main_window import MainWindow

    mw = MainWindow(data_dir="data")
    tab = GlossaryTab(d, mw)
    assert tab.table.rowCount() == 0
    assert tab.dictionary is d
    tab.close()
    mw.close()
