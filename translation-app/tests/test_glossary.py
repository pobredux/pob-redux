"""Тесты для core/glossary.py: генерация и управление глоссарием."""

from __future__ import annotations

from pathlib import Path

from translation_app.core.dictionary import MasterDictionary
from translation_app.core.glossary import (
    extract_terms,
    generate_glossary,
    import_pobredux_messages,
    load_glossary,
    save_glossary,
)


POB_REDUX_ROOT = Path("F:/Development/Dev/pob-redux")


def test_extract_terms_basic():
    terms = extract_terms("Increased Maximum Life")
    assert "Life" in terms
    assert "Maximum" in terms or "Increased" in terms


def test_extract_terms_strips_colour_codes():
    terms = extract_terms("^xFFFFFFAdded Fire Damage^N")
    assert "Fire" in terms or "Damage" in terms or "Added" in terms


def test_extract_terms_strips_numeric_ranges():
    terms = extract_terms("(13.1-18) Life Regeneration per second")
    assert "Life" in terms
    assert "Regeneration" in terms


def test_generate_glossary():
    d = MasterDictionary()
    d.import_pairs(
        [("Increased Maximum Life", "Увеличение максимума здоровья")],
        category="mod",
        source="s",
        game="poe2",
        status="verified",
    )
    d.import_pairs(
        [("Life", "Здоровье")],
        category="tree",
        source="s",
        game="poe2",
        status="verified",
    )
    glossary = generate_glossary(d)
    assert "Life" in glossary
    assert glossary["Life"] == "Здоровье"


def test_save_and_load_glossary(tmp_path):
    glossary = {"Life": "Здоровье", "Mana": "Мана"}
    path = tmp_path / "glossary.json"
    save_glossary(glossary, path)
    assert path.is_file()

    loaded = load_glossary(path)
    assert loaded == glossary


def test_load_glossary_missing_file(tmp_path):
    path = tmp_path / "nonexistent.json"
    assert load_glossary(path) == {}


# ------------------------------------------------------------------ #
# Pob-redux messages import
# ------------------------------------------------------------------ #
def test_import_pobredux_messages_ru():
    """Import Russian messages from pob-redux messages/pob/ru.json."""
    glossary = import_pobredux_messages(POB_REDUX_ROOT, locale="ru")
    assert len(glossary) > 0
    # Check a few known terms
    assert "Armour" in glossary
    assert glossary["Armour"] == "Броня"
    assert "Average Damage" in glossary
    assert glossary["Average Damage"] == "Средний урон"


def test_import_pobredux_messages_missing_locale():
    """Missing locale returns empty dict."""
    glossary = import_pobredux_messages(POB_REDUX_ROOT, locale="xx")
    assert glossary == {}


def test_import_pobredux_messages_missing_root(tmp_path):
    """Non-existent root returns empty dict."""
    glossary = import_pobredux_messages(tmp_path / "nonexistent", locale="ru")
    assert glossary == {}


def test_pob_key_to_term_readable():
    """Keys like pob_calc_armour convert to readable terms."""
    from translation_app.core.glossary import _pob_key_to_term

    assert _pob_key_to_term("pob_calc_armour") == "Armour"
    assert _pob_key_to_term("pob_calc_average_damage") == "Average Damage"
    assert _pob_key_to_term("pob_calc_damage_mod") == "Damage Mod"
    assert _pob_key_to_term("pob_calc") == "Pob Calc"
    assert _pob_key_to_term("custom_key") == "Custom Key"
