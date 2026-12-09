"""Game data export via PyPoE/RePoE (PoE2-Localization-Extractor scripts)."""

from __future__ import annotations

import importlib.util
import json
import subprocess
import sys
from pathlib import Path
from typing import Optional

from .dictionary import COLOR_CODE_RE, DictionaryEntry, MasterDictionary

# Known export scripts in PoE2-Localization-Extractor
EXPORT_SCRIPTS: dict[str, str] = {
    "mods": "export_mods_ru.py",
    "ui": "export_ui_ru.py",
    "buffs": "export_buffs_ru.py",
    "base_items": "export_base_items_ru.py",
    "misc": "export_misc_ru.py",
    "uniques": "export_uniques_ru.py",
    "stat_translations": "export_stat_translations_ru.py",
}

# Mapping export script -> dictionary category
EXPORT_CATEGORY: dict[str, str] = {
    "mods": "mod",
    "ui": "ui",
    "buffs": "stat",
    "base_items": "item",
    "misc": "stat",
    "uniques": "item",
    "stat_translations": "stat",
}


class GameDataExporter:
    """Runs PoE2-Localization-Extractor scripts and imports results into the dictionary."""

    def __init__(
        self,
        extractor_root: Path | str,
        game_path: Optional[Path | str] = None,
        python_exe: Optional[Path | str] = None,
    ):
        self.extractor_root = Path(extractor_root)
        self.game_path = Path(game_path) if game_path else None
        self.python_exe = Path(python_exe) if python_exe else Path(sys.executable)

    def _script_path(self, name: str) -> Path:
        filename = EXPORT_SCRIPTS.get(name, f"export_{name}_ru.py")
        path = self.extractor_root / filename
        if not path.is_file():
            raise FileNotFoundError(f"Export script not found: {path}")
        return path

    def run_export(
        self,
        name: str,
        output_dir: Path | str,
        extra_args: Optional[list[str]] = None,
    ) -> Path:
        """Run a single export script via subprocess. Returns output JSON path."""
        script = self._script_path(name)
        output_dir = Path(output_dir)
        output_dir.mkdir(parents=True, exist_ok=True)

        cmd: list[str] = [
            str(self.python_exe),
            str(script),
            "--output",
            str(output_dir),
        ]
        if self.game_path:
            cmd += ["--game", str(self.game_path)]
        if extra_args:
            cmd += extra_args

        # Run with real-time output capture
        proc = subprocess.run(
            cmd,
            cwd=str(self.extractor_root),
            capture_output=True,
            text=True,
        )
        if proc.returncode != 0:
            raise RuntimeError(
                f"Export script {name} failed (exit {proc.returncode})\n"
                f"STDOUT:\n{proc.stdout}\n"
                f"STDERR:\n{proc.stderr}"
            )

        # Find produced JSON
        json_files = list(output_dir.glob("*.json"))
        if not json_files:
            raise FileNotFoundError(f"No JSON output produced by {name} in {output_dir}")
        return json_files[0]

    def import_json_export(
        self,
        json_path: Path | str,
        category: str,
        source: str,
        game: str = "poe2",
        status: str = "candidate",
        dictionary: Optional[MasterDictionary] = None,
    ) -> tuple[int, int]:
        """Import a JSON export file into the dictionary.

        Expected JSON structure: list of {"en": ..., "ru": ...} or dict with entries.
        Returns (added, updated).
        """
        json_path = Path(json_path)
        data = json.loads(json_path.read_text(encoding="utf-8"))

        pairs: list[tuple[str, str]] = []
        if isinstance(data, list):
            for item in data:
                if isinstance(item, dict):
                    en = item.get("en") or item.get("key") or item.get("name")
                    ru = item.get("ru") or item.get("translation") or item.get("value")
                    if en and ru:
                        pairs.append((str(en), str(ru)))
        elif isinstance(data, dict):
            for key, value in data.items():
                if isinstance(value, str):
                    pairs.append((str(key), str(value)))
                elif isinstance(value, dict):
                    en = value.get("en") or key
                    ru = value.get("ru") or ""
                    if en and ru:
                        pairs.append((str(en), str(ru)))

        target = dictionary if dictionary is not None else MasterDictionary()
        added, updated = target.import_pairs(
            pairs, category=category, source=source, game=game, status=status
        )
        return added, updated

    def export_and_import(
        self,
        name: str,
        output_dir: Path | str,
        dictionary: MasterDictionary,
        game: str = "poe2",
        status: str = "candidate",
    ) -> tuple[int, int]:
        """Run export and import results into the given dictionary in one step."""
        json_path = self.run_export(name, output_dir)
        category = EXPORT_CATEGORY.get(name, "mod")
        source = f"PoE2-Localization-Extractor/{name}"
        return self.import_json_export(
            json_path, category=category, source=source, game=game, status=status
        )

    def list_available_scripts(self) -> list[str]:
        """Return names of export scripts found in the extractor root."""
        available: list[str] = []
        for name in EXPORT_SCRIPTS:
            try:
                if self._script_path(name).is_file():
                    available.append(name)
            except FileNotFoundError:
                continue
        return available
