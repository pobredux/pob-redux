"""Тесты для core/parser.py: парсеры Lua и TypeScript."""

from __future__ import annotations

import shutil
import tempfile
from pathlib import Path

import pytest

from translation_app.core.dictionary import MasterDictionary
from translation_app.core.parser import (
    import_from_pobredux_ts,
    parse_lua_kv_pairs,
    parse_mod_translations_lua,
    parse_tree_nodes_lua,
    parse_ts_file,
    parse_ts_kv_pairs,
)

FIXTURES = Path(__file__).parent / "fixtures"


def _lib_dir_with_fixtures() -> Path:
    """Копирует фикстуры во временную папку с именами, как в pob-redux src/lib."""
    tmp = Path(tempfile.mkdtemp())
    shutil.copy(FIXTURES / "mini_translations.ts", tmp / "poe2-mod-translations.ts")
    shutil.copy(FIXTURES / "mini_translations.ts", tmp / "poe2-tree-translations.ts")
    return tmp


# ------------------------------------------------------------------ #
# parse_lua_kv_pairs / parse_ts_kv_pairs (low level)
# ------------------------------------------------------------------ #
def test_parse_lua_kv_pairs_basic():
    body = '''
    ["Key One"] = "Value One",
    ["Key Two"] = "Value \\"Two\\"",
    '''
    pairs = parse_lua_kv_pairs(body)
    assert pairs == [("Key One", "Value One"), ('Key Two', 'Value "Two"')]


def test_parse_ts_kv_pairs_basic():
    body = '''
    "Key One": "Value One",
    "Key Two": "Value with \\"quotes\\" inside",
    '''
    pairs = parse_ts_kv_pairs(body)
    # parse_ts_kv_pairs заменяет \\" на "
    assert pairs == [
        ("Key One", "Value One"),
        ('Key Two', 'Value with "quotes" inside'),
    ]


# ------------------------------------------------------------------ #
# parse_mod_translations_lua
# ------------------------------------------------------------------ #
def test_parse_mod_translations_lua():
    path = FIXTURES / "mini_mod.lua"
    entries = parse_mod_translations_lua(path)
    assert len(entries) == 4
    by_en = {e.en: e for e in entries}
    assert by_en["Increased Maximum Life"].ru == "Увеличение максимума здоровья"
    assert by_en["Added Fire Damage"].ru == "Добавлен урон от огня"
    assert by_en["^xFFFFFFColored Mod^N"].ru == "^xFFFFFFЦветной мод^N"
    assert by_en["Plain Mod"].ru == "Простой мод"
    # all category mod, game poe2, status verified
    for e in entries:
        assert e.category == "mod"
        assert e.game == "poe2"
        assert e.status == "verified"
        assert e.source == "ModTranslationsRU.lua"
    # color codes flag
    assert by_en["^xFFFFFFColored Mod^N"].color_codes is True
    assert by_en["Plain Mod"].color_codes is False


# ------------------------------------------------------------------ #
# parse_tree_nodes_lua
# ------------------------------------------------------------------ #
def test_parse_tree_nodes_lua_skips_untranslated():
    path = FIXTURES / "mini_tree.lua"
    entries = parse_tree_nodes_lua(path)
    # "Untranslated" == "Untranslated" should be skipped
    assert len(entries) == 2
    by_en = {e.en: e for e in entries}
    assert by_en["Life"].ru == "Здоровье"
    assert by_en["Mana"].ru == "Мана"
    assert "Untranslated" not in by_en
    for e in entries:
        assert e.category == "tree"
        assert e.game == "poe2"
        assert e.status == "verified"


# ------------------------------------------------------------------ #
# parse_ts_file
# ------------------------------------------------------------------ #
def test_parse_ts_file_mod():
    path = FIXTURES / "mini_translations.ts"
    entries = parse_ts_file(path, "mod", "POE2_MOD_EXACT")
    assert len(entries) == 3
    by_en = {e.en: e for e in entries}
    assert by_en["Increased Maximum Life"].ru == "Увеличение максимума здоровья"
    assert by_en["Added Fire Damage"].ru == "Добавлен урон от огня"
    assert by_en["Plain Mod"].ru == "Простой мод"
    for e in entries:
        assert e.category == "mod"
        assert e.source == "mini_translations.ts"


def test_parse_ts_file_tree():
    path = FIXTURES / "mini_translations.ts"
    entries = parse_ts_file(path, "tree", "POE2_TREE_NODE_TRANSLATIONS")
    assert len(entries) == 2
    by_en = {e.en: e for e in entries}
    assert by_en["Life"].ru == "Здоровье"
    assert by_en["Mana"].ru == "Мана"


def test_parse_ts_file_missing_const_raises():
    path = FIXTURES / "mini_translations.ts"
    with pytest.raises(ValueError, match="POE2_NONE"):
        parse_ts_file(path, "mod", "POE2_NONE")


# ------------------------------------------------------------------ #
# import_from_pobredux_ts
# ------------------------------------------------------------------ #
def test_import_from_pobredux_ts():
    lib_dir = _lib_dir_with_fixtures()
    d = MasterDictionary()
    result = import_from_pobredux_ts(lib_dir, d)
    assert "mod" in result and "tree" in result
    assert result["mod"] == (3, 0)
    assert result["tree"] == (2, 0)
    assert len(d.entries) == 5


def test_import_from_pobredux_ts_updates_on_second_run():
    lib_dir = _lib_dir_with_fixtures()
    d = MasterDictionary()
    import_from_pobredux_ts(lib_dir, d)
    result = import_from_pobredux_ts(lib_dir, d)
    # all updated, none added
    assert result["mod"] == (0, 3)
    assert result["tree"] == (0, 2)
    assert len(d.entries) == 5
