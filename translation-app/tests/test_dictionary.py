"""Тесты для core/dictionary.py: MasterDictionary и DictionaryEntry."""

from __future__ import annotations

import json
import tempfile
from pathlib import Path

import pytest

from translation_app.core.dictionary import (
    CATEGORIES,
    COLOR_CODE_RE,
    DictionaryEntry,
    GAMES,
    MasterDictionary,
    STATUSES,
)


# ------------------------------------------------------------------ #
# DictionaryEntry
# ------------------------------------------------------------------ #
def test_entry_defaults():
    e = DictionaryEntry(en="Life", ru="Здоровье")
    assert e.en == "Life"
    assert e.ru == "Здоровье"
    assert e.category == "mod"
    assert e.source == ""
    assert e.game == "poe2"
    assert e.status == "verified"
    assert e.color_codes is False


def test_entry_to_dict_and_from_dict_roundtrip():
    e = DictionaryEntry(
        en="Life",
        ru="Здоровье",
        category="tree",
        source="TreeNodesRU.lua",
        game="poe2",
        status="candidate",
        color_codes=True,
    )
    d = e.to_dict()
    assert d["en"] == "Life"
    assert d["category"] == "tree"
    assert d["color_codes"] is True
    e2 = DictionaryEntry.from_dict(d)
    assert e2 == e
    assert e2.to_dict() == d


def test_entry_hash_and_eq():
    e1 = DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2")
    e2 = DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2")
    e3 = DictionaryEntry(en="Life", ru="Другое", category="tree", game="poe2")
    assert e1 == e2
    assert hash(e1) == hash(e2)
    assert e1 != e3
    assert hash(e1) != hash(e3)


# ------------------------------------------------------------------ #
# MasterDictionary: load / save
# ------------------------------------------------------------------ #
def test_load_nonexistent_returns_zero():
    d = MasterDictionary(data_path=Path(tempfile.gettempdir()) / "does_not_exist.json")
    assert d.load() == 0
    assert len(d.entries) == 0


def test_save_and_load_roundtrip():
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "master_dictionary.json"
        d = MasterDictionary(data_path=path)
        d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2", status="verified"))
        d.add(DictionaryEntry(en="Mana", ru="Мана", category="tree", game="poe2"))
        d.save()
        assert path.is_file()

        d2 = MasterDictionary(data_path=path)
        assert d2.load() == 2
        assert len(d2.entries) == 2
        assert d2.entries[0].en == "Life"
        assert d2.entries[0].ru == "Здоровье"
        assert d2.version == "1.0"
        assert d2.game == "poe2"
        assert d2.updated is not None


def test_load_updates_metadata():
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "master_dictionary.json"
        payload = {
            "version": "2.0",
            "game": "poe1",
            "updated": "2026-01-01T00:00:00Z",
            "entries": [{"en": "X", "ru": "Y", "category": "mod", "source": "s", "game": "poe1", "status": "verified", "color_codes": False}],
        }
        path.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
        d = MasterDictionary(data_path=path)
        d.load()
        assert d.version == "2.0"
        assert d.game == "poe1"
        assert d.updated == "2026-01-01T00:00:00Z"
        assert len(d.entries) == 1


# ------------------------------------------------------------------ #
# MasterDictionary: add / remove / find / search
# ------------------------------------------------------------------ #
def test_add_new_entry():
    d = MasterDictionary()
    e = DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2")
    assert d.add(e) is True
    assert len(d.entries) == 1


def test_add_duplicate_updates_instead_of_duplicate():
    d = MasterDictionary()
    d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2", status="verified"))
    d.add(DictionaryEntry(en="Life", ru="Здоровье (edit)", category="tree", game="poe2", status="candidate"))
    assert len(d.entries) == 1
    assert d.entries[0].ru == "Здоровье (edit)"
    assert d.entries[0].status == "candidate"


def test_add_duplicate_different_category_is_separate():
    d = MasterDictionary()
    d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2"))
    d.add(DictionaryEntry(en="Life", ru="Жизнь", category="mod", game="poe2"))
    assert len(d.entries) == 2


def test_remove_existing():
    d = MasterDictionary()
    d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2"))
    assert d.remove("Life", "tree") is True
    assert len(d.entries) == 0


def test_remove_missing():
    d = MasterDictionary()
    assert d.remove("Nope", "tree") is False


def test_find_exact():
    d = MasterDictionary()
    d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2"))
    d.add(DictionaryEntry(en="Life", ru="Жизнь", category="mod", game="poe2"))
    res = d.find("Life", category="tree")
    assert len(res) == 1
    assert res[0].ru == "Здоровье"


def test_search_case_insensitive():
    d = MasterDictionary()
    d.add(DictionaryEntry(en="Increased Maximum Life", ru="Увеличение максимума здоровья", category="mod", game="poe2"))
    res = d.search("maximum")
    assert len(res) == 1
    res = d.search("УВЕЛИЧЕНИЕ")
    assert len(res) == 1
    res = d.search("nonexistent")
    assert len(res) == 0


