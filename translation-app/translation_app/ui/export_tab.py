"""UI: вкладка «Экспорт» — генерация .ts / JSON для pob-redux."""

from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import Qt, Signal, Slot
from PySide6.QtWidgets import (
    QCheckBox,
    QFileDialog,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QPushButton,
    QVBoxLayout,
    QWidget,
)

from ..core.exporter import export_all, export_json, export_ts


class ExportTab(QWidget):
    """Вкладка «Экспорт» — генерация .ts / JSON для pob-redux."""

    # Сигналы для связи с MainWindow
    status_message = Signal(str)
    dict_refresh_requested = Signal()

    def __init__(self, dictionary: MasterDictionary, parent=None):
        super().__init__(parent)
        self.dictionary = dictionary
        self.lib_dir: Path | None = None
        self.data_dir: Path | None = None
        self.game_filter: str = "poe2"

        layout = QVBoxLayout(self)

        # --- Target folders ---
        fold_group = QGroupBox("Папки назначения")
        fold_layout = QHBoxLayout(fold_group)
        self.lib_edit = QLineEdit()
        self.lib_edit.setPlaceholderText("pob-redux src/lib …")
        self.btn_lib = QPushButton("Обзор…")
        self.btn_lib.clicked.connect(self._browse_lib)
        fold_layout.addWidget(self.lib_edit)
        fold_layout.addWidget(self.btn_lib)

        self.data_edit = QLineEdit()
        self.data_edit.setPlaceholderText("Папка данных приложения (master_dictionary.json) …")
        self.btn_data = QPushButton("Обзор…")
        self.btn_data.clicked.connect(self._browse_data)
        fold_layout.addWidget(self.data_edit)
        fold_layout.addWidget(self.btn_data)
        layout.addWidget(fold_group)

        # --- Categories ---
        cat_group = QGroupBox("Категории для экспорта")
        cat_layout = QHBoxLayout(cat_group)
        self.chk_mod = QCheckBox("Моды (poe2-mod-translations.ts)")
        self.chk_mod.setChecked(True)
        self.chk_tree = QCheckBox("Дерево навыков (poe2-tree-translations.ts)")
        self.chk_tree.setChecked(True)
        cat_layout.addWidget(self.chk_mod)
        cat_layout.addWidget(self.chk_tree)
        cat_layout.addStretch()
        layout.addWidget(cat_group)

        # --- Actions ---
        act_layout = QHBoxLayout()
        self.btn_export = QPushButton("Экспортировать в pob-redux")
        self.btn_export.clicked.connect(self._export_ts)
        act_layout.addWidget(self.btn_export)
        self.btn_json = QPushButton("Экспортировать master_dictionary.json")
        self.btn_json.clicked.connect(self._export_json)
        act_layout.addWidget(self.btn_json)
        act_layout.addStretch()
        layout.addLayout(act_layout)

        # --- Result ---
        self.lbl_result = QLabel("Готов к экспорту.")
        self.lbl_result.setWordWrap(True)
        layout.addWidget(self.lbl_result)
        layout.addStretch()

    # ------------------------------------------------------------------ #
    def set_lib_dir(self, path: Path | str | None):
        self.lib_dir = Path(path) if path else None
        if self.lib_dir:
            self.lib_edit.setText(str(self.lib_dir))

    def set_game_filter(self, game: str):
        self.game_filter = game
        # Update checkbox labels based on game
        if game == "poe1":
            self.chk_mod.setText("Моды (poe1-mod-translations.ts)")
            self.chk_tree.setText("Дерево навыков (poe1-tree-translations.ts)")
        else:
            self.chk_mod.setText("Моды (poe2-mod-translations.ts)")
            self.chk_tree.setText("Дерево навыков (poe2-tree-translations.ts)")

    def _browse_lib(self):
        folder = QFileDialog.getExistingDirectory(self, "Выберите папку src/lib pob-redux")
        if folder:
            self.lib_dir = Path(folder)
            self.lib_edit.setText(str(self.lib_dir))

    def _browse_data(self):
        folder = QFileDialog.getExistingDirectory(self, "Выберите папку данных приложения")
        if folder:
            self.data_dir = Path(folder)
            self.data_edit.setText(str(self.data_dir))

    # ------------------------------------------------------------------ #
    @Slot()
    def _export_ts(self):
        if not self.lib_dir or not self.lib_dir.is_dir():
            QMessageBox.warning(self, "Папка не указана", "Укажите существующую папку src/lib pob-redux.")
            return
        # Проверяем, что сравнение было выполнено
        mw = self.parent()
        if mw and hasattr(mw, 'can_proceed_to') and not mw.can_proceed_to('exported'):
            QMessageBox.warning(
                self, "Этап не завершён",
                "Сначала выполните сравнение словаря с pob-redux.\n"
                "Перейдите на вкладку «Проверка» и запустите сканирование.",
            )
            return
        categories = []
        if self.chk_mod.isChecked():
            categories.append("mod")
        if self.chk_tree.isChecked():
            categories.append("tree")
        if not categories:
            QMessageBox.warning(self, "Ничего не выбрано", "Выберите хотя бы одну категорию.")
            return

        try:
            written = export_ts(
                self.dictionary,
                self.lib_dir,
                category=None,
                make_backup=True,
                game=self.game_filter,
            )
            # Filter to selected categories
            written = {c: p for c, p in written.items() if c in categories}
            msg_lines = [f"Экспорт .ts завершён. Резервные копии в {self.lib_dir / 'backups'}"]
            for cat, path in written.items():
                msg_lines.append(f"  {cat}: {path}")
            self.lbl_result.setText("\n".join(msg_lines))
            self.status_message.emit(
                f"Экспортировано .ts: {', '.join(written.keys()) or '—'}"
            )
            QMessageBox.information(self, "Готово", "\n".join(msg_lines))
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка экспорта", str(exc))

    @Slot()
    def _export_json(self):
        target_dir = self.data_dir or Path.cwd() / "data"
        if not target_dir:
            QMessageBox.warning(self, "Папка не указана", "Укажите папку данных приложения.")
            return
        try:
            path = export_json(self.dictionary, Path(target_dir) / "master_dictionary.json")
            self.lbl_result.setText(f"Словарь экспортирован: {path}")
            self.status_message.emit(f"master_dictionary.json сохранён ({len(self.dictionary.entries)} записей)")
            QMessageBox.information(self, "Готово", f"Словарь сохранён:\n{path}")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка экспорта JSON", str(exc))