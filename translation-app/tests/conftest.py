"""Конфигурация pytest и фикстуры для тестов приложения."""

from __future__ import annotations

import pytest

from PySide6.QtWidgets import QApplication


@pytest.fixture(scope="session")
def qapp():
    """Единственный экземпляр QApplication для всех Qt-тестов."""
    app = QApplication.instance()
    if app is None:
        app = QApplication([])
    yield app
