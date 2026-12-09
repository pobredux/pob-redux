"""Glossary generation and management for PoE translation terms."""

from __future__ import annotations

import json
import re
from pathlib import Path
from typing import Optional

from .dictionary import COLOR_CODE_RE, MasterDictionary

# Common PoE term patterns worth extracting into the glossary
TERM_PATTERNS: list[re.Pattern] = [
    re.compile(r"\b(Life|Mana|Energy Shield)\b", re.IGNORECASE),
    re.compile(r"\b(Maximum|Increased|Reduced|Added|To)\b", re.IGNORECASE),
    re.compile(r"\b(Resistance|Resistances)\b", re.IGNORECASE),
    re.compile(r"\b(Damage|Physical|Fire|Cold|Lightning|Chaos)\b", re.IGNORECASE),
    re.compile(r"\b(Speed|Duration|Chance|Rating)\b", re.IGNORECASE),
    re.compile(r"\b(Armour|Evasion|Energy Shield)\b", re.IGNORECASE),
    re.compile(r"\b(Critical|Critical Strike|Critical Damage)\b", re.IGNORECASE),
    re.compile(r"\b(Regeneration|Recovery)\b", re.IGNORECASE),
    re.compile(r"\b(Charge|Charges)\b", re.IGNORECASE),
]

# Pob-redux message key prefix used in messages/pob/*.json
POB_MESSAGE_PREFIX = "pob_calc_"


def _pob_key_to_term(key: str) -> str:
    """Convert a pob-redux message key like ``pob_calc_armour`` to a readable term ``Armour``."""
    if key.startswith(POB_MESSAGE_PREFIX):
        key = key[len(POB_MESSAGE_PREFIX):]
    # Replace underscores with spaces, title-case
    return key.replace("_", " ").strip().title()


def import_pobredux_messages(
    pob_redux_root: Path | str,
    locale: str = "ru",
) -> dict[str, str]:
    """Import pob-redux UI message translations into a glossary dict.

    Reads ``messages/pob/<locale>.json`` from the pob-redux root and converts
    message keys like ``pob_calc_armour`` -> ``Armour`` with their Russian
    translations. Returns an ``EN -> RU`` mapping suitable for use as a
    glossary.

    Args:
        pob_redux_root: Path to the pob-redux repository root.
        locale: Locale code (default ``"ru"``).

    Returns:
        A dict mapping English terms to Russian translations.
    """
    root = Path(pob_redux_root)
    msg_path = root / "messages" / "pob" / f"{locale}.json"
    if not msg_path.is_file():
        return {}

    data = json.loads(msg_path.read_text(encoding="utf-8"))
    glossary: dict[str, str] = {}
    for key, value in data.items():
        if not isinstance(value, str) or not value:
            continue
        term = _pob_key_to_term(key)
        if term:
            glossary[term] = value
    return glossary


def extract_terms(en_text: str) -> list[str]:
    """Extract candidate glossary terms from an English string."""
    terms: set[str] = set()
    for pattern in TERM_PATTERNS:
        for match in pattern.finditer(en_text):
            term = match.group(0).strip()
            if term:
                terms.add(term)
    # Also strip colour codes and numeric ranges for cleaner terms
    cleaned: set[str] = set()
    for term in terms:
        clean = COLOR_CODE_RE.sub("", term).strip()
        clean = re.sub(r"\(\d+(?:-\d+)?\)", "", clean).strip()
        if clean:
            cleaned.add(clean)
    return sorted(cleaned)


def generate_glossary(dictionary: MasterDictionary) -> dict[str, str]:
    """Generate a glossary dict (EN -> RU) from all dictionary entries.

    Priority: verified status first, then shorter English source (base terms
    are usually shorter than full modifier lines).
    """
    glossary: dict[str, str] = {}
    # Sort: verified first, then by length of en (shorter = base term)
    sorted_entries = sorted(
        dictionary.entries,
        key=lambda e: (e.status != "verified", len(e.en), e.en),
    )
    for entry in sorted_entries:
        if not entry.ru:
            continue
        terms = extract_terms(entry.en)
        for term in terms:
            if term not in glossary:
                glossary[term] = entry.ru
    return glossary


def save_glossary(glossary: dict[str, str], output_path: Path | str) -> Path:
    """Save glossary to a JSON file."""
    output_path = Path(output_path)
    output_path.parent.mkdir(parents=True, exist_ok=True)
    payload = {
        "version": "1.0",
        "terms": dict(sorted(glossary.items())),
        "count": len(glossary),
    }
    output_path.write_text(
        json.dumps(payload, ensure_ascii=False, indent=2), encoding="utf-8"
    )
    return output_path


def load_glossary(path: Path | str) -> dict[str, str]:
    """Load glossary from a JSON file."""
    path = Path(path)
    if not path.is_file():
        return {}
    data = json.loads(path.read_text(encoding="utf-8"))
    terms = data.get("terms", data) if isinstance(data, dict) else {}
    return {str(k): str(v) for k, v in terms.items()}