# ------------------------------------------------------------------ #
# MasterDictionary: merge / import_pairs / deduplicate
# ------------------------------------------------------------------ #
def test_merge_adds_and_updates():
    d1 = MasterDictionary()
    d1.add(DictionaryEntry(en="A", ru="a", category="mod", game="poe2", status="verified"))
    d2 = MasterDictionary()
    d2.add(DictionaryEntry(en="A", ru="a-updated", category="mod", game="poe2", status="candidate"))
    d2.add(DictionaryEntry(en="B", ru="b", category="mod", game="poe2", status="verified"))
    added, updated = d1.merge(d2)
    assert added == 1
    assert updated == 1
    assert len(d1.entries) == 2
    assert d1.find("A")[0].ru == "a-updated"
    assert d1.find("A")[0].status == "candidate"


def test_import_pairs():
    d = MasterDictionary()
    added, updated = d.import_pairs(
        [("Life", "Здоровье"), ("Mana", "Мана")],
        category="tree",
        source="TreeNodesRU.lua",
        game="poe2",
        status="verified",
    )
    assert added == 2
    assert len(d.entries) == 2
    added2, updated2 = d.import_pairs(
        [("Life", "Здоровье2")],
        category="tree",
        source="TreeNodesRU.lua",
        game="poe2",
    )
    assert added2 == 0
    assert updated2 == 1
    assert d.find("Life")[0].ru == "Здоровье2"


# ------------------------------------------------------------------ #
# MasterDictionary: export_ts
# ------------------------------------------------------------------ #
def test_export_ts_format():
    d = MasterDictionary()
    d.import_pairs(
        [("Life", "Здоровье"), ("Mana", "Мана")],
        category="tree",
        source="TreeNodesRU.lua",
        game="poe2",
    )
    ts = d.export_ts(category="tree", const_name="POE2_TREE_NODE_TRANSLATIONS")
    assert ts.startswith("const POE2_TREE_NODE_TRANSLATIONS: Record<string, string> = {")
    assert '"Life": "Здоровье",' in ts
    assert '"Mana": "Мана",' in ts
    assert "};" in ts
    assert ts.rstrip().endswith("// 2 entries")


def test_export_ts_filters_by_category_and_game():
    d = MasterDictionary()
    d.import_pairs(
        [("Life", "Здоровье"), ("Mana", "Мана")],
        category="tree",
        source="TreeNodesRU.lua",
        game="poe2",
    )
    d.import_pairs(
        [("Added Fire Damage", "Добавлен урон от огня")],
        category="mod",
        source="ModTranslationsRU.lua",
        game="poe2",
    )
    ts_mod = d.export_ts(category="mod", const_name="POE2_MOD_EXACT")
    assert "Added Fire Damage" in ts_mod
    assert "Life" not in ts_mod

    ts_tree_poe1 = d.export_ts(category="tree", const_name="X", game="poe1")
    assert "Life" not in ts_tree_poe1  # game=poe2, filtered out by game=poe1


def test_export_ts_escapes_quotes_and_backslashes():
    d = MasterDictionary()
    d.import_pairs([('Say "Hi"', r'Скажи "Привет"\path')], category="mod", source="s", game="poe2")
    ts = d.export_ts(category="mod", const_name="X")
    assert '\\"' in ts


# ------------------------------------------------------------------ #
# MasterDictionary: color_codes detection
# ------------------------------------------------------------------ #
def test_color_codes_detected_from_strings():
    d = MasterDictionary()
    d.import_pairs([("^xFFFFFFMod^N", "^xFFFFFFМод^N")], category="mod", source="s", game="poe2")
    assert d.entries[0].color_codes is True

    d.import_pairs([("Plain Mod", "Простой мод")], category="mod", source="s", game="poe2")
    assert d.entries[1].color_codes is False


# ------------------------------------------------------------------ #
# MasterDictionary: counts
# ------------------------------------------------------------------ #
def test_count_by_category():
    d = MasterDictionary()
    d.import_pairs([("A", "a")], category="mod", source="s", game="poe2")
    d.import_pairs([("B", "b")], category="tree", source="s", game="poe2")
    d.import_pairs([("C", "c")], category="tree", source="s", game="poe2")
    counts = d.count_by_category()
    assert counts["mod"] == 1
    assert counts["tree"] == 2
    assert counts["gem"] == 0


def test_categories_games_statuses_constants():
    assert "mod" in CATEGORIES and "tree" in CATEGORIES
    assert "poe1" in GAMES and "poe2" in GAMES
    assert "verified" in STATUSES and "candidate" in STATUSES


# ------------------------------------------------------------------ #
# MasterDictionary: versions (pob-redux + game engines)
# ------------------------------------------------------------------ #
def test_dictionary_default_versions_are_none():
    d = MasterDictionary()
    assert d.pob_redux_version is None
    assert d.poe_version is None
    assert d.poe2_version is None


