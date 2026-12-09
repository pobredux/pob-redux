"""Интеграционные тесты для core/exporter.py: validate_pobredux и export_and_validate.

Проверяют обёртку над ``bun run check`` / ``bun run build`` через мок
``subprocess.run`` (тест быстрый и детерминированный, не требует установленного
bun или node_modules в pob-redux).
"""

from __future__ import annotations

from pathlib import Path
from unittest.mock import MagicMock, patch

import pytest

from translation_app.core.exporter import export_and_validate, validate_pobredux


def _make_proc(returncode: int, stdout: str = "", stderr: str = "") -> MagicMock:
    proc = MagicMock()
    proc.returncode = returncode
    proc.stdout = stdout
    proc.stderr = stderr
    return proc


def test_validate_pobredux_success():
    root = Path("F:/Development/Dev/pob-redux")
    with patch("translation_app.core.exporter.shutil.which", return_value="/usr/bin/bun"), \
         patch("translation_app.core.exporter.subprocess.run",
               return_value=_make_proc(0, stdout="check OK", stderr="")) as m:
        result = validate_pobredux(root, check_only=True)

    assert result["success"] is True
    assert result["returncode"] == 0
    assert result["command"] == "bun run check"
    assert "check OK" in result["stdout"]
    m.assert_called_once_with(["bun", "run", "check"], cwd=str(root), capture_output=True, text=True)


def test_validate_pobredux_failure_captured():
    root = Path("F:/Development/Dev/pob-redux")
    with patch("translation_app.core.exporter.shutil.which", return_value="/usr/bin/bun"), \
         patch("translation_app.core.exporter.subprocess.run",
               return_value=_make_proc(1, stdout="", stderr="svelte-check error")) as m:
        result = validate_pobredux(root, check_only=True)

    assert result["success"] is False
    assert result["returncode"] == 1
    assert "svelte-check error" in result["stderr"]
    m.assert_called_once()


def test_validate_pobredux_check_and_build_runs_both():
    root = Path("F:/Development/Dev/pob-redux")
    with patch("translation_app.core.exporter.shutil.which", return_value="/usr/bin/bun"), \
         patch("translation_app.core.exporter.subprocess.run",
               return_value=_make_proc(0)) as m:
        result = validate_pobredux(root, check_only=False)

    assert result["success"] is True
    assert m.call_count == 2
    calls = [c.args[0] for c in m.call_args_list]
    assert calls == [["bun", "run", "check"], ["bun", "run", "build"]]


def test_validate_pobredux_bun_not_found():
    root = Path("F:/Development/Dev/pob-redux")
    with patch("translation_app.core.exporter.shutil.which", return_value=None):
        result = validate_pobredux(root, check_only=True)

    assert result["success"] is False
    assert result["returncode"] == -1
    assert "bun executable not found" in result["stderr"]


def test_validate_pobredux_dir_not_found():
    result = validate_pobredux(Path("F:/Development/Dev/nonexistent"), check_only=True)
    assert result["success"] is False
    assert result["returncode"] == -1
    assert "Directory not found" in result["stderr"]


@patch("translation_app.core.exporter.validate_pobredux")
def test_export_and_validate_delegates(mock_validate, tmp_path):
    from translation_app.core.dictionary import MasterDictionary

    d = MasterDictionary()
    mock_validate.return_value = {"success": True, "returncode": 0, "stdout": "", "stderr": ""}

    summary = export_and_validate(
        d, tmp_path, data_dir=tmp_path, run_bun_check=True, run_bun_build=False,
    )

    mock_validate.assert_called_once()
    args, kwargs = mock_validate.call_args
    assert kwargs.get("check_only") is True
    assert "ts" in summary
    assert summary["json"] is not None
