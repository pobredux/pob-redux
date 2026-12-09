"""Application entry point."""

from __future__ import annotations

import sys
from pathlib import Path

from PySide6.QtWidgets import QApplication

from translation_app.ui.main_window import MainWindow


def main() -> int:
    app = QApplication(sys.argv)
    app.setApplicationName("PoE Translation Dictionary & Patcher")
    app.setOrganizationName("pob-redux")

    # Default data directory lives next to the app package.
    data_dir = Path(__file__).resolve().parent / "data"
    window = MainWindow(data_dir=data_dir)
    window.show()
    return app.exec()


if __name__ == "__main__":
    sys.exit(main())