def test_save_load_preserves_versions():
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "master_dictionary.json"
        d = MasterDictionary(data_path=path)
        d.pob_redux_version = "0.8.18"
        d.poe_version = "3.25.0"
        d.poe2_version = "0.2.0"
        d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2"))
        d.save()

        # Inspect raw JSON
        raw = json.loads(path.read_text(encoding="utf-8"))
        assert raw["pob_redux_version"] == "0.8.18"
        assert raw["poe_version"] == "3.25.0"
        assert raw["poe2_version"] == "0.2.0"

        d2 = MasterDictionary(data_path=path)
        assert d2.load() == 1
        assert d2.pob_redux_version == "0.8.18"
        assert d2.poe_version == "3.25.0"
        assert d2.poe2_version == "0.2.0"


def test_load_backward_compatible_without_version_fields():
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "master_dictionary.json"
        # Old-format JSON without pob_redux_version / poe_version / poe2_version
        payload = {
            "version": "1.0",
            "game": "poe2",
            "updated": "2026-01-01T00:00:00Z",
            "entries": [
                {"en": "Life", "ru": "Здоровье", "category": "tree", "source": "s", "game": "poe2", "status": "verified", "color_codes": False}
            ],
        }
        path.write_text(json.dumps(payload, ensure_ascii=False), encoding="utf-8")
        d = MasterDictionary(data_path=path)
        d.load()
        assert d.pob_redux_version is None
        assert d.poe_version is None
        assert d.poe2_version is None
        assert len(d.entries) == 1


def test_export_json_includes_versions():
    d = MasterDictionary()
    d.pob_redux_version = "0.8.18"
    d.poe2_version = "0.2.0"
    payload = d.export_json()
    assert payload["pob_redux_version"] == "0.8.18"
    assert payload["poe2_version"] == "0.2.0"


def test_check_version_compatibility_match():
    d = MasterDictionary()
    d.pob_redux_version = "0.8.18"
    d.poe_version = "3.25.0"
    d.poe2_version = "0.2.0"
    report = d.check_version_compatibility("0.8.18", "3.25.0", "0.2.0")
    assert report["compatible"] is True
    assert report["warnings"] == []
    assert report["mismatches"] == {}


def test_check_version_compatibility_pob_redux_mismatch():
    d = MasterDictionary()
    d.pob_redux_version = "0.8.18"
    report = d.check_version_compatibility("0.8.19")
    assert report["compatible"] is False
    assert len(report["warnings"]) == 1
    assert "0.8.18" in report["warnings"][0]
    assert "0.8.19" in report["warnings"][0]
    assert report["mismatches"]["pob_redux_version"] == ("0.8.18", "0.8.19")


def test_check_version_compatibility_poe_mismatch():
    d = MasterDictionary()
    d.poe_version = "3.24.0"
    report = d.check_version_compatibility("0.8.18", current_poe_version="3.25.0")
    assert report["compatible"] is False
    assert report["mismatches"]["poe_version"] == ("3.24.0", "3.25.0")


def test_check_version_compatibility_unknown_current_is_ok():
    # If current versions are not provided, nothing to compare -> compatible
    d = MasterDictionary()
    d.pob_redux_version = "0.8.18"
    report = d.check_version_compatibility("0.8.18")
    assert report["compatible"] is True


def test_set_game_versions():
    d = MasterDictionary()
    d.set_game_versions(poe_version="3.25.0", poe2_version="0.2.0")
    assert d.poe_version == "3.25.0"
    assert d.poe2_version == "0.2.0"

    # Partial update
    d.set_game_versions(poe_version="3.26.0")
    assert d.poe_version == "3.26.0"
    assert d.poe2_version == "0.2.0"


# ------------------------------------------------------------------ #
# MasterDictionary: pob-redux version refresh (update scenario)
# ------------------------------------------------------------------ #
def test_pob_redux_version_save_load_roundtrip():
    """pob_redux_version must survive save/load cycle."""
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "master_dictionary.json"
        d = MasterDictionary(data_path=path)
        d.pob_redux_version = "0.8.18"
        d.add(DictionaryEntry(en="Life", ru="Здоровье", category="tree", game="poe2"))
        d.save()

        d2 = MasterDictionary(data_path=path)
        assert d2.load() == 1
        assert d2.pob_redux_version == "0.8.18"


def test_pob_redux_version_change_triggers_warning():
    """When pob-redux version changes, check_version_compatibility reports it."""
    d = MasterDictionary()
    d.pob_redux_version = "0.8.18"

    # Same version -> compatible
    report = d.check_version_compatibility("0.8.18")
    assert report["compatible"] is True

    # Newer pob-redux -> warning about stale dictionary
    report = d.check_version_compatibility("0.8.19")
    assert report["compatible"] is False
    assert any("0.8.18" in w and "0.8.19" in w for w in report["warnings"])
    assert report["mismatches"]["pob_redux_version"] == ("0.8.18", "0.8.19")


def test_pob_redux_version_none_is_compatible_with_any():
    """If dictionary has no pob-redux version stored, no mismatch is reported."""
    d = MasterDictionary()
    # pob_redux_version is None by default
    report = d.check_version_compatibility("0.8.19")
    assert report["compatible"] is True
    assert report["warnings"] == []
