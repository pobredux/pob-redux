"""UI: вкладка «Проверка» — сравнение игры vs pob-redux .ts файлов."""

from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import Qt, Signal, Slot
from PySide6.QtWidgets import (
    QAbstractItemView,
    QFileDialog,
    QGridLayout,
    QGroupBox,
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

from ..core.comparator import compare, compare_three_way
from ..core.dictionary import DictionaryEntry, MasterDictionary
from ..core.parser import import_game_exports


class CompareTab(QWidget):
    """Вкладка «Проверка» — сравнение игры vs pob-redux .ts файлов."""

    # Сигналы для связи с MainWindow
    scan_complete = Signal(object)  # результат сканирования
    status_message = Signal(str)  # сообщение для строки состояния
    dict_refresh_requested = Signal()  # запрос обновления словаря

    def __init__(self, dictionary: MasterDictionary, parent=None):
        super().__init__(parent)
        self.dictionary = dictionary
        self.lib_dir: Path | None = None
        self.game_exports_dir: Path | None = None
        self.game_filter: str = "poe2"
        self.last_report = None
        self._missing_rows: list = []  # parallel to table rows

        layout = QVBoxLayout(self)

        # --- Target folder ---
        target_group = QGroupBox("Целевая папка pob-redux (src/lib)")
        target_layout = QHBoxLayout(target_group)
        self.lib_edit = QLineEdit()
        self.lib_edit.setPlaceholderText("Путь к src/lib …")
        self.btn_browse = QPushButton("Обзор…")
        self.btn_browse.clicked.connect(self._browse_lib)
        self.btn_use_main = QPushButton("Использовать из главного окна")
        self.btn_use_main.clicked.connect(self._use_main_window_dir)
        target_layout.addWidget(self.lib_edit)
        target_layout.addWidget(self.btn_browse)
        target_layout.addWidget(self.btn_use_main)
        layout.addWidget(target_group)

        # --- Game exports folder ---
        game_group = QGroupBox("Папка с JSON выгрузками PyPoE/RePoE (эталон игры)")
        game_layout = QHBoxLayout(game_group)
        self.game_edit = QLineEdit()
        self.game_edit.setPlaceholderText("Путь к папке с export_*_ru.json …")
        self.btn_game_browse = QPushButton("Обзор…")
        self.btn_game_browse.clicked.connect(self._browse_game)
        game_layout.addWidget(self.game_edit)
        game_layout.addWidget(self.btn_game_browse)
        layout.addWidget(game_group)

        # --- Report ---
        self.lbl_report = QLabel("Отчёт не сформирован.")
        self.lbl_report.setWordWrap(True)
        layout.addWidget(self.lbl_report)

        # --- Actions ---
        act_layout = QHBoxLayout()
        self.btn_scan = QPushButton("Трехстороннее сравнение")
        self.btn_scan.clicked.connect(self._scan_three_way)
        act_layout.addWidget(self.btn_scan)
        self.btn_scan_patch = QPushButton("Только pob-redux .ts")
        self.btn_scan_patch.clicked.connect(self._scan_patch_only)
        act_layout.addWidget(self.btn_scan_patch)
        self.btn_add_missing = QPushButton("Добавить выбранное в словарь")
        self.btn_add_missing.clicked.connect(self._add_missing)
        self.btn_add_missing.setEnabled(False)
        act_layout.addWidget(self.btn_add_missing)
        act_layout.addStretch()
        layout.addLayout(act_layout)

        # --- Missing / needs translation list ---
        self.table = QTableWidget(0, 6)
        self.table.setHorizontalHeaderLabels(
            ["EN", "RU (словарь)", "RU (патч)", "RU (эталон)", "Категория", "Статус"]
        )
        self.table.setAlternatingRowColors(True)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.ExtendedSelection)
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.Stretch)
        self.table.verticalHeader().setVisible(False)
        layout.addWidget(self.table, stretch=1)

    # ------------------------------------------------------------------ #
    def set_lib_dir(self, path: Path | str | None):
        self.lib_dir = Path(path) if path else None
        if self.lib_dir:
            self.lib_edit.setText(str(self.lib_dir))

    def set_game_filter(self, game: str):
        self.game_filter = game

    def _browse_lib(self):
        folder = QFileDialog.getExistingDirectory(self, "Выберите папку src/lib pob-redux")
        if folder:
            self.lib_dir = Path(folder)
            self.lib_edit.setText(str(self.lib_dir))

    def _browse_game(self):
        folder = QFileDialog.getExistingDirectory(
            self, "Выберите папку с JSON выгрузками PyPoE/RePoE"
        )
        if folder:
            self.game_exports_dir = Path(folder)
            self.game_edit.setText(str(self.game_exports_dir))

    def _use_main_window_dir(self):
        # Сигнализируем главному окну, что нужно использовать sua папку
        self.status_message.emit("Используем папку pob-redux из настроек")

    # ------------------------------------------------------------------ #
    @Slot()
    def _scan_three_way(self):
        """Запуск трехстороннего сравнения: игра vs pob-redux vs эталон."""
        if not self.lib_dir or not self.lib_dir.is_dir():
            QMessageBox.warning(
                self, "Папка не указана",
                "Укажите существующую папку src/lib pob-redux.",
            )
            return

        # Проверяем, что импорт из pob-redux был выполнен
        mw = self.parent()
        if mw and hasattr(mw, 'can_proceed_to') and not mw.can_proceed_to('mod'):
            QMessageBox.warning(
                self, "Этап не завершён",
                "Сначала импортируйте переводы из pob-redux .ts файлов.\n"
                "Перейдите на вкладку «Парсинг» и импортируйте .ts файлы.",
            )
            return

        # Build game entries from JSON exports if available
        game_entries: list[DictionaryEntry] = []
        if self.game_exports_dir and self.game_exports_dir.is_dir():
            temp = MasterDictionary()
            import_game_exports(self.game_exports_dir, temp, game=self.game_filter)
            game_entries = list(temp.entries)
        else:
            # Fallback: use current dictionary as game entries
            game_entries = list(self.dictionary.entries)

        try:
            report = compare_three_way(
                game_entries, self.lib_dir, fork_entries=None, game=self.game_filter
            )
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка сравнения", str(exc))
            return

        self.last_report = report
        self._show_three_way_report(report)

    @Slot()
    def _scan_patch_only(self):
        """Сравнение только словаря с pob-redux .ts (старая логика)."""
        if not self.lib_dir or not self.lib_dir.is_dir():
            QMessageBox.warning(
                self, "Папка не указана",
                "Укажите существующую папку src/lib pob-redux.",
            )
            return
        try:
            report = compare(self.dictionary, self.lib_dir)
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка сканирования", str(exc))
            return
        self.last_report = report
        self._show_patch_report(report)

    # ------------------------------------------------------------------ #
    def _show_three_way_report(self, report):
        lines = [
            f"Всего строк в игре: {report.game_total}",
            f"Переведено в патче: {report.translated_in_patch}",
            f"Отсутствует в патче: {report.missing_in_patch}",
            f"Требуют перевода: {report.needs_translation}",
        ]
        self.lbl_report.setText("\n".join(lines))
        self.status_message.emit(
            f"Требуют перевода: {report.needs_translation} из {report.game_total}"
        )

        # Fill table with needs_translation entries first, then missing
        self._missing_rows = report.needs_translation_entries + report.missing_entries
        self.table.setRowCount(len(self._missing_rows))
        for row, entry in enumerate(self._missing_rows):
            patch_ru = ""
            # Look up patch RU from mismatched entries
            for m_entry, m_patch, _m_fork in report.mismatched_entries:
                if m_entry.en == entry.en and m_entry.category == entry.category:
                    patch_ru = m_patch
                    break

            values = [
                entry.en,
                entry.ru,
                patch_ru,
                "",  # эталон (форк) больше не используется
                entry.category,
                entry.status,
            ]
            for col, text in enumerate(values):
                item = QTableWidgetItem(str(text))
                item.setFlags(item.flags() & ~Qt.ItemIsEditable)
                self.table.setItem(row, col, item)
        self.btn_add_missing.setEnabled(len(self._missing_rows) > 0)

    def _show_patch_report(self, report):
        lines = [
            f"Всего в словаре: {report.dictionary_total}",
            f"Всего в патче: {report.patch_total}",
            f"Отсутствует в патче: {len(report.missing_in_patch)}",
            f"Различаются переводы: {len(report.mismatched)}",
        ]
        self.lbl_report.setText("\n".join(lines))
        self.status_message.emit(
            f"Проверка: в патче отсутствует {len(report.missing_in_patch)} записей"
        )

        # Fill missing table.
        missing = report.missing_in_patch
        self._missing_rows = missing
        self.table.setRowCount(len(missing))
        for row, entry in enumerate(missing):
            patch_ru = ""
            for _, pru in report.mismatched:
                if pru and pru[0].en == entry.en and pru[0].category == entry.category:
                    patch_ru = pru[1]
                    break
            values = [entry.en, entry.ru, patch_ru, "", entry.category, entry.status]
            for col, text in enumerate(values):
                item = QTableWidgetItem(str(text))
                item.setFlags(item.flags() & ~Qt.ItemIsEditable)
                self.table.setItem(row, col, item)
        self.btn_add_missing.setEnabled(len(missing) > 0)

    @Slot()
    def _add_missing(self):
        if not self.last_report:
            return
        rows = sorted({i.row() for i in self.table.selectedIndexes()}, reverse=True)
        if not rows:
            return
        added = 0
        for row in rows:
            if 0 <= row < len(self._missing_rows):
                entry = self._missing_rows[row]
                # Add a copy so the original missing entry isn't mutated oddly.
                copy = DictionaryEntry(
                    en=entry.en,
                    ru=entry.ru,
                    category=entry.category,
                    source=entry.source,
                    game=entry.game,
                    status="candidate",
                    color_codes=entry.color_codes,
                )
                self.dictionary.entries.append(copy)
                added += 1
        if added:
            self.dictionary.save()
            self.dict_tab_refresh_requested.emit()
            self.status_message.emit(
                f"Добавлено в словарь: {added} записей"
            )
            # Mark unsaved changes
            mw = self.parent()
            if mw and hasattr(mw, 'mark_unsaved'):
                mw.mark_unsaved()
            # Rescan
            if hasattr(self.last_report, "game_total"):
                self._scan_three_way()
            else:
                self._scan_patch_only()

    # Signal for main_window to connect to dict_tab refresh
    dict_tab_refresh_requested = Signal()