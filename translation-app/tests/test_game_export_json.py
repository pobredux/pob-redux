"""Тесты для PyPoE/RePoE JSON парсера и трехстороннего сравнения."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from translation_app.core.comparator import (
    compare_three_way,
    merge_game_and_forks,
)
from translation_app.core.dictionary import (
    CATEGORIES,
    DictionaryEntry,
    MasterDictionary,
    STATUSES,
)
from translation_app.core.parser import (
    import_game_exports,
    parse_game_export_json,
)


# ------------------------------------------------------------------ #
# parse_game_export_json
# ------------------------------------------------------------------ #
def test_parse_game_export_json_list(tmp_path):
    """Парсинг JSON в виде списка объектов."""
    json_path = tmp_path / "mods.json"
    json_path.write_text(
        json.dumps(
            [
                {"en": "Increased Maximum Life", "ru": "Увеличение максимума здоровья"},
                {"en": "Added Fire Damage", "ru": ""},
                {"en": "Untranslated Mod", "ru": ""},
            ],
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )

    entries = parse_game_export_json(
        json_path, category="mod", source="PyPoE/RePoE/mods", game="poe2"
    )

    assert len(entries) == 3
    by_en = {e.en: e for e in entries}
    assert by_en["Increased Maximum Life"].ru == "Увеличение максимума здоровья"
    assert by_en["Increased Maximum Life"].status == "candidate"
    assert by_en["Added Fire Damage"].ru == ""
    assert by_en["Added Fire Damage"].status == "needs-translation"
    assert by_en["Untranslated Mod"].status == "needs-translation"
    for e in entries:
        assert e.category == "mod"
        assert e.game == "poe2"
        assert e.source == "PyPoE/RePoE/mods"


def test_parse_game_export_json_dict(tmp_path):
    """Парсинг JSON в виде словаря key -> value."""
    json_path = tmp_path / "stats.json"
    json_path.write_text(
        json.dumps(
            {"Fire Resistance": "Сопротивление огню", "Cold Resistance": ""},
            ensure_ascii=False,
        ),
        encoding="utf-8",
    )

    entries = parse_game_export_json(
        json_path, category="stat", source="PyPoE/RePoE/stats", game="poe2"
    )

    assert len(entries) == 2
    by_en = {e.en: e for e in entries}
    assert by_en["Fire Resistance"].ru == "Сопротивление огню"
    assert by_en["Fire Resistance"].status == "candidate"
    assert by_en["Cold Resistance"].ru == ""
    assert by_en["Cold Resistance"].status == "needs-translation"


def test_parse_game_export_json_invalid(tmp_path):
    """Невалидный JSON должен вызывать ошибку."""
    json_path = tmp_path / "invalid.json"
    json_path.write_text("not valid json", encoding="utf-8")

    with pytest.raises(json.JSONDecodeError):
        parse_game_export_json(json_path, category="mod", source="test")


def test_parse_game_export_json_empty_skipped(tmp_path):
    """Записи без en должны пропускаться."""
    json_path = tmp_path / "empty.json"
    json_path.write_text(
        json.dumps([{"en": "", "ru": "something"}, {"en": "Valid", "ru": "Валид"}]),
        encoding="utf-8",
    )

    entries = parse_game_export_json(json_path, category="mod", source="test")
    assert len(entries) == 1
    assert entries[0].en == "Valid"


# ------------------------------------------------------------------ #
# import_game_exports
# ------------------------------------------------------------------ #
def test_import_game_exports(tmp_path):
    """Импорт нескольких JSON файлов из папки."""
    exports_dir = tmp_path / "exports"
    exports_dir.mkdir()

    (exports_dir / "export_mods_ru.json").write_text(
        json.dumps([{"en": "Life", "ru": "Здоровье"}]), encoding="utf-8"
    )
    (exports_dir / "export_tree_ru.json").write_text(
        json.dumps([{"en": "Mana", "ru": "Мана"}]), encoding="utf-8"
    )
    (exports_dir / "other.json").write_text(
        json.dumps([{"en": "Ignore", "ru": "Игнорировать"}]), encoding="utf-8"
    )

    d = MasterDictionary()
    results = import_game_exports(exports_dir, d)

    assert "export_mods_ru" in results
    assert "export_tree_ru" in results
    assert "other" in results  # default category mod
    assert len(d.entries) == 3


def test_import_game_exports_empty_dir(tmp_path):
    """Пустая папка не должна вызывать ошибок."""
    exports_dir = tmp_path / "exports"
    exports_dir.mkdir()

    d = MasterDictionary()
    results = import_game_exports(exports_dir, d)
    assert results == {}
    assert len(d.entries) == 0


# ------------------------------------------------------------------ #
# compare_three_way
# ------------------------------------------------------------------ #
def test_compare_three_way_basic():
    """Базовое трехстороннее сравнение."""
    game_entries = [
        DictionaryEntry(en="Life", ru="", category="mod", game="poe2", status="needs-translation"),
        DictionaryEntry(en="Mana", ru="", category="mod", game="poe2", status="needs-translation"),
        DictionaryEntry(en="Fire Damage", ru="", category="mod", game="poe2", status="needs-translation"),
    ]

    fork_entries = [
        DictionaryEntry(en="Life", ru="Здоровье", category="mod", game="poe2", status="verified", source="fork"),
        DictionaryEntry(en="Mana", ru="Мана", category="mod", game="poe2", status="verified", source="fork"),
        # Fire Damage missing from fork
    ]

    # Simulate pob-redux patch: has Life, not Mana, not Fire Damage
    import tempfile
    import shutil
    from pathlib import Path

    with tempfile.TemporaryDirectory() as tmp:
        lib = Path(tmp) / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text(
            'const POE2_MOD_EXACT: Record<string, string> = {\n  "Life": "Здоровье",\n};\n',
            encoding="utf-8",
        )
        (lib / "poe2-tree-translations.ts").write_text(
            "const POE2_TREE_NODE_TRANSLATIONS: Record<string, string> = {};\n",
            encoding="utf-8",
        )

        report = compare_three_way(game_entries, lib, fork_entries, game="poe2")

        assert report.game_total == 3
        assert report.patch_total == 1
        assert report.fork_total == 2
        assert report.translated_in_patch == 1
        assert report.missing_in_patch == 2  # Mana, Fire Damage not in patch
        assert report.has_fork_translation == 2  # Life, Mana in fork
        assert report.needs_translation == 1  # Fire Damage: no patch, no fork

        # Check missing entries
        missing_en = {e.en for e in report.missing_entries}
        assert "Mana" in missing_en
        assert "Fire Damage" in missing_en

        # Check needs translation
        needs_en = {e.en for e in report.needs_translation_entries}
        assert "Fire Damage" in needs_en

        # Check mismatched: Life is in both patch and fork with same RU, so no mismatch
        assert report.patch_vs_fork_mismatched == 0


def test_compare_three_way_mismatch():
    """Обнаружение несоответствия между patch и fork."""
    game_entries = [
        DictionaryEntry(en="Life", ru="", category="mod", game="poe2", status="needs-translation"),
    ]
    fork_entries = [
        DictionaryEntry(en="Life", ru="Здоровье", category="mod", game="poe2", status="verified", source="fork"),
    ]

    import tempfile
    from pathlib import Path

    with tempfile.TemporaryDirectory() as tmp:
        lib = Path(tmp) / "src" / "lib"
        lib.mkdir(parents=True)
        # Patch has different translation
        (lib / "poe2-mod-translations.ts").write_text(
            'const POE2_MOD_EXACT: Record<string, string> = {\n  "Life": "Жизнь",\n};\n',
            encoding="utf-8",
        )
        (lib / "poe2-tree-translations.ts").write_text(
            "const POE2_TREE_NODE_TRANSLATIONS: Record<string, string> = {};\n",
            encoding="utf-8",
        )

        report = compare_three_way(game_entries, lib, fork_entries, game="poe2")

        assert report.patch_vs_fork_mismatched == 1
        assert len(report.mismatched_entries) == 1
        entry, patch_ru, fork_ru = report.mismatched_entries[0]
        assert entry.en == "Life"
        assert patch_ru == "Жизнь"
        assert fork_ru == "Здоровье"


def test_compare_three_way_no_fork():
    """Сравнение без fork источников."""
    game_entries = [
        DictionaryEntry(en="Life", ru="", category="mod", game="poe2", status="needs-translation"),
    ]

    import tempfile
    from pathlib import Path

    with tempfile.TemporaryDirectory() as tmp:
        lib = Path(tmp) / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text(
            "const POE2_MOD_EXACT: Record<string, string> = {};\n",
            encoding="utf-8",
        )
        (lib / "poe2-tree-translations.ts").write_text(
            "const POE2_TREE_NODE_TRANSLATIONS: Record<string, string> = {};\n",
            encoding="utf-8",
        )

        report = compare_three_way(game_entries, lib, fork_entries=None, game="poe2")

        assert report.game_total == 1
        assert report.patch_total == 0
        assert report.fork_total == 0
        assert report.translated_in_patch == 0
        assert report.missing_in_patch == 1
        assert report.has_fork_translation == 0
        assert report.needs_translation == 1


# ------------------------------------------------------------------ #
# merge_game_and_forks
# ------------------------------------------------------------------ #
def test_merge_game_and_forks_basic():
    """Слияние игры и форков в MasterDictionary."""
    game_entries = [
        DictionaryEntry(en="Life", ru="", category="mod", game="poe2", status="needs-translation"),
        DictionaryEntry(en="Mana", ru="", category="mod", game="poe2", status="needs-translation"),
        DictionaryEntry(en="Fire Damage", ru="", category="mod", game="poe2", status="needs-translation"),
    ]
    fork_entries = [
        DictionaryEntry(en="Life", ru="Здоровье", category="mod", game="poe2", status="verified", source="fork"),
        DictionaryEntry(en="Mana", ru="Мана", category="mod", game="poe2", status="verified", source="fork"),
    ]

    d = merge_game_and_forks(game_entries, fork_entries)

    assert len(d.entries) == 3
    by_en = {e.en: e for e in d.entries}
    assert by_en["Life"].ru == "Здоровье"
    assert by_en["Life"].status == "candidate"
    assert by_en["Mana"].ru == "Мана"
    assert by_en["Mana"].status == "candidate"
    assert by_en["Fire Damage"].ru == ""
    assert by_en["Fire Damage"].status == "needs-translation"


def test_merge_game_and_forks_empty_fork():
    """Слияние без fork записей."""
    game_entries = [
        DictionaryEntry(en="Life", ru="", category="mod", game="poe2", status="needs-translation"),
    ]

    d = merge_game_and_forks(game_entries, [])

    assert len(d.entries) == 1
    assert d.entries[0].en == "Life"
    assert d.entries[0].ru == ""
    assert d.entries[0].status == "needs-translation"


# ------------------------------------------------------------------ #
# STATUSES includes needs-translation
# ------------------------------------------------------------------ #
def test_statuses_include_needs_translation():
    """Проверка что needs-translation в списке допустимых статусов."""
    assert "needs-translation" in STATUSES
    assert "verified" in STATUSES
    assert "candidate" in STATUSES
    assert "needs-review" in STATUSES
