"""UI: вкладка «Парсинг» — импорт переводов из .ts pob-redux и JSON выгрузок PyPoE/RePoE."""

from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import QThread, Signal, Slot
from PySide6.QtWidgets import (
    QComboBox,
    QFileDialog,
    QGridLayout,
    QGroupBox,
    QHBoxLayout,
    QLabel,
    QLineEdit,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QTextEdit,
    QVBoxLayout,
    QWidget,
)

from ..core.dictionary import MasterDictionary
from ..core.parser import import_from_pobredux_ts, import_game_exports

SOURCE_CHOICES = [
    ("pob-redux .ts файл", "ts_file"),
    ("Папка pob-redux src/lib (все .ts)", "ts_folder"),
    ("Папка с JSON выгрузками PyPoE/RePoE", "game_exports_folder"),
]


class ParserWorker(QThread):
    """Worker для импорта переводов из файлов."""

    log = Signal(str)
    progress = Signal(int, int)  # current, total
    finished = Signal(object)  # result dict or Exception

    def __init__(self, kind: str, path: Path, dictionary: MasterDictionary, game: str = "poe2"):
        super().__init__()
        self.kind = kind
        self.path = path
        self.dictionary = dictionary
        self.game = game
        self._cancelled = False

    def cancel(self):
        self._cancelled = True

    def run(self):
        try:
            if self.kind == "ts_file":
                self.progress.emit(0, 1)
                added, updated = self._import_one_ts(self.path, self.game)
                self.progress.emit(1, 1)
                result = {"kind": self.kind, "added": added, "updated": updated}
            elif self.kind == "ts_folder":
                self.progress.emit(0, 1)
                added_map = import_from_pobredux_ts(self.path, self.dictionary, game=self.game)
                total = sum(a for a, _ in added_map.values())
                self.progress.emit(1, 1)
                result = {"kind": self.kind, "by_category": added_map, "total": total}
            elif self.kind == "game_exports_folder":
                self.progress.emit(0, 1)
                added_map = import_game_exports(self.path, self.dictionary, game=self.game)
                total = sum(a for a, _ in added_map.values())
                self.progress.emit(1, 1)
                result = {"kind": self.kind, "by_category": added_map, "total": total}
            else:
                result = {"error": f"Unknown kind {self.kind}"}
            if not self._cancelled:
                self.finished.emit(result)
            else:
                self.log.emit("!!! Остановлено пользователем")
        except Exception as exc:  # noqa: BLE001
            self.finished.emit(exc)

    def _import_one_ts(self, path: Path, game: str = "poe2"):
        from ..core.parser import parse_ts_file
        from ..core.dictionary import DictionaryEntry, MasterDictionary

        # Detect game from filename.
        name = path.name.lower()
        if "poe1" in name or "poe_1" in name:
            game = "poe1"
        elif "poe2" in name or "poe_2" in name:
            game = "poe2"

        # Determine category and const name from filename.
        if "mod" in name:
            category, const_name = ("mod", "POE1_MOD_EXACT") if game == "poe1" else ("mod", "POE2_MOD_EXACT")
        elif "tree" in name:
            category, const_name = ("tree", "POE1_TREE_NODE_TRANSLATIONS") if game == "poe1" else ("tree", "POE2_TREE_NODE_TRANSLATIONS")
        else:
            category, const_name = ("mod", "POE1_MOD_EXACT") if game == "poe1" else ("mod", "POE2_MOD_EXACT")

        entries = parse_ts_file(path, category, const_name)
        temp = MasterDictionary()
        for e in entries:
            e.category = category
            e.source = path.name
            e.game = game
            temp.entries.append(e)
        return self.dictionary.merge(temp)


