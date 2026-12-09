"""Core dictionary layer: MasterDictionary storage, search, merge, export."""

from __future__ import annotations

import json
import re
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Iterable

CATEGORIES = ("mod", "tree", "gem", "item", "ui", "stat")
GAMES = ("poe1", "poe2", "both")
STATUSES = ("verified", "candidate", "needs-review", "needs-translation")

# Version of the master_dictionary.json file format (not pob-redux version).
DICTIONARY_FORMAT_VERSION = "1.0"

# Colour codes such as ^xRRGGBB and ^N that appear in PoE mod lines.
COLOR_CODE_RE = re.compile(r"\^x[0-9A-Fa-f]{6}|\^N")


class DictionaryEntry:
    """A single translation record."""

    def __init__(
        self,
        en: str,
        ru: str,
        category: str = "mod",
        source: str = "",
        game: str = "poe2",
        status: str = "verified",
        color_codes: bool = False,
    ):
        self.en = en
        self.ru = ru
        self.category = category
        self.source = source
        self.game = game
        self.status = status
        self.color_codes = bool(color_codes)

    def to_dict(self) -> dict[str, Any]:
        return {
            "en": self.en,
            "ru": self.ru,
            "category": self.category,
            "source": self.source,
            "game": self.game,
            "status": self.status,
            "color_codes": self.color_codes,
        }

    @classmethod
    def from_dict(cls, data: dict[str, Any]) -> "DictionaryEntry":
        return cls(
            en=str(data.get("en", "")),
            ru=str(data.get("ru", "")),
            category=str(data.get("category", "mod")),
            source=str(data.get("source", "")),
            game=str(data.get("game", "poe2")),
            status=str(data.get("status", "verified")),
            color_codes=bool(data.get("color_codes", False)),
        )

    def __eq__(self, other: object) -> bool:
        if not isinstance(other, DictionaryEntry):
            return NotImplemented
        return self.to_dict() == other.to_dict()

    def __hash__(self) -> int:
        return hash(
            (
                self.en,
                self.ru,
                self.category,
                self.source,
                self.game,
                self.status,
                self.color_codes,
            )
        )

    def __repr__(self) -> str:
        return (
            f"DictionaryEntry(en={self.en!r}, ru={self.ru!r}, "
            f"cat={self.category}, game={self.game})"
        )


