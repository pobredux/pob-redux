"""Comparator layer: master dictionary vs pob-redux .ts files vs game export vs fork Lua sources."""

from __future__ import annotations

import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Iterable

from .dictionary import DictionaryEntry, MasterDictionary
from .utils import extract_brace_body, parse_kv_pairs


@dataclass
class CompareReport:
    """Result of comparing the dictionary against pob-redux .ts files."""

    dictionary_total: int = 0
    patch_total: int = 0
    missing_in_patch: list[DictionaryEntry] = field(default_factory=list)
    mismatched: list[tuple[DictionaryEntry, str]] = field(default_factory=list)
    by_category: dict[str, dict[str, int]] = field(default_factory=dict)


@dataclass
class ThreeWayReport:
    """Result of comparing game export vs pob-redux .ts vs fork Lua sources.

    This is the core comparison for the new architecture:

    1. Parse game exports (PyPoE/RePoE) -> complete EN string list
    2. Compare against pob-redux .ts -> what's already translated
    3. Compare against fork Lua -> reference translations
    4. Identify gaps: missing in patch, missing translation, needs review
    """

    # Totals
    game_total: int = 0          # Total EN strings from game exports
    patch_total: int = 0         # Total entries in pob-redux .ts
    fork_total: int = 0          # Total entries in fork Lua sources

    # Coverage
    translated_in_patch: int = 0    # Game strings found in pob-redux .ts
    missing_in_patch: int = 0       # Game strings NOT in pob-redux .x
    has_fork_translation: int = 0   # Game strings with fork Lua translation
    needs_translation: int = 0      # Game strings with no translation anywhere

    # Mismatches
    patch_vs_fork_mismatched: int = 0  # pob-redux translation differs from fork

    # Detailed lists
    missing_entries: list[DictionaryEntry] = field(default_factory=list)  # In game, not in patch
    needs_translation_entries: list[DictionaryEntry] = field(default_factory=list)  # No RU anywhere
    mismatched_entries: list[tuple[DictionaryEntry, str, str]] = field(default_factory=list)  # (entry, patch_ru, fork_ru)
    fork_entries: dict[str, DictionaryEntry] = field(default_factory=dict)  # EN -> fork entry

    # Per-category breakdown
    by_category: dict[str, dict[str, int]] = field(default_factory=dict)


_TS_RECORD_RE = re.compile(
    r"(\w+):\s*Record\s*<\s*string\s*,\s*string\s*>\s*=\s*\{"
)


def _load_ts_record(path: Path, const_name: str) -> dict[str, str]:
    """Read a pob-redux .ts Record into an EN -> RU dict."""
    text = path.read_text(encoding="utf-8")
    m = re.search(
        re.escape(const_name) + r":\s*Record\s*<\s*string\s*,\s*string\s*>\s*=\s*\{",
        text,
    )
    if not m:
        return {}
    body = extract_brace_body(text, m.end() - 1)
    return dict(parse_kv_pairs(body))


