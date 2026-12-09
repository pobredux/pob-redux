"""Автоопределение путей к pob-redux (src/lib).

Стратегия поиска (в порядке приоритета):
  1. Переменная окружения POB_REDUX_LIB
  2. Текущая рабочая директория и её родители
  3. Директория приложения и её родители
  4. Известные корни разработки
  5. Ограниченное сканирование дисков Windows
"""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Optional

# Маркеры pob-redux/src/lib
POB_REDUX_MARKERS = ["poe2-mod-translations.ts", "poe2-tree-translations.ts"]

# Известные корни разработки
KNOWN_DEV_ROOTS: list[Path] = [
    Path("F:/Development/Dev"),
    Path("C:/Development/Dev"),
    Path("D:/Development/Dev"),
]


def _env_path(name: str) -> Optional[Path]:
    """Читает путь из переменной окружения, если задан и существует."""
    val = os.environ.get(name)
    if val:
        p = Path(val)
        if p.exists():
            return p
    return None


def _find_in_parents(start: Path, marker: Path | str | list) -> Optional[Path]:
    """Ищет маркер(ы) в start и всех его родительских директориях."""
    if isinstance(marker, (str, Path)):
        markers = [Path(marker) if isinstance(marker, str) else marker]
    else:
        markers = [Path(m) if isinstance(m, str) else m for m in marker]

    cur = start
    for _ in range(20):
        for m in markers:
            if (cur / m).is_file():
                return cur
        if cur.parent == cur:
            break
        cur = cur.parent
    return None


def _is_pob_redux_lib(directory: Path) -> bool:
    """Проверяет, является ли директория папкой pob-redux/src/lib."""
    return any((directory / m).is_file() for m in POB_REDUX_MARKERS)


def _iter_dirs_and_parents(start: Path):
    """Генерирует start и все её родительские директории."""
    cur = start
    for _ in range(20):
        yield cur
        if cur.parent == cur:
            break
        cur = cur.parent


def _scan_directory_for_pobredux(
    root: Path,
    max_depth: int = 3,
    current_depth: int = 0,
) -> Optional[Path]:
    """Рекурсивно ищет папку pob-redux/src/lib."""
    if current_depth > max_depth:
        return None
    try:
        entries = list(root.iterdir())
    except PermissionError:
        return None
    if _is_pob_redux_lib(root):
        return root
    for entry in entries:
        if entry.is_dir() and not entry.name.startswith("."):
            if entry.name.lower() in (
                "node_modules", ".git", "target", "dist", "build", "__pycache__",
            ):
                continue
            found = _scan_directory_for_pobredux(entry, max_depth, current_depth + 1)
            if found:
                return found
    return None


def _scan_windows_drives_for_pobredux(max_depth: int = 2) -> Optional[Path]:
    """Сканирует диски Windows в поисках pob-redux/src/lib."""
    import string
    from ctypes import windll

    drives = []
    bitmask = windll.kernel32.GetLogicalDrives()
    for letter in string.ascii_uppercase:
        if bitmask & 1:
            drives.append(Path(f"{letter}:"))
        bitmask >>= 1

    for drive in drives:
        if not drive.exists():
            continue
        found = _scan_directory_for_pobredux(drive, max_depth=max_depth)
        if found:
            return found
    return None


# --------------------------------------------------------------------------- #
# Публичный API
# --------------------------------------------------------------------------- #


def find_pob_redux_lib() -> Optional[Path]:
    """Возвращает путь к pob-redux/src/lib или None."""
    # 1. Переменная окружения
    p = _env_path("POB_REDUX_LIB")
    if p and _is_pob_redux_lib(p):
        return p

    # 2. Текущая директория и родители (ищем src/lib и саму lib)
    for cand in _iter_dirs_and_parents(Path.cwd()):
        lib = cand / "src" / "lib"
        if _is_pob_redux_lib(lib):
            return lib
        if _is_pob_redux_lib(cand):
            return cand

    # 3. Директория приложения и родители
    app_dir = Path(__file__).resolve().parent.parent  # translation-app -> pob-redux root
    for cand in _iter_dirs_and_parents(app_dir):
        lib = cand / "src" / "lib"
        if _is_pob_redux_lib(lib):
            return lib
        if _is_pob_redux_lib(cand):
            return cand

    # 4. Известные корни разработки
    p = _scan_dev_roots_for_pobredux(max_depth=5)
    if p:
        return p

    # 5. Ограниченное сканирование дисков
    p = _scan_windows_drives_for_pobredux(max_depth=4)
    if p:
        return p

    return None


def _scan_dev_roots_for_pobredux(max_depth: int = 3) -> Optional[Path]:
    """Ищет pob-redux/src/lib в известных корнях разработки."""
    for root in KNOWN_DEV_ROOTS:
        if not root.is_dir():
            continue
        found = _scan_directory_for_pobredux(root, max_depth=max_depth)
        if found:
            return found
    return None


# --------------------------------------------------------------------------- #
# Version detection
# --------------------------------------------------------------------------- #

def get_pob_redux_version(lib_dir: Path | str | None = None) -> Optional[str]:
    """Read the pob-redux version from package.json.

    Looks for package.json next to the given src/lib directory (i.e. one level
    up from src/lib). Falls back to scanning known dev roots only when
    *lib_dir* is not provided.

    Returns the version string (e.g. "0.8.18") or None if it cannot be found.
    """
    # If we have a src/lib directory, the package.json is one level up.
    if lib_dir:
        lib_path = Path(lib_dir)
        for candidate in (lib_path.parent, lib_path.parent.parent):
            pkg = candidate / "package.json"
            if pkg.is_file():
                try:
                    data = json.loads(pkg.read_text(encoding="utf-8"))
                    ver = data.get("version")
                    if ver:
                        return str(ver)
                except (json.JSONDecodeError, OSError):
                    pass
        # lib_dir was given explicitly but no package.json nearby -> not found
        return None

    # Fallback: scan known dev roots for a pob-redux package.json.
    for root in KNOWN_DEV_ROOTS:
        if not root.is_dir():
            continue
        pkg = root / "pob-redux" / "package.json"
        if pkg.is_file():
            try:
                data = json.loads(pkg.read_text(encoding="utf-8"))
                ver = data.get("version")
                if ver:
                    return str(ver)
            except (json.JSONDecodeError, OSError):
                pass

    return None
