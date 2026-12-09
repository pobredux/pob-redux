"""Расширенные юнит-тесты для ui-вкладок: фильтрация, редактирование, добавление/удаление, снимки, глоссарий."""

from __future__ import annotations

from pathlib import Path

import pytest
from PySide6.QtCore import Qt
from PySide6.QtWidgets import QMessageBox, QTableWidgetItem

from translation_app.core.dictionary import (
    DictionaryEntry,
    MasterDictionary,
)
from translation_app.ui.compare_tab import CompareTab
from translation_app.ui.dictionary_tab import DictionaryTab
from translation_app.ui.export_tab import ExportTab
from translation_app.ui.glossary_tab import GlossaryTab
from translation_app.ui.parser_tab import ParserTab


# ------------------------------------------------------------------ #
# Фикстуры
# ------------------------------------------------------------------ #

@pytest.fixture(autouse=True)
def _mock_qmessagebox(monkeypatch):
    """Отключаем модальные диалоги QMessageBox в тестах."""
    monkeypatch.setattr(QMessageBox, "information", lambda *a, **k: None)
    monkeypatch.setattr(QMessageBox, "critical", lambda *a, **k: None)
    monkeypatch.setattr(QMessageBox, "warning", lambda *a, **k: None)
    monkeypatch.setattr(
        QMessageBox, "question", lambda *a, **k: QMessageBox.StandardButton.Yes
    )


@pytest.fixture
def sample_dict(tmp_path):
    """Словарь с несколькими записями, сохраняемый во временный файл."""
    data_path = tmp_path / "master_dictionary.json"
    d = MasterDictionary(data_path=data_path)
    d.import_pairs(
        [("Life", "Здоровье"), ("Mana", "Мана"), ("Armour", "Броня")],
        category="mod",
        source="test.ts",
        game="poe2",
        status="verified",
    )
    d.import_pairs(
        [("Critical Strike", ""), ("Life Leech", "")],
        category="mod",
        source="test.ts",
        game="poe2",
        status="needs-translation",
    )
    return d


# ------------------------------------------------------------------ #
# DictionaryTab
# ------------------------------------------------------------------ #

def test_dictionary_tab_populated(qapp, sample_dict):
    """После создания и refresh таблица показывает все записи словаря."""
    tab = DictionaryTab(sample_dict)
    assert tab.table.rowCount() == len(sample_dict.entries)
    assert tab.table.item(0, 0).text() in {"Life", "Mana", "Armour"}
    tab.close()


def test_dictionary_tab_search_filter(qapp, sample_dict):
    """Поиск по EN фильтрует строки таблицы."""
    tab = DictionaryTab(sample_dict)
    tab.search_edit.setText("Life")
    tab._apply_filter()
    shown = [tab.table.item(r, 0).text() for r in range(tab.table.rowCount())]
    assert "Life" in shown
    assert "Mana" not in shown
    assert tab.table.rowCount() <= len(sample_dict.entries)
    tab.close()


def test_dictionary_tab_category_filter(qapp, sample_dict):
    """Фильтр по категории оставляет только подходящие строки."""
    tab = DictionaryTab(sample_dict)
    tab.cat_filter.setText("mod")
    tab._apply_filter()
    for r in range(tab.table.rowCount()):
        assert tab.table.item(r, 2).text() == "mod"
    tab.close()


def test_dictionary_tab_add_entry(qapp, sample_dict):
    """Кнопка «Добавить запись» увеличивает таблицу и список словаря."""
    tab = DictionaryTab(sample_dict)
    before_rows = tab.table.rowCount()
    before_entries = len(sample_dict.entries)
    tab._add_entry()
    assert tab.table.rowCount() == before_rows + 1
    assert len(sample_dict.entries) == before_entries + 1
    # Новая запись — пустая EN, категория mod, статус candidate
    last = sample_dict.entries[-1]
    assert last.en == ""
    assert last.category == "mod"
    assert last.status == "candidate"
    tab.close()