class ParserTab(QWidget):
    """Вкладка «Парсинг» — импорт переводов из .ts pob-redux и JSON выгрузок PyPoE/RePoE."""

    # Сигналы для связи с MainWindow
    import_finished = Signal(dict)  # результат импорта
    status_message = Signal(str)  # сообщение для строки состояния

    def __init__(self, dictionary: MasterDictionary, parent=None):
        super().__init__(parent)
        self.dictionary = dictionary
        self.worker: ParserWorker | None = None
        self.game_filter: str = "poe2"

        layout = QVBoxLayout(self)

        # --- Source selection ---
        src_group = QGroupBox("Источник импорта")
        src_layout = QGridLayout(src_group)

        self.source_combo = QComboBox()
        for label, _key in SOURCE_CHOICES:
            self.source_combo.addItem(label)
        src_layout.addWidget(QLabel("Тип:"), 0, 0)
        src_layout.addWidget(self.source_combo, 0, 1)

        self.path_edit = QLineEdit()
        self.path_edit.setPlaceholderText("Путь к файлу или папке …")
        self.btn_browse = QPushButton("Обзор…")
        self.btn_browse.clicked.connect(self._browse)
        src_layout.addWidget(QLabel("Путь:"), 1, 0)
        src_layout.addWidget(self.path_edit, 1, 1)
        src_layout.addWidget(self.btn_browse, 1, 2)

        layout.addWidget(src_group)

        # --- Actions ---
        act_layout = QHBoxLayout()
        self.btn_run = QPushButton("Запустить импорт")
        self.btn_run.clicked.connect(self._run)
        act_layout.addWidget(self.btn_run)
        self.btn_stop = QPushButton("Остановить")
        self.btn_stop.setEnabled(False)
        self.btn_stop.clicked.connect(self._stop)
        act_layout.addWidget(self.btn_stop)
        act_layout.addStretch()
        layout.addLayout(act_layout)

        # --- Progress + log ---
        self.progress = QProgressBar()
        self.progress.setRange(0, 100)
        self.progress.setValue(0)
        self.progress.hide()
        layout.addWidget(self.progress)

        self.log = QTextEdit()
        self.log.setReadOnly(True)
        self.log.setPlaceholderText("Лог выполнения …")
        layout.addWidget(self.log, stretch=1)

    # ------------------------------------------------------------------ #
    def set_game_filter(self, game: str):
        self.game_filter = game

    def _browse(self):
        kind = SOURCE_CHOICES[self.source_combo.currentIndex()][1]
        if kind == "ts_file":
            file_path, _ = QFileDialog.getOpenFileName(
                self, "Выберите файл", str(Path.cwd()),
                "TypeScript (*.ts);;Все файлы (*)"
            )
            if file_path:
                self.path_edit.setText(file_path)
        elif kind in ("ts_folder", "game_exports_folder"):
            folder = QFileDialog.getExistingDirectory(self, "Выберите папку")
            if folder:
                self.path_edit.setText(folder)

    def _log(self, text: str):
        self.log.append(text)

    @Slot()
    def _run(self):
        if self.worker and self.worker.isRunning():
            return
        path_text = self.path_edit.text().strip()
        if not path_text:
            QMessageBox.warning(self, "Путь не указан", "Укажите путь к файлу или папке.")
            return
        path = Path(path_text)
        if not path.exists():
            QMessageBox.warning(self, "Не найдено", f"Путь не существует: {path}")
            return
        kind = SOURCE_CHOICES[self.source_combo.currentIndex()][1]
        self._log(f">>> Запуск импорта: {kind} -> {path}")
        self.btn_run.setEnabled(False)
        self.btn_stop.setEnabled(True)
        self.progress.show()
        self.progress.setValue(0)
        self.worker = ParserWorker(kind, path, self.dictionary, game=self.game_filter)
        self.worker.log.connect(self._log)
        self.worker.progress.connect(self._on_progress)
        self.worker.finished.connect(self._finished)
        self.worker.start()

    @Slot()
    def _stop(self):
        if self.worker and self.worker.isRunning():
            self.worker.cancel()
            self.worker.wait()
            self._log("!!! Остановлено пользователем")
        self._reset_ui()

    @Slot(int, int)
    def _on_progress(self, current: int, total: int):
        if total > 0:
            self.progress.setValue(int(current / total * 100))
        else:
            self.progress.setValue(0)

    @Slot(object)
    def _finished(self, result):
        self.progress.setValue(100)
        self._reset_ui()
        if isinstance(result, Exception):
            self._log(f"!!! Ошибка: {result}")
            QMessageBox.critical(self, "Ошибка импорта", str(result))
            return
        total = result.get("total", 0)
        added = result.get("added", 0)
        updated = result.get("updated", 0)
        self._log(f"=== Готово. Всего: {total}, добавлено: {added}, обновлено: {updated}")
        if "by_category" in result:
            for cat, (a, u) in result["by_category"].items():
                self._log(f"   {cat}: добавлено {a}, обновлено {u}")
        self.finished.emit(result)
        self.status_message.emit(f"Записей в словаре: {len(self.dictionary.entries)}")

    def _reset_ui(self):
        self.btn_run.setEnabled(True)
        self.btn_stop.setEnabled(False)
        self.progress.hide()
        self.worker = None