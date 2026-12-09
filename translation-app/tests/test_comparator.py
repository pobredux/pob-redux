"""Тесты для core/comparator.py: сверка словаря с pob-redux .ts файлами."""

from __future__ import annotations

from pathlib import Path

import pytest

from translation_app.core.comparator import compare
from translation_app.core.dictionary import DictionaryEntry, MasterDictionary

FIXTURES = Path(__file__).parent / "fixtures"


def _lib_dir_with_fixtures() -> Path:
    """Копирует фикстуры во временную папку с именами, как в pob-redux src/lib."""
    import shutil
    import tempfile

    tmp = Path(tempfile.mkdtemp())
    shutil.copy(FIXTURES / "mini_translations.ts", tmp / "poe2-mod-translations.ts")
    shutil.copy(FIXTURES / "mini_translations.ts", tmp / "poe2-tree-translations.ts")
    return tmp


def _make_dictionary() -> MasterDictionary:
    d = MasterDictionary()
    d.import_pairs(
        [
            ("Increased Maximum Life", "Увеличение максимума здоровья"),
            ("Added Fire Damage", "Добавлен урон от огня"),
            ("Missing In Patch", "Отсутствует в патче"),
            ("Mismatched", "Перевод из словаря"),
        ],
        category="mod",
        source="ModTranslationsRU.lua",
        game="poe2",
        status="verified",
    )
    d.import_pairs(
        [("Life", "Здоровье"), ("Mana", "Мана")],
        category="tree",
        source="TreeNodesRU.lua",
        game="poe2",
        status="verified",
    )
    return d


def test_compare_reports_missing_and_mismatched():
    # Копируем фикстуру в temp, чтобы можно было модифицировать патч без порчи оригинала
    import tempfile
    import shutil

    with tempfile.TemporaryDirectory() as tmp:
        lib = Path(tmp) / "src" / "lib"
        lib.mkdir(parents=True)
        shutil.copy(FIXTURES / "mini_translations.ts", lib / "poe2-mod-translations.ts")
        shutil.copy(FIXTURES / "mini_translations.ts", lib / "poe2-tree-translations.ts")

        report = compare(_make_dictionary(), lib)

        assert report.dictionary_total == 6  # 4 mod + 2 tree
        assert report.patch_total == 5       # 3 mod + 2 tree in fixture
        # "Missing In Patch" and "Mismatched" are mod entries not in patch mod section
        missing_en = {e.en for e in report.missing_in_patch}
        assert "Missing In Patch" in missing_en
        assert "Mismatched" in missing_en  # fixture has different RU for Plain Mod? no.
        # Actually fixture has "Plain Mod": "Простой мод", our dict has "Plain Mod": "Простой мод"? no, our dict doesn't have Plain Mod.
        # Our dict has "Mismatched" with RU "Перевод из словаря", patch doesn't have it -> missing
        assert len(report.missing_in_patch) == 2  # Missing In Patch + Mismatched
        # Mismatched: patch has "Added Fire Damage": "Добавлен урон от огня", dict same -> not mismatched
        # fixture has "Increased Maximum Life": same -> not mismatched
        assert len(report.mismatched) == 0


def test_compare_detects_mismatched_translation():
    import tempfile
    import shutil

    with tempfile.TemporaryDirectory() as tmp:
        lib = Path(tmp) / "src" / "lib"
        lib.mkdir(parents=True)
        # Write a patch where "Added Fire Damage" has a different translation
        ts_content = '''const POE2_MOD_EXACT: Record<string, string> = {
  "Added Fire Damage": "Иной перевод огня",
};
'''
        (lib / "poe2-mod-translations.ts").write_text(ts_content, encoding="utf-8")
        (lib / "poe2-tree-translations.ts").write_text(
            "const POE2_TREE_NODE_TRANSLATIONS: Record<string, string> = {};",
            encoding="utf-8",
        )

        report = compare(_make_dictionary(), lib)
        assert len(report.mismatched) == 1
        entry, patch_ru = report.mismatched[0]
        assert entry.en == "Added Fire Damage"
        assert entry.ru == "Добавлен урон от огня"
        assert patch_ru == "Иной перевод огня"


def test_compare_filters_by_game():
    d = MasterDictionary()
    d.import_pairs([("Only PoE1", "Только PoE1")], category="mod", source="s", game="poe1", status="verified")
    d.import_pairs([("Only PoE2", "Только PoE2")], category="mod", source="s", game="poe2", status="verified")

    report = compare(d, FIXTURES, game="poe2")
    dict_en = {e.en for e in report.missing_in_patch}
    assert "Only PoE2" in dict_en
    assert "Only PoE1" not in dict_en  # filtered out by game

    report_all = compare(d, FIXTURES, game="both")
    dict_en_all = {e.en for e in report_all.missing_in_patch}
    assert "Only PoE1" in dict_en_all
    assert "Only PoE2" in dict_en_all


def test_compare_by_category_counts():
    d = _make_dictionary()
    lib_dir = _lib_dir_with_fixtures()
    report = compare(d, lib_dir)
    assert report.by_category["mod"]["dictionary"] == 4
    assert report.by_category["tree"]["dictionary"] == 2
    assert report.by_category["mod"]["patch"] == 3
    assert report.by_category["tree"]["patch"] == 2