def test_dictionary_tab_delete_selected(qapp, sample_dict):
    """Кнопка «Удалить выбранные» удаляет запись из таблицы и словаря."""
    tab = DictionaryTab(sample_dict)
    before = len(sample_dict.entries)
    tab.table.selectRow(0)
    tab._delete_selected()
    assert len(sample_dict.entries) == before - 1
    assert tab.table.rowCount() == before - 1
    tab.close()


def test_dictionary_tab_cell_edit_en(qapp, sample_dict):
    """Редактирование ячейки EN обновляет соответствующую запись словаря."""
    tab = DictionaryTab(sample_dict)
    # Первая запись — Life
    item = tab.table.item(0, 0)
    assert item is not None
    item.setText("Maximum Life")
    # Сигнал cellChanged должен обновить запись
    assert sample_dict.entries[0].en == "Maximum Life"
    tab.close()


def test_dictionary_tab_cell_edit_ru(qapp, sample_dict):
    """Редактирование ячейки RU обновляет соответствующую запись словаря."""
    tab = DictionaryTab(sample_dict)
    item = tab.table.item(0, 1)
    assert item is not None
    item.setText("Жизнь")
    assert sample_dict.entries[0].ru == "Жизнь"
    tab.close()


def test_dictionary_tab_snapshot_and_rollback(qapp, sample_dict):
    """Снимок создаётся, откат восстанавливает состояние словаря."""
    tab = DictionaryTab(sample_dict)
    before_count = len(sample_dict.entries)

    # Добавим запись, сделаем снимок, ещё изменим, затем откатимся
    tab._add_entry()
    after_add = len(sample_dict.entries)
    assert after_add == before_count + 1

    snap_path = tab.dictionary.snapshot()
    assert Path(snap_path).exists()

    tab._add_entry()
    assert len(sample_dict.entries) == after_add + 1

    # Откат к последнему снимку
    tab._rollback()
    assert len(sample_dict.entries) == after_add
    tab.close()


def test_dictionary_tab_set_game_filter(qapp, sample_dict):
    """set_game_filter сохраняет фильтр игры."""
    tab = DictionaryTab(sample_dict)
    tab.set_game_filter("poe1")
    assert tab.game_filter == "poe1"
    tab.close()


# ------------------------------------------------------------------ #
# CompareTab
# ------------------------------------------------------------------ #

def test_compare_tab_creation(qapp, sample_dict):
    tab = CompareTab(sample_dict)
    assert tab.dictionary is sample_dict
    assert tab.table.rowCount() == 0
    assert tab.last_report is None
    tab.close()


def test_compare_tab_set_lib_dir(qapp, sample_dict, tmp_path):
    tab = CompareTab(sample_dict)
    tab.set_lib_dir(tmp_path)
    assert tab.lib_dir == tmp_path
    assert tab.lib_edit.text() == str(tmp_path)
    tab.close()


def test_compare_tab_set_game_filter(qapp, sample_dict):
    tab = CompareTab(sample_dict)
    tab.set_game_filter("poe1")
    assert tab.game_filter == "poe1"
    tab.close()


def test_compare_tab_add_missing(qapp, sample_dict, tmp_path):
    """Добавление выделенных fehlenden записей пополняет словарь."""
    tab = CompareTab(sample_dict)
    tab.set_lib_dir(tmp_path)

    before = len(sample_dict.entries)

    # Имитируем отчёт со списком отсутствующих записей
    missing = [
        DictionaryEntry(
            en="New Mod",
            ru="Новый мод",
            category="mod",
            source="game",
            game="poe2",
            status="needs-translation",
        ),
        DictionaryEntry(
            en="Another Mod",
            ru="",
            category="tree",
            source="game",
            game="poe2",
            status="needs-translation",
        ),
    ]
    tab.last_report = type(
        "R", (), {"game_total": 10, "needs_translation_entries": missing, "missing_entries": []}
    )()
    tab._missing_rows = list(missing)

    # Выделим обе строки и добавим
    tab.table.setRowCount(2)
    for r, e in enumerate(missing):
        tab.table.setItem(r, 0, QTableWidgetItem(e.en))
        tab.table.setItem(r, 1, QTableWidgetItem(e.ru))
    from PySide6.QtCore import QItemSelectionModel
    sm = tab.table.selectionModel()
    sm.select(tab.table.model().index(0, 0), QItemSelectionModel.Select)
    sm.select(tab.table.model().index(1, 0), QItemSelectionModel.Select)
    tab._add_missing()

    assert len(sample_dict.entries) == before + 2
    tab.close()


