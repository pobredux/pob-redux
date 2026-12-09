"""Тесты для core/exporter.py: генерация .ts / JSON и бэкапы."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from translation_app.core.dictionary import MasterDictionary
from translation_app.core.exporter import export_all, export_json, export_ts, ensure_backup


def _make_dictionary() -> MasterDictionary:
    d = MasterDictionary()
    d.import_pairs(
        [
            ("Increased Maximum Life", "Увеличение максимума здоровья"),
            ("Added Fire Damage", "Добавлен урон от огня"),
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


def test_export_ts_writes_files(tmp_path):
    d = _make_dictionary()
    written = export_ts(d, tmp_path, category=None, make_backup=False)
    assert "mod" in written and "tree" in written
    mod_path = Path(written["mod"])
    tree_path = Path(written["tree"])
    assert mod_path.is_file()
    assert tree_path.is_file()

    mod_text = mod_path.read_text(encoding="utf-8")
    assert 'const POE2_MOD_EXACT: Record<string, string> = {' in mod_text
    assert '"Increased Maximum Life": "Увеличение максимума здоровья",' in mod_text
    assert '"Added Fire Damage": "Добавлен урон от огня",' in mod_text
    assert "// 2 entries" in mod_text

    tree_text = tree_path.read_text(encoding="utf-8")
    assert 'const POE2_TREE_NODE_TRANSLATIONS: Record<string, string> = {' in tree_text
    assert '"Life": "Здоровье",' in tree_text
    assert "// 2 entries" in tree_text


def test_export_ts_category_filter(tmp_path):
    d = _make_dictionary()
    written = export_ts(d, tmp_path, category="mod", make_backup=False)
    assert "mod" in written
    assert "tree" not in written


def test_export_ts_creates_backup(tmp_path):
    d = _make_dictionary()
    target = tmp_path / "poe2-mod-translations.ts"
    target.write_text("// original content", encoding="utf-8")
    backup = ensure_backup(target)
    assert backup is not None
    assert backup.is_file()
    assert backup.read_text(encoding="utf-8") == "// original content"
    assert backup.parent.name == "backups"


def test_export_ts_no_backup_when_missing(tmp_path):
    target = tmp_path / "nonexistent.ts"
    assert ensure_backup(target) is None


def test_export_json(tmp_path):
    d = _make_dictionary()
    out = export_json(d, tmp_path / "master_dictionary.json")
    assert out.is_file()
    payload = json.loads(out.read_text(encoding="utf-8"))
    assert payload["version"] == "1.0"
    assert payload["game"] == "poe2"
    assert len(payload["entries"]) == 4
    assert payload["entries"][0]["en"] == "Increased Maximum Life"


def test_export_all(tmp_path):
    d = _make_dictionary()
    # Сначала создаём целевые .ts файлы, чтобы при экспорте появились бэкапы
    (tmp_path / "poe2-mod-translations.ts").write_text("// original mod", encoding="utf-8")
    (tmp_path / "poe2-tree-translations.ts").write_text("// original tree", encoding="utf-8")
    summary = export_all(d, tmp_path, data_dir=tmp_path)
    assert "ts" in summary
    assert "mod" in summary["ts"]
    assert "tree" in summary["ts"]
    assert summary["json"] is not None
    assert Path(summary["json"]).is_file()
    # backups dir created because target files existed
    assert (tmp_path / "backups").is_dir()