def _ts_specs(game: str) -> list[tuple[str, str, str]]:
    """Return (category, filename, const_name) specs for a given game."""
    specs: dict[str, list[tuple[str, str, str]]] = {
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
        return specs["poe1"] + specs["poe2"]
    return specs.get(game, specs["poe2"])


def _load_patch_records(lib_dir: Path, game: str) -> tuple[dict[str, dict[str, str]], int]:
    """Load all .ts patch records for a game. Returns (records, total_count)."""
    records: dict[str, dict[str, str]] = {}
    total = 0
    for category, filename, const_name in _ts_specs(game):
        ts_path = lib_dir / filename
        record: dict[str, str] = {}
        if ts_path.is_file():
            record = _load_ts_record(ts_path, const_name)
        records[category] = record
        total += len(record)
    return records, total


def compare(
    dictionary: MasterDictionary,
    lib_dir: Path | str,
    game: str = "poe2",
) -> CompareReport:
    """Compare dictionary entries against pob-redux .ts files.

    Entries present in the dictionary but missing (or differing) in the patch
    are reported so they can be added/updated.

    Args:
        dictionary: MasterDictionary instance to compare.
        lib_dir: Path to pob-redux src/lib directory.
        game: Game filter (poe1, poe2, both).

    Raises:
        ValueError: If dictionary is not a MasterDictionary instance, lib_dir
            does not exist, or game is not a valid game identifier.
    """
    # Validate inputs
    if not isinstance(dictionary, MasterDictionary):
        raise ValueError(f"dictionary must be a MasterDictionary instance, got {type(dictionary).__name__}")

    lib_dir = Path(lib_dir)
    if not lib_dir.is_dir():
        raise ValueError(f"pob-redux src/lib directory not found: {lib_dir}")

    if game not in ("poe1", "poe2", "both"):
        raise ValueError(f"Invalid game: {game}. Must be one of: poe1, poe2, both")

    patch_records, patch_total = _load_patch_records(lib_dir, game)

    missing: list[DictionaryEntry] = []
    mismatched: list[tuple[DictionaryEntry, str]] = []
    by_category: dict[str, dict[str, int]] = {}

    for entry in dictionary.entries:
        if game != "both" and entry.game not in (game, "both"):
            continue
        category = entry.category
        by_category.setdefault(category, {"dictionary": 0, "patch": 0, "missing": 0})
        by_category[category]["dictionary"] += 1

        patch_ru = patch_records.get(category, {}).get(entry.en)
        if patch_ru is None:
            missing.append(entry)
            by_category[category]["missing"] += 1
        elif patch_ru != entry.ru:
            mismatched.append((entry, patch_ru))

    for category, record in patch_records.items():
        by_category.setdefault(category, {"dictionary": 0, "patch": 0, "missing": 0})
        by_category[category]["patch"] = len(record)

    return CompareReport(
        dictionary_total=sum(v["dictionary"] for v in by_category.values()),
        patch_total=patch_total,
        missing_in_patch=missing,
        mismatched=mismatched,
        by_category=by_category,
    )


def compare_three_way(
    game_entries: list[DictionaryEntry],
    lib_dir: Path | str,
    fork_entries: list[DictionaryEntry] | None = None,
    game: str = "poe2",
) -> ThreeWayReport:
    """Three-way comparison: game exports vs pob-redux .ts vs fork Lua sources.

    This implements the core architecture:

    1. **Game exports** (PyPoE/RePoE) provide the complete list of EN strings
       that need translation.
    2. **pob-redux .ts** files show what's already translated.
    3. **Fork Lua** files provide reference translations for gap-filling.

    Args:
        game_entries: DictionaryEntry list from game export parsing (the
            authoritative EN string list).
        lib_dir: Path to pob-redux src/lib directory.
        fork_entries: Optional list of DictionaryEntry from fork Lua sources
            (used as reference translations).
        game: Game identifier filter (poe1, poe2, both).

    Returns:
        ThreeWayReport with coverage statistics and detailed lists.
    """
    lib_dir = Path(lib_dir)

    # Validate inputs
    if not isinstance(game_entries, list):
        raise ValueError(f"game_entries must be a list, got {type(game_entries).__name__}")
    for i, entry in enumerate(game_entries):
        if not isinstance(entry, DictionaryEntry):
            raise ValueError(
                f"game_entries[{i}] must be a DictionaryEntry, got {type(entry).__name__}"
            )
    if fork_entries is not None:
        if not isinstance(fork_entries, list):
            raise ValueError(
                f"fork_entries must be a list or None, got {type(fork_entries).__name__}"
            )
        for i, entry in enumerate(fork_entries):
            if not isinstance(entry, DictionaryEntry):
                raise ValueError(
                    f"fork_entries[{i}] must be a DictionaryEntry, got {type(entry).__name__}"
                )
    if game not in ("poe1", "poe2", "both"):
        raise ValueError(f"Invalid game: {game}. Must be one of: poe1, poe2, both")

    # Load pob-redux .ts records based on game filter
    patch_records, patch_total = _load_patch_records(lib_dir, game)

    # Build fork lookup: (en, category) -> DictionaryEntry
    fork_lookup: dict[tuple[str, str], DictionaryEntry] = {}
    fork_total = 0
    if fork_entries:
        for fe in fork_entries:
            if game != "both" and fe.game not in (game, "both"):
                continue
            fork_lookup[(fe.en, fe.category)] = fe
            fork_total += 1

    # Process game entries
    missing_entries: list[DictionaryEntry] = []
    needs_translation_entries: list[DictionaryEntry] = []
    mismatched_entries: list[tuple[DictionaryEntry, str, str]] = []
    translated_in_patch = 0
    has_fork_translation = 0
    needs_translation = 0
    patch_vs_fork_mismatched = 0

    by_category: dict[str, dict[str, int]] = {}

    for ge in game_entries:
        if game != "both" and ge.game not in (game, "both"):
            continue

        category = ge.category
        by_category.setdefault(
            category,
            {"game": 0, "patch": 0, "missing": 0, "fork": 0, "needs_translation": 0},
        )
        by_category[category]["game"] += 1

        # Check patch
        patch_record = patch_records.get(category, {})
        patch_ru = patch_record.get(ge.en)

        # Check fork
        fork_entry = fork_lookup.get((ge.en, ge.category))
        fork_ru = fork_entry.ru if fork_entry else None

        if patch_ru is not None:
            translated_in_patch += 1
            by_category[category]["patch"] += 1

            # Check mismatch between patch and fork
            if fork_ru is not None and patch_ru != fork_ru:
                patch_vs_fork_mismatched += 1
                mismatched_entries.append((ge, patch_ru, fork_ru))
        else:
            missing_entries.append(ge)
            by_category[category]["missing"] += 1

        # Check fork translation availability
        if fork_ru:
            has_fork_translation += 1
            by_category[category]["fork"] += 1

        # Determine if needs translation (no RU anywhere)
        if not patch_ru and not fork_ru:
            needs_translation += 1
            needs_translation_entries.append(ge)
            by_category[category]["needs_translation"] += 1

    # Fill patch totals per category
    for category, record in patch_records.items():
        by_category.setdefault(
            category,
            {"game": 0, "patch": 0, "missing": 0, "fork": 0, "needs_translation": 0},
        )
        by_category[category]["patch"] = len(record)

    return ThreeWayReport(
        game_total=sum(v["game"] for v in by_category.values()),
        patch_total=patch_total,
        fork_total=fork_total,
        translated_in_patch=translated_in_patch,
        missing_in_patch=len(missing_entries),
        has_fork_translation=has_fork_translation,
        needs_translation=needs_translation,
        patch_vs_fork_mismatched=patch_vs_fork_mismatched,
        missing_entries=missing_entries,
        needs_translation_entries=needs_translation_entries,
        mismatched_entries=mismatched_entries,
        fork_entries=fork_lookup,
        by_category=by_category,
    )


def merge_game_and_forks(
    game_entries: list[DictionaryEntry],
    fork_entries: list[DictionaryEntry],
    game: str = "poe2",
) -> MasterDictionary:
    """Merge game exports with fork translations into a MasterDictionary.

    Game entries provide the authoritative EN list. Fork entries provide
    reference RU translations where available. Entries without any RU
    are marked ``needs-translation``.

    Args:
        game_entries: DictionaryEntry list from game export parsing.
        fork_entries: DictionaryEntry list from fork Lua parsing.
        game: Game identifier filter (poe1, poe2, both).

    Returns:
        Populated MasterDictionary ready for export.
    """
    # Build fork lookup keyed by (en, category) to distinguish PoE1 vs PoE2
    fork_lookup: dict[tuple[str, str], DictionaryEntry] = {}
    for fe in fork_entries:
        if game != "both" and fe.game not in (game, "both"):
            continue
        fork_lookup[(fe.en, fe.category)] = fe

    dictionary = MasterDictionary()
    for ge in game_entries:
        if game != "both" and ge.game not in (game, "both"):
            continue

        # Try to get RU from fork
        fork_entry = fork_lookup.get((ge.en, ge.category))
        ru = fork_entry.ru if fork_entry else ""

        # Determine status
        if ru:
            status = "candidate"  # Has fork translation, needs review
        else:
            status = "needs-translation"  # No translation anywhere

        # Use fork's color_codes if available
        color_codes = (
            fork_entry.color_codes if fork_entry else ge.color_codes
        )

        entry = DictionaryEntry(
            en=ge.en,
            ru=ru,
            category=ge.category,
            source=fork_entry.source if fork_entry else ge.source,
            game=ge.game,
            status=status,
            color_codes=color_codes,
        )
        dictionary.add(entry)

    return dictionary