# ------------------------------------------------------------------ #
# ExportTab
# ------------------------------------------------------------------ #

def test_export_tab_creation_checkboxes(qapp, sample_dict):
    tab = ExportTab(sample_dict)
    assert tab.chk_mod.isChecked()
    assert tab.chk_tree.isChecked()
    tab.close()


def test_export_tab_set_game_filter_updates_labels(qapp, sample_dict):
    tab = ExportTab(sample_dict)
    tab.set_game_filter("poe1")
    assert "poe1" in tab.chk_mod.text()
    assert "poe1" in tab.chk_tree.text()
    tab.set_game_filter("poe2")
    assert "poe2" in tab.chk_mod.text()
    assert "poe2" in tab.chk_tree.text()
    tab.close()


# ------------------------------------------------------------------ #
# GlossaryTab
# ------------------------------------------------------------------ #

def test_glossary_tab_creation(qapp, sample_dict):
    tab = GlossaryTab(sample_dict)
    assert tab.dictionary is sample_dict
    assert tab.table.rowCount() == 0
    assert tab.glossary == {}
    tab.close()


def test_glossary_tab_generate_fills_table(qapp, sample_dict):
    """Генерация глоссария заполняет таблицу терминами из словаря."""
    tab = GlossaryTab(sample_dict)
    tab._generate()
    assert len(tab.glossary) > 0
    assert tab.table.rowCount() == len(tab.glossary)
    # Проверяем, что термин Life -> Здоровье присутствует
    found = False
    for r in range(tab.table.rowCount()):
        if tab.table.item(r, 0).text() == "Life":
            assert tab.table.item(r, 1).text() == "Здоровье"
            found = True
    assert found
    tab.close()


def test_glossary_tab_cell_change_updates_dict(qapp, sample_dict):
    """Редактирование ячейки глоссария обновляет внутренний словарь."""
    tab = GlossaryTab(sample_dict)
    tab._generate()
    # Найдём строку с Life
    row = None
    for r in range(tab.table.rowCount()):
        if tab.table.item(r, 0).text() == "Life":
            row = r
            break
    assert row is not None
    ru_item = tab.table.item(row, 1)
    ru_item.setText("Жизнь (изменено)")
    assert tab.glossary["Life"] == "Жизнь (изменено)"
    tab.close()


def test_glossary_tab_search_filter_hides_rows(qapp, sample_dict):
    """Поиск в глоссарии скрывает несовпадающие строки."""
    tab = GlossaryTab(sample_dict)
    tab._generate()
    tab.search_edit.setText("Life")
    tab._apply_filter()
    visible = 0
    for r in range(tab.table.rowCount()):
        if not tab.table.isRowHidden(r):
            visible += 1
    assert visible >= 1  # хотя бы одна строка с Life видна
    tab.close()


def test_glossary_tab_set_glossary_path(qapp, sample_dict, tmp_path):
    tab = GlossaryTab(sample_dict)
    p = tmp_path / "glossary.json"
    tab.set_glossary_path(p)
    assert tab.glossary_path == p
    tab.close()


# ------------------------------------------------------------------ #
# ParserTab
# ------------------------------------------------------------------ #

def test_parser_tab_source_combo_count(qapp, sample_dict):
    tab = ParserTab(sample_dict)
    assert tab.source_combo.count() >= 3
    tab.close()


def test_parser_tab_set_game_filter(qapp, sample_dict):
    tab = ParserTab(sample_dict)
    tab.set_game_filter("poe1")
    assert tab.game_filter == "poe1"
    tab.close()
