"""Тесты для core/game_export.py с моком subprocess."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from translation_app.core.dictionary import MasterDictionary
from translation_app.core.game_export import GameDataExporter, EXPORT_SCRIPTS, EXPORT_CATEGORY


def test_game_export_list_available_scripts(tmp_path):
    """Скрипты, которых нет на диске, не должны быть в списке."""
    exporter = GameDataExporter(extractor_root=tmp_path)
    assert exporter.list_available_scripts() == []


def test_game_export_script_not_found(tmp_path):
    exporter = GameDataExporter(extractor_root=tmp_path)
    with pytest.raises(FileNotFoundError):
        exporter._script_path("mods")


def test_game_export_run_export_failure(tmp_path):
    """Неверный выходной код скрипта должен вызывать RuntimeError."""
    # Создаем фальшивый скрипт, который выходит с ошибкой
    script = tmp_path / "export_mods_ru.py"
    script.write_text("import sys; sys.exit(1)", encoding="utf-8")

    exporter = GameDataExporter(extractor_root=tmp_path)
    with pytest.raises(RuntimeError, match="failed"):
        exporter.run_export("mods", tmp_path / "output")


def test_game_export_import_json_list(tmp_path):
    """Импорт JSON в виде списка объектов."""
    json_path = tmp_path / "mods.json"
    json_path.write_text(
        '[{"en": "Life", "ru": "Здоровье"}, {"en": "Mana", "ru": "Мана"}]',
        encoding="utf-8",
    )

    exporter = GameDataExporter(extractor_root=tmp_path)
    d = MasterDictionary()
    added, updated = exporter.import_json_export(
        json_path, category="mod", source="test", game="poe2", status="candidate", dictionary=d
    )
    assert added == 2
    assert updated == 0
    assert len(d.entries) == 2


def test_game_export_import_json_dict(tmp_path):
    """Импорт JSON в виде словаря."""
    json_path = tmp_path / "stats.json"
    json_path.write_text('{"Fire Resistance": "Сопротивление огню"}', encoding="utf-8")

    exporter = GameDataExporter(extractor_root=tmp_path)
    d = MasterDictionary()
    added, updated = exporter.import_json_export(
        json_path, category="stat", source="test", game="poe2", status="candidate", dictionary=d
    )
    assert added == 1
    assert d.entries[0].en == "Fire Resistance"
    assert d.entries[0].ru == "Сопротивление огню"


def test_game_export_export_category_mapping():
    """Проверка сопоставления экспортов с категориями."""
    assert EXPORT_CATEGORY["mods"] == "mod"
    assert EXPORT_CATEGORY["ui"] == "ui"
    assert EXPORT_CATEGORY["buffs"] == "stat"
    assert EXPORT_CATEGORY["base_items"] == "item"


def test_game_export_run_export_success(tmp_path):
    """Успешный запуск экспорта должен создавать JSON и возвращать путь."""
    # Создаем фальшивый скрипт, который создает JSON output
    script = tmp_path / "export_mods_ru.py"
    script.write_text(
        'import json, sys\n'
        'out = sys.argv[sys.argv.index("--output") + 1]\n'
        'json.dump([{"en": "Life", "ru": "Здоровье"}], open(out + "/mods.json", "w"))\n',
        encoding="utf-8",
    )

    exporter = GameDataExporter(extractor_root=tmp_path)
    output_dir = tmp_path / "output"
    result = exporter.run_export("mods", output_dir)
    assert result.name == "mods.json"
    assert result.is_file()
    data = json.loads(result.read_text(encoding="utf-8"))
    assert data[0]["en"] == "Life"
    assert data[0]["ru"] == "Здоровье"
