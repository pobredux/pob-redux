"""UI: вкладка «Глоссарий» — справочник терминов EN → RU."""

from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import Qt, Slot
from PySide6.QtWidgets import (
    QAbstractItemView,
    QFileDialog,
    QHBoxLayout,
    QHeaderView,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from ..core.glossary import extract_terms, generate_glossary, load_glossary, save_glossary


class GlossaryTab(QWidget):
    """Вкладка «Глоссарий» — справочник терминов EN → RU."""

    def __init__(self, dictionary, parent=None):
        super().__init__(parent)
        self.dictionary = dictionary
        self.glossary: dict[str, str] = {}
        self.glossary_path: Path | None = None

        layout = QVBoxLayout(self)

        # --- Controls ---
        ctrl_layout = QHBoxLayout()
        self.search_edit = QLineEdit()
        self.search_edit.setPlaceholderText("Поиск по терминам …")
        self.search_edit.textChanged.connect(self._apply_filter)
        ctrl_layout.addWidget(self.search_edit)

        self.btn_load = QPushButton("Загрузить глоссарий")
        self.btn_load.clicked.connect(self._load)
        ctrl_layout.addWidget(self.btn_load)

        self.btn_save = QPushButton("Сохранить глоссарий")
        self.btn_save.clicked.connect(self._save)
        ctrl_layout.addWidget(self.btn_save)

        self.btn_generate = QPushButton("Сгенерировать из словаря")
        self.btn_generate.clicked.connect(self._generate)
        ctrl_layout.addWidget(self.btn_generate)

        self.btn_export = QPushButton("Экспорт CSV")
        self.btn_export.clicked.connect(self._export_csv)
        ctrl_layout.addWidget(self.btn_export)

        ctrl_layout.addStretch()
        layout.addLayout(ctrl_layout)

        # --- Table ---
        self.table = QTableWidget(0, 3)
        self.table.setHorizontalHeaderLabels(["Термин (EN)", "Перевод (RU)", "Источник"])
        self.table.setAlternatingRowColors(True)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.ExtendedSelection)
        self.table.setEditTriggers(
            QAbstractItemView.AllEditTriggers
        )
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.Stretch)
        self.table.verticalHeader().setVisible(False)
        self.table.cellChanged.connect(self._on_cell_changed)
        layout.addWidget(self.table, stretch=1)

        # --- Status ---
        self.lbl_status = QLabel("Глоссарий пуст.")
        layout.addWidget(self.lbl_status)

    # ------------------------------------------------------------------ #
    def set_glossary_path(self, path: Path | str | None):
        self.glossary_path = Path(path) if path else None

    def set_dictionary(self, dictionary):
        self.dictionary = dictionary

    # ------------------------------------------------------------------ #
    def _apply_filter(self):
        q = self.search_edit.text().strip().lower()
        for row in range(self.table.rowCount()):
            en_item = self.table.item(row, 0)
            ru_item = self.table.item(row, 1)
            en_text = en_item.text() if en_item else ""
            ru_text = ru_item.text() if ru_item else ""
            visible = q in en_text.lower() or q in ru_text.lower()
            self.table.setRowHidden(row, not visible)

    def _load(self):
        if not self.glossary_path:
            from PySide6.QtWidgets import QFileDialog
            path, _ = QFileDialog.getOpenFileName(
                self, "Выберите файл глоссария", str(Path.cwd()),
                "JSON (*.json);;Все файлы (*)"
            )
            if not path:
                return
            self.glossary_path = Path(path)

        try:
            self.glossary = load_glossary(self.glossary_path)
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка загрузки", str(exc))
            return
        self._fill_table()
        self.lbl_status.setText(f"Загружено терминов: {len(self.glossary)}")

    def _save(self):
        if not self.glossary_path:
            from PySide6.QtWidgets import QFileDialog
            path, _ = QFileDialog.getSaveFileName(
                self, "Сохранить глоссарий", str(Path.cwd() / "glossary.json"),
                "JSON (*.json);;Все файлы (*)"
            )
            if not path:
                return
            self.glossary_path = Path(path)

        try:
            save_glossary(self.glossary, self.glossary_path)
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка сохранения", str(exc))
            return
        self.lbl_status.setText(f"Сохранено терминов: {len(self.glossary)} → {self.glossary_path}")

    def _generate(self):
        if not self.dictionary:
            QMessageBox.warning(self, "Нет словаря", "Словарь не загружен.")
            return
        self.glossary = generate_glossary(self.dictionary)
        self._fill_table()
        self.lbl_status.setText(f"Сгенерировано терминов: {len(self.glossary)}")
        QMessageBox.information(
            self,
            "Глоссарий",
            f"Сгенерировано {len(self.glossary)} терминов из словаря.\n"
            "Проверьте переводы и сохраните.",
        )

    def _fill_table(self):
        self.table.blockSignals(True)
        self.table.setRowCount(0)
        for en, ru in sorted(self.glossary.items()):
            row = self.table.rowCount()
            self.table.insertRow(row)
            self.table.setItem(row, 0, QTableWidgetItem(en))
            self.table.setItem(row, 1, QTableWidgetItem(ru))
            self.table.setItem(row, 2, QTableWidgetItem("сгенерировано"))
        self.table.blockSignals(False)
        self._apply_filter()

    @Slot(int, int)
    def _on_cell_changed(self, row: int, column: int):
        if self.table.signalsBlocked():
            return
        en_item = self.table.item(row, 0)
        ru_item = self.table.item(row, 1)
        if en_item is None or ru_item is None:
            return
        en = en_item.text().strip()
        ru = ru_item.text().strip()
        if en:
            self.glossary[en] = ru

    def _export_csv(self):
        if not self.glossary:
            QMessageBox.warning(self, "Пусто", "Нет данных для экспорта.")
            return
        from PySide6.QtWidgets import QFileDialog
        path, _ = QFileDialog.getSaveFileName(
            self, "Экспорт CSV", str(Path.cwd() / "glossary.csv"),
            "CSV (*.csv);;Все файлы (*)"
        )
        if not path:
            return
        try:
            with open(path, "w", encoding="utf-8") as f:
                f.write("en,ru\n")
                for en, ru in sorted(self.glossary.items()):
                    f.write(f'"{en}","{ru}"\n')
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка экспорта", str(exc))
            return
        self.lbl_status.setText(f"Экспортировано: {path}")