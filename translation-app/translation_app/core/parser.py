"""Parser layer: Lua sources (.lua), pob-redux TypeScript dictionaries, and PyPoE/RePoE game exports."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Iterable

from .dictionary import COLOR_CODE_RE, DictionaryEntry, MasterDictionary
from .utils import extract_brace_body, parse_kv_pairs

_LUA_KV_RE = re.compile(
    r'\["((?:[^"\\]|\\.)*)"\]\s*=\s*"((?:[^"\\]|\\.)*)"', re.DOTALL
)
_TS_KV_RE = re.compile(
    r'"((?:[^"\\]|\\.)*)"\s*:\s*"((?:[^"\\]|\\.)*)"', re.DOTALL
)


def _unescape_lua_string(value: str) -> str:
    """Unescape common Lua string escapes back to a plain Python string."""
    return (
        value.replace('\\"', '"')
        .replace("\\'", "'")
        .replace("\\\\", "\\")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\r", "\r")
    )


def _find_table_body(text: str, var_name: str) -> str:
    """Return the body inside `var_name = { ... }`, tracking brace depth."""
    pattern = re.compile(re.escape(var_name) + r"\s*=\s*\{")
    m = pattern.search(text)
    if not m:
        raise ValueError(f"Table {var_name!r} not found in source")
    # m.end() is the position right after the opening '{'
    return extract_brace_body(text, m.end() - 1)


def parse_lua_kv_pairs(body: str) -> list[tuple[str, str]]:
    """Extract ["KEY"] = "VALUE" pairs from a Lua table body."""
    pairs: list[tuple[str, str]] = []
    for key, value in _LUA_KV_RE.findall(body):
        pairs.append((key, _unescape_lua_string(value)))
    return pairs


def parse_ts_kv_pairs(body: str) -> list[tuple[str, str]]:
    """Extract "KEY": "VALUE" pairs from a TypeScript record body."""
    return parse_kv_pairs(body)


def parse_mod_translations_lua(path: Path | str) -> list[DictionaryEntry]:
    """Parse PoB2Fork ModTranslationsRU.lua (`exact` table, EN -> RU)."""
    path = Path(path)
    text = path.read_text(encoding="utf-8")
    body = _find_table_body(text, "ModTranslationsRU.exact")
    pairs = parse_lua_kv_pairs(body)
    entries: list[DictionaryEntry] = []
    for en, ru in pairs:
        en = en.strip()
        ru = ru.strip()
        if not en or not ru:
            continue
        entries.append(
            DictionaryEntry(
                en=en,
                ru=ru,
                category="mod",
                source="ModTranslationsRU.lua",
                game="poe2",
                status="verified",
                color_codes=bool(COLOR_CODE_RE.search(en) or COLOR_CODE_RE.search(ru)),
            )
        )
    return entries


def parse_tree_nodes_lua(path: Path | str) -> list[DictionaryEntry]:
    """Parse PoB2Fork TreeNodesRU.lua (`byName` table, EN -> RU)."""
    path = Path(path)
    text = path.read_text(encoding="utf-8")
    body = _find_table_body(text, "TreeNodesRU.byName")
    pairs = parse_lua_kv_pairs(body)
    entries: list[DictionaryEntry] = []
    for en, ru in pairs:
        en = en.strip()
        ru = ru.strip()
        if not en or not ru:
            continue
        # Skip untranslated placeholders where EN == RU (not yet translated).
        if en == ru:
            continue
        entries.append(
            DictionaryEntry(
                en=en,
                ru=ru,
                category="tree",
                source="TreeNodesRU.lua",
                game="poe2",
                status="verified",
                color_codes=bool(COLOR_CODE_RE.search(en) or COLOR_CODE_RE.search(ru)),
            )
        )
    return entries


def parse_ts_file(path: Path | str, category: str, const_name: str) -> list[DictionaryEntry]:
    """Import an existing pob-redux .ts Record<string, string> file."""
    path = Path(path)
    text = path.read_text(encoding="utf-8")
    # Locate `const <name>: Record<string, string> = {`
    pattern = re.compile(
        re.escape(const_name)
        + r":\s*Record\s*<\s*string\s*,\s*string\s*>\s*=\s*\{"
    )
    m = pattern.search(text)
    if not m:
        raise ValueError(f"TypeScript record {const_name!r} not found in {path}")
    # m.end() is the position right after the opening '{'
    body = extract_brace_body(text, m.end() - 1)
    pairs = parse_ts_kv_pairs(body)
    entries: list[DictionaryEntry] = []
    for en, ru in pairs:
        en = en.strip()
        ru = ru.strip()
        if not en:
            continue
        entries.append(
            DictionaryEntry(
                en=en,
                ru=ru,
                category=category,
                source=path.name,
                game="poe2",
                status="verified",
                color_codes=bool(COLOR_CODE_RE.search(en) or COLOR_CODE_RE.search(ru)),
            )
        )
    return entries


def import_from_pobredux_ts(
    lib_dir: Path | str,
    dictionary: MasterDictionary,
    game: str = "poe2",
) -> dict[str, tuple[int, int]]:
    """Import mod + tree translations from pob-redux src/lib .ts files.

    Supports both PoE1 and PoE2 .ts files depending on *game*:

        game="poe1"  -> poe1-mod-translations.ts, poe1-tree-translations.ts
        game="poe2"  -> poe2-mod-translations.ts, poe2-tree-translations.ts
        game="both"  -> loads all available files

    Returns a dict mapping category -> (added, updated).
    """
    lib_dir = Path(lib_dir)
    results: dict[str, tuple[int, int]] = {}

    # Map game -> (category, filename, const_name)
    game_specs: dict[str, list[tuple[str, str, str]]] = {
        "poe1": [
            ("mod", "poe1-mod-translations.ts", "POE1_MOD_EXACT"),
            ("tree", "poe1-tree-translations.ts", "POE1_TREE_NODE_TRANSLATIONS"),
        ],
        "poe2": [
            ("mod", "poe2-mod-translations.ts", "POE2_MOD_EXACT"),
            ("tree", "poe2-tree-translations.ts", "POE2_TREE_NODE_TRANSLATIONS"),
        ],
    }

    if game == "both":
        specs = game_specs["poe1"] + game_specs["poe2"]
    else:
        specs = game_specs.get(game, game_specs["poe2"])

    for category, filename, const_name in specs:
        ts_path = lib_dir / filename
        if not ts_path.is_file():
            results[category] = (0, 0)
            continue
        entries = parse_ts_file(ts_path, category, const_name)
        temp = MasterDictionary()
        temp.entries = entries
        added, updated = dictionary.merge(temp)
        results[category] = (added, updated)
    return results


# --------------------------------------------------------------------------- #
# PyPoE / RePoE game export parsers
# --------------------------------------------------------------------------- #

def parse_game_export_json(
    path: Path | str,
    category: str,
    source: str,
    game: str = "poe2",
    status: str = "candidate",
) -> list[DictionaryEntry]:
    """Parse a JSON export produced by PyPoE/RePoE export scripts.

    Expected JSON structure is a list of objects, each with at least an ``en``
    field and optionally an ``ru`` field:

        [
            {"en": "Increased Maximum Life", "ru": "Увеличение максимума здоровья"},
            {"en": "Added Fire Damage", "ru": ""},
            ...
        ]

    Entries with empty ``ru`` are kept but marked with the given *status*
    (typically ``"candidate"`` or ``"needs-translation"``) so the caller can
    decide how to handle them.

    Args:
        path: Path to the JSON export file.
        category: Dictionary category (mod, tree, gem, item, ui, stat).
        source: Source name recorded in each entry (e.g. "PyPoE/RePoE mods").
        game: Game identifier (poe1, poe2, both).
        status: Default status for entries without an existing translation.

    Returns:
        List of DictionaryEntry objects.
    """
    path = Path(path)
    data = json.loads(path.read_text(encoding="utf-8"))

    entries: list[DictionaryEntry] = []

    if isinstance(data, list):
        items = data
    elif isinstance(data, dict):
        # Could be a dict of key -> {"en": ..., "ru": ...} or key -> "ru"
        items = []
        for key, value in data.items():
            if isinstance(value, dict):
                items.append({"en": key, "ru": value.get("ru", ""), **value})
            elif isinstance(value, str):
                items.append({"en": key, "ru": value})
            else:
                items.append({"en": key, "ru": str(value)})
    else:
        raise ValueError(f"Unexpected JSON structure in {path}")

    for item in items:
        if not isinstance(item, dict):
            continue
        en = str(item.get("en", "")).strip()
        ru = str(item.get("ru", "")).strip()
        if not en:
            continue
        # Determine entry status: if we have a translation, it's a candidate
        # (needs review against fork sources); otherwise needs translation.
        entry_status = status if ru else "needs-translation"
        entries.append(
            DictionaryEntry(
                en=en,
                ru=ru,
                category=category,
                source=source,
                game=game,
                status=entry_status,
                color_codes=bool(COLOR_CODE_RE.search(en) or COLOR_CODE_RE.search(ru)),
            )
        )

    return entries


def import_game_exports(
    exports_dir: Path | str,
    dictionary: MasterDictionary,
    game: str = "poe2",
) -> dict[str, tuple[int, int]]:
    """Import all PyPoE/RePoE JSON exports from a directory.

    Scans ``exports_dir`` for ``*.json`` files produced by the
    ``PoE2-Localization-Extractor/export_*_ru.py`` scripts and imports them
    into *dictionary*.

    File name to category mapping follows the extractor script names:

        export_mods_ru.py        -> mod
        export_tree_ru.py        -> tree
        export_gem_ru.py         -> gem
        export_item_ru.py        -> item
        export_ui_ru.py          -> ui
        export_stat_translations_ru.py -> stat
        export_buffs_ru.py       -> stat
        export_base_items_ru.py  -> item
        export_uniques_ru.py     -> item
        export_misc_ru.py        -> stat

    Args:
        exports_dir: Directory containing export_*_ru.json files.
        dictionary: Target MasterDictionary to import into.
        game: Game identifier (poe1, poe2, both).

    Returns a dict mapping file stem -> (added, updated).
    """
    exports_dir = Path(exports_dir)
    results: dict[str, tuple[int, int]] = {}

    # Map export script name -> category
    category_map: dict[str, str] = {
        "mods": "mod",
        "tree": "tree",
        "gems": "gem",
        "items": "item",
        "ui": "ui",
        "stat_translations": "stat",
        "buffs": "stat",
        "base_items": "item",
        "uniques": "item",
        "misc": "stat",
    }

    json_files = sorted(exports_dir.glob("*.json"))
    if not json_files:
        return results

    for json_path in json_files:
        stem = json_path.stem
        # Determine category from file name
        category = "mod"  # default fallback
        for key, cat in category_map.items():
            if key in stem.lower():
                category = cat
                break

        source = f"PyPoE/RePoE/{json_path.name}"
        entries = parse_game_export_json(
            json_path, category=category, source=source, game=game
        )
        temp = MasterDictionary()
        temp.entries = entries
        added, updated = dictionary.merge(temp)
        results[stem] = (added, updated)

    return results


def deduplicate(entries: Iterable[DictionaryEntry]) -> list[DictionaryEntry]:
    """Remove duplicate entries by (en, category), keeping the first occurrence."""
    seen: set[tuple[str, str]] = set()
    result: list[DictionaryEntry] = []
    for e in entries:
        key = (e.en, e.category)
        if key in seen:
            continue
        seen.add(key)
        result.append(e)
    return result


def parse_lua_table(
    path: Path | str,
    table_var: str,
    category: str,
    source: str,
    game: str = "poe2",
    status: str = "verified",
    skip_untranslated: bool = False,
) -> list[DictionaryEntry]:
    """Generic parser for Lua tables of the form `Var.table = { ["EN"] = "RU", ... }`.

    Args:
        path: Path to the .lua file.
        table_var: Full dotted variable name, e.g. "ModTranslationsRU.exact".
        category: Dictionary category (mod, tree, ui, item, stat, gem).
        source: Source name recorded in each entry.
        game: Game identifier (poe1, poe2, both).
        status: Entry status.
        skip_untranslated: If True, skip rows where EN == RU (untranslated placeholders).
    """
    path = Path(path)
    text = path.read_text(encoding="utf-8")
    body = _find_table_body(text, table_var)
    pairs = parse_lua_kv_pairs(body)
    entries: list[DictionaryEntry] = []
    for en, ru in pairs:
        en = en.strip()
        ru = ru.strip()
        if not en or not ru:
            continue
        if skip_untranslated and en == ru:
            continue
        entries.append(
            DictionaryEntry(
                en=en,
                ru=ru,
                category=category,
                source=source,
                game=game,
                status=status,
                color_codes=bool(COLOR_CODE_RE.search(en) or COLOR_CODE_RE.search(ru)),
            )
        )
    return entries


def parse_poeb1_mod_translations_lua(path: Path | str) -> list[DictionaryEntry]:
    """Parse PoB1Fork ModTranslationsRU.lua (game=poe1, category=mod)."""
    return parse_lua_table(
        path=path,
        table_var="ModTranslationsRU.exact",
        category="mod",
        source="ModTranslationsRU.lua",
        game="poe1",
        status="verified",
    )


def parse_poeb1_ui_translations_lua(path: Path | str) -> list[DictionaryEntry]:
    """Parse PoB1Fork UITranslationsRU.lua (game=poe1, category=ui)."""
    return parse_lua_table(
        path=path,
        table_var="UITranslationsRU.exact",
        category="ui",
        source="UITranslationsRU.lua",
        game="poe1",
        status="verified",
        skip_untranslated=True,
    )


def import_poeb1_sources(
    poeb1_root: Path | str,
    dictionary: MasterDictionary,
) -> dict[str, tuple[int, int]]:
    """Import PoB1Fork translation sources into the dictionary.

    Scans known paths under poeb1_root for PoB1 Lua translation files.
    Returns a dict mapping source name -> (added, updated).
    """
    root = Path(poeb1_root)
    results: dict[str, tuple[int, int]] = {}

    # Common locations for PoB1 translation files
    candidates: list[tuple[str, Path, str]] = [
        (
            "poeb1_mod",
            root / "PathOfBuilding" / "src" / "Data" / "ModTranslationsRU.lua",
            "mod",
        ),
        (
            "poeb1_ui",
            root / "PathOfBuilding" / "src" / "Data" / "UITranslationsRU.lua",
            "ui",
        ),
    ]

    for source_name, lua_path, category in candidates:
        if not lua_path.is_file():
            results[source_name] = (0, 0)
            continue
        if category == "mod":
            entries = parse_poeb1_mod_translations_lua(lua_path)
        elif category == "ui":
            entries = parse_poeb1_ui_translations_lua(lua_path)
        else:
            continue
        temp = MasterDictionary()
        temp.entries = entries
        added, updated = dictionary.merge(temp)
        results[source_name] = (added, updated)

    return results
