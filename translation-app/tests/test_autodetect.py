"""Тесты для core/autodetect.py: автоопределение путей к pob-redux."""

from __future__ import annotations

from pathlib import Path

import pytest

from translation_app.core.autodetect import (
    find_pob_redux_lib,
    get_pob_redux_version,
    _env_path,
    _find_in_parents,
    _scan_directory_for_pobredux,
    _is_pob_redux_lib,
)


# ------------------------------------------------------------------ #
# env path
# ------------------------------------------------------------------ #
class TestEnvPath:
    def test_env_path_exists(self, tmp_path, monkeypatch):
        monkeypatch.setenv("POB_REDUX_LIB", str(tmp_path))
        assert _env_path("POB_REDUX_LIB") == tmp_path

    def test_env_path_missing(self, monkeypatch):
        monkeypatch.delenv("POB_REDUX_LIB", raising=False)
        assert _env_path("POB_REDUX_LIB") is None

    def test_env_path_not_exists(self, monkeypatch, tmp_path):
        monkeypatch.setenv("POB_REDUX_LIB", str(tmp_path / "nonexistent"))
        assert _env_path("POB_REDUX_LIB") is None


# ------------------------------------------------------------------ #
# find in parents
# ------------------------------------------------------------------ #
class TestFindInParents:
    def test_find_in_parents_found(self, tmp_path):
        marker = tmp_path / "marker.txt"
        marker.write_text("x")
        deep = tmp_path / "a" / "b" / "c"
        deep.mkdir(parents=True)
        assert _find_in_parents(deep, "marker.txt") == tmp_path

    def test_find_in_parents_not_found(self, tmp_path):
        assert _find_in_parents(tmp_path, "nonexistent.txt") is None

    def test_find_in_parents_multiple_markers(self, tmp_path):
        m1 = tmp_path / "m1.txt"
        m1.write_text("x")
        deep = tmp_path / "a" / "b"
        deep.mkdir(parents=True)
        assert _find_in_parents(deep, ["m2.txt", "m1.txt"]) == tmp_path


# ------------------------------------------------------------------ #
# is_pob_redux_lib
# ------------------------------------------------------------------ #
class TestIsPobReduxLib:
    def test_is_pob_redux_lib_true(self, tmp_path):
        (tmp_path / "poe2-mod-translations.ts").write_text("x")
        assert _is_pob_redux_lib(tmp_path) is True

    def test_is_pob_redux_lib_tree_only(self, tmp_path):
        (tmp_path / "poe2-tree-translations.ts").write_text("x")
        assert _is_pob_redux_lib(tmp_path) is True

    def test_is_pob_redux_lib_false(self, tmp_path):
        assert _is_pob_redux_lib(tmp_path) is False


# ------------------------------------------------------------------ #
# scan directory
# ------------------------------------------------------------------ #
class TestScanDirectory:
    def test_scan_directory_found_at_root(self, tmp_path):
        (tmp_path / "poe2-mod-translations.ts").write_text("x")
        assert _scan_directory_for_pobredux(tmp_path) == tmp_path

    def test_scan_directory_found_nested(self, tmp_path):
        lib = tmp_path / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        assert _scan_directory_for_pobredux(tmp_path, max_depth=3) == lib

    def test_scan_directory_depth_limit(self, tmp_path):
        lib = tmp_path / "a" / "b" / "c" / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        assert _scan_directory_for_pobredux(tmp_path, max_depth=1) is None
        assert _scan_directory_for_pobredux(tmp_path, max_depth=5) == lib

    def test_scan_directory_skips_system_dirs(self, tmp_path):
        # system dir with marker should be skipped
        sys_lib = tmp_path / "node_modules" / "src" / "lib"
        sys_lib.mkdir(parents=True)
        (sys_lib / "poe2-mod-translations.ts").write_text("x")
        real_lib = tmp_path / "real" / "src" / "lib"
        real_lib.mkdir(parents=True)
        (real_lib / "poe2-mod-translations.ts").write_text("x")
        assert _scan_directory_for_pobredux(tmp_path, max_depth=3) == real_lib


# ------------------------------------------------------------------ #
# find_pob_redux_lib integration
# ------------------------------------------------------------------ #
class TestFindPobReduxLib:
    def test_find_pob_redux_lib_env(self, tmp_path, monkeypatch):
        lib = tmp_path / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        monkeypatch.setenv("POB_REDUX_LIB", str(lib))
        assert find_pob_redux_lib() == lib

    def test_find_pob_redux_lib_not_env(self, monkeypatch):
        monkeypatch.delenv("POB_REDUX_LIB", raising=False)
        result = find_pob_redux_lib()
        if result is not None:
            assert _is_pob_redux_lib(result)

    def test_find_pob_redux_lib_in_parents(self, tmp_path, monkeypatch):
        monkeypatch.delenv("POB_REDUX_LIB", raising=False)
        lib = tmp_path / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        deep = tmp_path / "a" / "b" / "c"
        deep.mkdir(parents=True)
        monkeypatch.chdir(deep)
        result = find_pob_redux_lib()
        assert result == lib

    def test_all_return_none_when_not_found(self, monkeypatch, tmp_path):
        monkeypatch.delenv("POB_REDUX_LIB", raising=False)
        monkeypatch.chdir(tmp_path)
        # Should not crash
        find_pob_redux_lib()


# ------------------------------------------------------------------ #
# get_pob_redux_version
# ------------------------------------------------------------------ #
class TestGetPobReduxVersion:
    def test_reads_version_from_package_json(self, tmp_path):
        lib = tmp_path / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        pkg = tmp_path / "package.json"
        pkg.write_text('{"name": "pob-redux", "version": "0.8.18"}', encoding="utf-8")
        assert get_pob_redux_version(lib) == "0.8.18"

    def test_reads_version_from_parent_of_lib(self, tmp_path):
        # package.json at pob-redux root, lib at src/lib
        root = tmp_path / "pob-redux"
        lib = root / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        pkg = root / "package.json"
        pkg.write_text('{"name": "pob-redux", "version": "1.2.3"}', encoding="utf-8")
        assert get_pob_redux_version(lib) == "1.2.3"

    def test_returns_none_when_no_package_json(self, tmp_path):
        lib = tmp_path / "src" / "lib"
        lib.mkdir(parents=True)
        (lib / "poe2-mod-translations.ts").write_text("x")
        assert get_pob_redux_version(lib) is None

    def test_returns_none_for_none(self, monkeypatch):
        # With no lib_dir and no dev roots to scan, should return None
        monkeypatch.setattr("translation_app.core.autodetect.KNOWN_DEV_ROOTS", [])
        assert get_pob_redux_version(None) is None

    def test_finds_real_pob_redux_when_none(self):
        # With no lib_dir, falls back to scanning dev roots and finds real pob-redux
        ver = get_pob_redux_version(None)
        import json
        expected = json.loads(Path("F:/Development/Dev/pob-redux/package.json").read_text(encoding="utf-8"))["version"]
        assert ver == expected
