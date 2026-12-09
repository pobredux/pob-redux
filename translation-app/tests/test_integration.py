"""Интеграционные тесты: полный цикл импорт -> сравнение -> экспорт."""

from __future__ import annotations

import json
import shutil
import tempfile
from pathlib import Path

import pytest

from translation_app.core.comparator import compare
from translation_app.core.dictionary import MasterDictionary
from translation_app.core.exporter import export_all, export_json
from translation_app.core.parser import import_from_pobredux_ts, parse_ts_file

FIXTURES = Path(__file__).parent / "fixtures"


def _lib_dir_with_fixtures() -> Path:
    tmp = Path(tempfile.mkdtemp())
    shutil.copy(FIXTURES / "mini_translations.ts", tmp / "poe2-mod-translations.ts")
    shutil.copy(FIXTURES / "mini_translations.ts", tmp / "poe2-tree-translations.ts")
    return tmp


def test_full_cycle_import_compare_export(tmp_path):
    # 1. Импортируем из фикстурных .ts (аналог pob-redux src/lib)
    lib_dir = _lib_dir_with_fixtures()
    d = MasterDictionary()
    result = import_from_pobredux_ts(lib_dir, d)
    assert result["mod"] == (3, 0)
    assert result["tree"] == (2, 0)
    assert len(d.entries) == 5

    # 2. Сравниваем с тем же набором .ts — всё совпадает, пропусков нет
    report = compare(d, lib_dir)
    assert report.dictionary_total == 5
    assert report.patch_total == 5
    assert len(report.missing_in_patch) == 0
    assert len(report.mismatched) == 0

    # 3. Экспортируем в temp папку
    summary = export_all(d, tmp_path, data_dir=tmp_path)
    assert summary["json"] is not None
    assert "mod" in summary["ts"]
    assert "tree" in summary["ts"]

    # 4. Экспортированные .ts парсятся обратно и дают те же данные
    re_mod = parse_ts_file(Path(summary["ts"]["mod"]), "mod", "POE2_MOD_EXACT")
    assert len(re_mod) == 3
    re_tree = parse_ts_file(Path(summary["ts"]["tree"]), "tree", "POE2_TREE_NODE_TRANSLATIONS")
    assert len(re_tree) == 2

    # 5. master_dictionary.json валиден
    payload = json.loads(Path(summary["json"]).read_text(encoding="utf-8"))
    assert len(payload["entries"]) == 5


def test_missing_in_patch_then_export(tmp_path):
    # Словарь содержит строку, которой нет в фикстурах -> компаратор находит пропуск
    lib_dir = _lib_dir_with_fixtures()
    d = MasterDictionary()
    import_from_pobredux_ts(lib_dir, d)
    d.import_pairs(
        [("New Mod From Game", "Новый мод из игры")],
        category="mod",
        source="ModTranslationsRU.lua",
        game="poe2",
        status="candidate",
    )

    report = compare(d, lib_dir)
    assert len(report.missing_in_patch) == 1
    assert report.missing_in_patch[0].en == "New Mod From Game"

    # Экспорт включает новую строку
    summary = export_all(d, tmp_path, data_dir=tmp_path)
    re_mod = parse_ts_file(Path(summary["ts"]["mod"]), "mod", "POE2_MOD_EXACT")
    by_en = {e.en: e for e in re_mod}
    assert "New Mod From Game" in by_en
    assert by_en["New Mod From Game"].ru == "Новый мод из игры"


def test_roundtrip_lua_mod_import(tmp_path):
    # Импорт Lua -> сравнение с экспортом в .ts -> обратный парсинг
    from translation_app.core.parser import parse_mod_translations_lua
    entries = parse_mod_translations_lua(FIXTURES / "mini_mod.lua")
    d = MasterDictionary()
    for e in entries:
        d.entries.append(e)

    summary = export_all(d, tmp_path, data_dir=tmp_path)
    re_mod = parse_ts_file(Path(summary["ts"]["mod"]), "mod", "POE2_MOD_EXACT")
    assert len(re_mod) == 4
    by_en = {e.en: e for e in re_mod}
    assert "^xFFFFFFColored Mod^N" in by_en
    assert by_en["^xFFFFFFColored Mod^N"].ru == "^xFFFFFFЦветной мод^N"