class MasterDictionary:
    """Main in-memory dictionary with persistence to master_dictionary.json."""

    def __init__(self, data_path: Path | str | None = None):
        self.data_path = Path(data_path) if data_path else None
        self.entries: list[DictionaryEntry] = []
        self._index: dict[tuple[str, str], int] = {}  # (en, category) -> index
        self.version = DICTIONARY_FORMAT_VERSION
        self.game = "poe2"
        self.updated: str | None = None
        # Versions for compatibility tracking:
        #  pob_redux_version — version of pob-redux this dictionary targets
        #  poe_version / poe2_version — game client engine versions
        self.pob_redux_version: str | None = None
        self.poe_version: str | None = None
        self.poe2_version: str | None = None

    # ------------------------------------------------------------------ #
    # Loading / saving
    # ------------------------------------------------------------------ #
    def load(self, path: Path | str | None = None) -> int:
        target = Path(path) if path else self.data_path
        if target is None:
            raise ValueError("No data path configured")
        if not target.is_file():
            return 0
        with target.open("r", encoding="utf-8") as fh:
            payload = json.load(fh)
        self.version = str(payload.get("version", DICTIONARY_FORMAT_VERSION))
        self.game = str(payload.get("game", "poe2"))
        self.updated = payload.get("updated")
        self.pob_redux_version = payload.get("pob_redux_version")
        self.poe_version = payload.get("poe_version")
        self.poe2_version = payload.get("poe2_version")
        self.entries = [DictionaryEntry.from_dict(e) for e in payload.get("entries", [])]
        self._rebuild_index()
        return len(self.entries)

    def _rebuild_index(self) -> None:
        """Rebuild the (en, category) -> index lookup table."""
        self._index = {}
        for i, e in enumerate(self.entries):
            self._index[(e.en, e.category)] = i

    def save(self, path: Path | str | None = None) -> None:
        target = Path(path) if path else self.data_path
        if target is None:
            raise ValueError("No data path configured")
        target.parent.mkdir(parents=True, exist_ok=True)
        self.updated = datetime.now(timezone.utc).isoformat()
        payload = {
            "version": self.version,
            "game": self.game,
            "updated": self.updated,
            "pob_redux_version": self.pob_redux_version,
            "poe_version": self.poe_version,
            "poe2_version": self.poe2_version,
            "entries": [e.to_dict() for e in self.entries],
        }
        with target.open("w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False, indent=2)

    # ------------------------------------------------------------------ #
    # Snapshot / rollback
    # ------------------------------------------------------------------ #
    def snapshot(self, label: str | None = None) -> str:
        """Create a timestamped snapshot of the current dictionary state.

        Returns the path to the snapshot file.
        """
        stamp = datetime.now(timezone.utc).strftime("%Y%m%d_%H%M%S")
        snap_name = f"snapshot_{stamp}{'_' + label if label else ''}.json"
        snap_path = self.data_path.parent / "snapshots" / snap_name
        snap_path.parent.mkdir(parents=True, exist_ok=True)
        payload = {
            "version": self.version,
            "game": self.game,
            "updated": self.updated,
            "pob_redux_version": self.pob_redux_version,
            "poe_version": self.poe_version,
            "poe2_version": self.poe2_version,
            "label": label,
            "entries": [e.to_dict() for e in self.entries],
        }
        with snap_path.open("w", encoding="utf-8") as fh:
            json.dump(payload, fh, ensure_ascii=False, indent=2)
        return str(snap_path)

    def restore(self, snapshot_path: Path | str) -> int:
        """Restore dictionary from a snapshot file.

        Returns the number of entries restored.
        """
        snap_path = Path(snapshot_path)
        if not snap_path.is_file():
            raise FileNotFoundError(f"Snapshot not found: {snap_path}")
        with snap_path.open("r", encoding="utf-8") as fh:
            payload = json.load(fh)
        self.version = str(payload.get("version", DICTIONARY_FORMAT_VERSION))
        self.game = str(payload.get("game", "poe2"))
        self.updated = payload.get("updated")
        self.pob_redux_version = payload.get("pob_redux_version")
        self.poe_version = payload.get("poe_version")
        self.poe2_version = payload.get("poe2_version")
        self.entries = [DictionaryEntry.from_dict(e) for e in payload.get("entries", [])]
        self._rebuild_index()
        return len(self.entries)

    def list_snapshots(self) -> list[Path]:
        """List available snapshot files, newest first."""
        snap_dir = self.data_path.parent / "snapshots"
        if not snap_dir.is_dir():
            return []
        return sorted(snap_dir.glob("snapshot_*.json"), key=lambda p: p.stat().st_mtime, reverse=True)

    def _rebuild_index(self) -> None:
        """Rebuild the (en, category) -> index lookup table."""
        self._index = {}
        for i, e in enumerate(self.entries):
            self._index[(e.en, e.category)] = i

    # ------------------------------------------------------------------ #
    # Mutations
    # ------------------------------------------------------------------ #
    def add(self, entry: DictionaryEntry, merge_duplicates: bool = True) -> bool:
        """Add an entry. Returns True if a new entry was appended.

        When merge_duplicates is True, an existing entry with the same
        (en, category) is updated instead of duplicated.
        """
        if not entry.en or not entry.en.strip():
            raise ValueError("Entry 'en' cannot be empty")
        if entry.category not in CATEGORIES:
            raise ValueError(f"Invalid category: {entry.category}")
        if entry.game not in GAMES:
            raise ValueError(f"Invalid game: {entry.game}")
        if entry.status not in STATUSES:
            raise ValueError(f"Invalid status: {entry.status}")
        if merge_duplicates:
            key = (entry.en, entry.category)
            if key in self._index:
                idx = self._index[key]
                existing = self.entries[idx]
                existing.ru = entry.ru
                existing.source = entry.source or existing.source
                existing.status = entry.status
                existing.color_codes = entry.color_codes
                if entry.game:
                    existing.game = entry.game
                return False
        self.entries.append(entry)
        self._index[(entry.en, entry.category)] = len(self.entries) - 1
        return True

    def remove(self, en: str, category: str = "mod") -> bool:
        for i, e in enumerate(self.entries):
            if e.en == en and e.category == category:
                del self.entries[i]
                return True
        return False

    def find(self, en: str, category: str | None = None) -> list[DictionaryEntry]:
        return [
            e
            for e in self.entries
            if e.en == en and (category is None or e.category == category)
        ]

    def search(self, query: str) -> list[DictionaryEntry]:
        q = query.lower()
        return [
            e for e in self.entries if q in e.en.lower() or q in e.ru.lower()
        ]

    # ------------------------------------------------------------------ #
    # Merge / import
    # ------------------------------------------------------------------ #
    def merge(self, other: "MasterDictionary") -> tuple[int, int]:
        """Merge another dictionary into this one.

        Returns (added, updated) counts.
        """
        added = 0
        updated = 0
        for entry in other.entries:
            if self.add(entry, merge_duplicates=True):
                added += 1
            else:
                updated += 1
        return added, updated

    def import_pairs(
        self,
        pairs: Iterable[tuple[str, str]],
        category: str,
        source: str,
        game: str = "poe2",
        status: str = "verified",
    ) -> tuple[int, int]:
        """Import (en, ru) pairs into the dictionary.

        Returns (added, updated) counts.
        """
        added = 0
        updated = 0
        for en, ru in pairs:
            entry = DictionaryEntry(
                en=en,
                ru=ru,
                category=category,
                source=source,
                game=game,
                status=status,
                color_codes=bool(COLOR_CODE_RE.search(en) or COLOR_CODE_RE.search(ru)),
            )
            if self.add(entry, merge_duplicates=True):
                added += 1
            else:
                updated += 1
        return added, updated

    # ------------------------------------------------------------------ #
    # Export to TypeScript (pob-redux format)
    # ------------------------------------------------------------------ #
    @staticmethod
    def _ts_literal(value: str) -> str:
        return value.replace("\\", "\\\\").replace('"', '\\"')

    def export_ts(
        self,
        category: str,
        const_name: str,
        game: str | None = None,
        header_comment: str | None = None,
        statuses: tuple[str, ...] | None = None,
    ) -> str:
        """Generate a TypeScript Record<string, string> block for a category.

        Args:
            statuses: If not None, only entries with a status in this tuple
                are included. If None, all entries are included.
        """
        lines: list[str] = []
        if header_comment:
            lines.append(header_comment)
        lines.append(f"const {const_name}: Record<string, string> = {{")
        count = 0
        for e in self.entries:
            if e.category != category:
                continue
            if game is not None and e.game not in (game, "both"):
                continue
            if statuses is not None and e.status not in statuses:
                continue
            en = self._ts_literal(e.en)
            ru = self._ts_literal(e.ru)
            lines.append(f'  "{en}": "{ru}",')
            count += 1
        lines.append("};")
        lines.append("")
        lines.append(f"// {count} entries")
        return "\n".join(lines)

    def export_json(self) -> dict[str, Any]:
        return {
            "version": self.version,
            "game": self.game,
            "updated": self.updated,
            "pob_redux_version": self.pob_redux_version,
            "poe_version": self.poe_version,
            "poe2_version": self.poe2_version,
            "entries": [e.to_dict() for e in self.entries],
        }

    def entries_by_category(self, category: str) -> list[DictionaryEntry]:
        return [e for e in self.entries if e.category == category]

    def count_by_category(self) -> dict[str, int]:
        counts: dict[str, int] = {c: 0 for c in CATEGORIES}
        for e in self.entries:
            counts[e.category] = counts.get(e.category, 0) + 1
        return counts

    # ------------------------------------------------------------------ #
    # Version compatibility
    # ------------------------------------------------------------------ #
    @staticmethod
    def _parse_version(version: str | None) -> tuple[int, ...] | None:
        """Parse a semver-like version string into a tuple of ints.

        Returns None if the version is missing or unparseable.
        """
        if not version:
            return None
        try:
            parts = []
            for part in version.strip().split("."):
                # Take only the leading digits of each segment (e.g. "0.8.18-beta" -> 0,8,18)
                digits = "".join(c for c in part if c.isdigit())
                parts.append(int(digits) if digits else 0)
            return tuple(parts)
        except (ValueError, AttributeError):
            return None

    @classmethod
    def _version_lt(cls, a: str | None, b: str | None) -> bool:
        """Return True if version a < version b (or a is missing and b is present)."""
        ta = cls._parse_version(a)
        tb = cls._parse_version(b)
        if ta is None or tb is None:
            return ta is None and tb is not None
        return ta < tb

    def check_version_compatibility(
        self,
        current_pob_redux_version: str,
        current_poe_version: str | None = None,
        current_poe2_version: str | None = None,
    ) -> dict[str, object]:
        """Check whether this dictionary is compatible with the given versions.

        Compares the versions stored in the dictionary (pob_redux_version,
        poe_version, poe2_version) against the currently running versions and
        returns a compatibility report.

        Args:
            current_pob_redux_version: Version of the pob-redux application
                currently in use (e.g. "0.8.18").
            current_poe_version: Version of the PoE game client engine.
            current_poe2_version: Version of the PoE2 game client engine.

        Returns:
            A dict with keys:
                - compatible: bool — whether all versions match or are unknown
                - warnings: list[str] — human-readable warning messages
                - mismatches: dict[str, tuple[str|None, str|None]] — field ->
                  (stored, current) for each mismatched field
        """
        warnings: list[str] = []
        mismatches: dict[str, tuple[str | None, str | None]] = {}

        # pob-redux version
        if self.pob_redux_version is not None:
            if self._version_lt(self.pob_redux_version, current_pob_redux_version):
                warnings.append(
                    f"Dictionary was created with pob-redux {self.pob_redux_version}, "
                    f"but current pob-redux is {current_pob_redux_version}. "
                    f"Consider re-importing translations."
                )
                mismatches["pob_redux_version"] = (
                    self.pob_redux_version,
                    current_pob_redux_version,
                )
            elif self.pob_redux_version != current_pob_redux_version:
                mismatches["pob_redux_version"] = (
                    self.pob_redux_version,
                    current_pob_redux_version,
                )

        # PoE engine version
        if self.poe_version is not None and current_poe_version is not None:
            if self.poe_version != current_poe_version:
                warnings.append(
                    f"Dictionary targets PoE engine {self.poe_version}, "
                    f"but current engine is {current_poe_version}."
                )
                mismatches["poe_version"] = (self.poe_version, current_poe_version)

        # PoE2 engine version
        if self.poe2_version is not None and current_poe2_version is not None:
            if self.poe2_version != current_poe2_version:
                warnings.append(
                    f"Dictionary targets PoE2 engine {self.poe2_version}, "
                    f"but current engine is {current_poe2_version}."
                )
                mismatches["poe2_version"] = (self.poe2_version, current_poe2_version)

        return {
            "compatible": len(warnings) == 0,
            "warnings": warnings,
            "mismatches": mismatches,
        }

    def set_game_versions(
        self,
        poe_version: str | None = None,
        poe2_version: str | None = None,
    ) -> None:
        """Record the game client engine versions this dictionary targets."""
        if poe_version is not None:
            self.poe_version = poe_version
        if poe2_version is not None:
            self.poe2_version = poe2_version

    def __len__(self) -> int:
        return len(self.entries)

    def __len__(self) -> int:
        return len(self.entries)

    def __iter__(self) -> Iterable[DictionaryEntry]:
        return iter(self.entries)
