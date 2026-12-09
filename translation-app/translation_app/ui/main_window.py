"""UI: главное окно приложения."""

from __future__ import annotations

from pathlib import Path

from PySide6.QtCore import QSettings, QThread, Signal, Slot, Qt
from PySide6.QtGui import QKeySequence, QShortcut, QColor, QPalette
from PySide6.QtWidgets import (
    QComboBox,
    QFileDialog,
    QHBoxLayout,
    QInputDialog,
    QLabel,
    QLineEdit,
    QMainWindow,
    QMessageBox,
    QPushButton,
    QTabWidget,
    QWidget,
)

from ..core.autodetect import find_pob_redux_lib
from ..core.dictionary import MasterDictionary
from ..core.exporter import export_and_validate
from ..core.game_export import GameDataExporter
from ..core.glossary import generate_glossary, save_glossary
from ..core.parser import import_from_pobredux_ts
from .compare_tab import CompareTab
from .dictionary_tab import DictionaryTab
from .export_tab import ExportTab
from .glossary_tab import GlossaryTab
from .parser_tab import ParserTab


class ImportWorker(QThread):
    """Worker for importing pob-redux .ts files into the dictionary."""

    log = Signal(str)
    finished = Signal(object)

    def __init__(self, lib_dir: Path, dictionary: MasterDictionary, game: str = "poe2"):
        super().__init__()
        self.lib_dir = lib_dir
        self.dictionary = dictionary
        self.game = game
        self._cancelled = False

    def cancel(self):
        self._cancelled = True

    def run(self):
        try:
            if self._cancelled:
                self.finished.emit(
                    {"kind": "ts_folder", "by_category": {}, "total": 0, "cancelled": True}
                )
                return
            result = import_from_pobredux_ts(self.lib_dir, self.dictionary, game=self.game)
            if not self._cancelled:
                total = sum(a for a, _ in result.values())
                self.finished.emit(
                    {"kind": "ts_folder", "by_category": result, "total": total}
                )
            else:
                self.finished.emit(
                    {"kind": "ts_folder", "by_category": {}, "total": 0, "cancelled": True}
                )
        except Exception as exc:  # noqa: BLE001
            self.finished.emit(exc)


class MainWindow(QMainWindow):
    """Главное окно приложения."""

    def __init__(self, data_dir: Path | str | None = None):
        super().__init__()
        self.setWindowTitle("PoE: Словарь и патчер переводов")
        self.resize(1400, 900)

        self.data_dir = Path(data_dir) if data_dir else Path.cwd() / "data"
        self.data_dir.mkdir(parents=True, exist_ok=True)
        self.dictionary_path = self.data_dir / "master_dictionary.json"
        self.glossary_path = self.data_dir / "glossary.json"

        self.dictionary = MasterDictionary(data_path=self.dictionary_path)
        loaded = self.dictionary.load()

        self.pob_redux_lib: Path | None = None
        self.game_filter: str = "poe2"
        self.nim_api_key: str = ""
        self.nim_endpoint: str = "https://integrate.api.nvidia.com/v1"
        self.nim_model: str = "nvidia/riva-translate-4b-instruct-v2"
        self._unsaved_changes: bool = False

        # Workflow state tracking
        self._workflow_state: dict[str, bool] = {
            "pobredux_imported": False,
            "game_exported": False,
            "compared": False,
            "glossary": False,
            "exported": False,
        }

        # Load saved paths from QSettings
        self._settings = QSettings("pob-redux", "translation-app")

        # --- Tabs ---
        self.tabs = QTabWidget()
        self.setCentralWidget(self.tabs)

        self.dict_tab = DictionaryTab(self.dictionary)
        self.parser_tab = ParserTab(self.dictionary)
        self.compare_tab = CompareTab(self.dictionary)
        self.export_tab = ExportTab(self.dictionary)
        self.glossary_tab = GlossaryTab(self.dictionary)

        self.tabs.addTab(self.dict_tab, "Словари")
        self.tabs.addTab(self.parser_tab, "Парсинг")
        self.tabs.addTab(self.compare_tab, "Проверка")
        self.tabs.addTab(self.export_tab, "Экспорт")
        self.tabs.addTab(self.glossary_tab, "Глоссарий")

        self._create_menu()
        self._create_settings_bar()
        self._load_settings()
        self.statusBar().showMessage(
            f"Загружено записей: {loaded}  (файл: {self.dictionary_path})"
        )

        # Apply dark theme
        self._apply_dark_theme()

        # Connect parser_tab signals
        self.parser_tab.import_finished.connect(self._import_finished)
        self.parser_tab.status_message.connect(self.statusBar().showMessage)

        # Connect compare_tab signals
        self.compare_tab.dict_tab_refresh_requested.connect(self.dict_tab.refresh)
        self.compare_tab.status_message.connect(self.statusBar().showMessage)

        # Connect export_tab signals
        self.export_tab.status_message.connect(self.statusBar().showMessage)
        self.export_tab.dict_refresh_requested.connect(self.dict_tab.refresh)

        # Show auto-detected path in status bar
        if self.pob_redux_lib:
            self.statusBar().showMessage(
                f"pob-redux: {self.pob_redux_lib}", 5000
            )

    # ------------------------------------------------------------------ #
    # Settings bar (путь к pob-redux)
    # ------------------------------------------------------------------ #
    def _create_settings_bar(self):
        bar = QWidget()
        layout = QHBoxLayout(bar)
        layout.setContentsMargins(8, 4, 8, 4)

        self.pob_redux_edit = QLineEdit()
        self.pob_redux_edit.setPlaceholderText("Путь к pob-redux src/lib …")
        self.btn_pob_redux = QPushButton("Обзор…")
        self.btn_pob_redux.clicked.connect(self._choose_pobredux)
        layout.addWidget(QLabel("pob-redux src/lib:"))
        layout.addWidget(self.pob_redux_edit)
        layout.addWidget(self.btn_pob_redux)

        # Game filter
        self.game_combo = QComboBox()
        self.game_combo.addItems(["PoE2", "PoE1", "Оба (PoE1 + PoE2)"])
        self.game_combo.setCurrentIndex(0)
        self.game_combo.currentIndexChanged.connect(self._on_game_changed)
        layout.addWidget(QLabel("Игра:"))
        layout.addWidget(self.game_combo)

        # LLM API key
        self.nim_key_edit = QLineEdit()
        self.nim_key_edit.setPlaceholderText("Ключ API NVIDIA NIM …")
        self.nim_key_edit.setEchoMode(QLineEdit.EchoMode.Password)
        self.nim_key_edit.setText(self.nim_api_key)
        self.nim_key_edit.textChanged.connect(self._on_nim_key_changed)
        self.nim_key_edit.setMaximumWidth(200)
        layout.addWidget(QLabel("Ключ API NIM:"))
        layout.addWidget(self.nim_key_edit)

        # NIM model
        self.nim_model_edit = QLineEdit()
        self.nim_model_edit.setPlaceholderText("nvidia/riva-translate-4b-instruct-v2")
        self.nim_model_edit.setText(self.nim_model)
        self.nim_model_edit.textChanged.connect(self._on_nim_model_changed)
        self.nim_model_edit.setMaximumWidth(240)
        self.nim_model_edit.setToolTip(
            "NVIDIA NIM model ID. Рекомендуемые модели перевода:\n"
            "  nvidia/riva-translate-4b-instruct-v2  (4B, 37 языков, рекомендуется)\n"
            "  nvidia/nemotron-4-15b-instruct-128k   (15B, альтернатива)\n"
            "  nvidia/nemotron-4-340b-instruct       (340B, end of support)\n\n"
            "Список моделей: build.nvidia.com"
        )
        layout.addWidget(QLabel("Модель NIM:"))
        layout.addWidget(self.nim_model_edit)

        layout.addStretch()
        # Pob-redux version label (permanent, shown on the right side of settings bar)
        self.pob_redux_version_label = QLabel("pob-redux: —")
        self.pob_redux_version_label.setToolTip(
            "Version of pob-redux this dictionary targets. "
            "Auto-detected from package.json when pob-redux src/lib is selected."
        )
        layout.addWidget(self.pob_redux_version_label)
        self.statusBar().addPermanentWidget(bar)

    def _choose_pobredux(self):
        folder = QFileDialog.getExistingDirectory(
            self, "Выберите папку src/lib pob-redux", str(Path.cwd())
        )
        if folder:
            self.pob_redux_lib = Path(folder)
            self.pob_redux_edit.setText(str(self.pob_redux_lib))
            self.compare_tab.set_lib_dir(self.pob_redux_lib)
            self.export_tab.set_lib_dir(self.pob_redux_lib)
            self._save_settings()
            self._update_pob_redux_version_label()
            self.statusBar().showMessage(f"pob-redux: {self.pob_redux_lib}")

    def _on_game_changed(self, index: int):
        mapping = {0: "poe2", 1: "poe1", 2: "both"}
        self.game_filter = mapping.get(index, "poe2")
        self._save_settings()
        # Update tabs with new game filter
        self.compare_tab.set_game_filter(self.game_filter)
        self.export_tab.set_game_filter(self.game_filter)
        self.parser_tab.set_game_filter(self.game_filter)
        self.dict_tab.set_game_filter(self.game_filter)
        self.statusBar().showMessage(f"Игра: {self.game_filter}", 3000)

    def _on_nim_key_changed(self):
        self.nim_api_key = self.nim_key_edit.text()
        self._save_settings()

    def _on_nim_model_changed(self):
        self.nim_model = self.nim_model_edit.text()
        self._save_settings()

    # ------------------------------------------------------------------ #
    # Menu
    # ------------------------------------------------------------------ #
    def _create_menu(self):
        menubar = self.menuBar()

        file_menu = menubar.addMenu("Файл")
        act_open = file_menu.addAction("Открыть папку pob-redux (src/lib)…")
        act_open.triggered.connect(self._choose_pobredux)
        act_save = file_menu.addAction("Сохранить словарь")
        act_save.triggered.connect(self._save_dict)
        act_save.setShortcut(QKeySequence("Ctrl+S"))
        file_menu.addSeparator()
        act_import_ts = file_menu.addAction("Импортировать из pob-redux .ts…")
        act_import_ts.triggered.connect(self._import_from_pobredux)
        act_import_ts.setShortcut(QKeySequence("Ctrl+I"))
        file_menu.addSeparator()
        act_glossary = file_menu.addAction("Сгенерировать глоссарий…")
        act_glossary.triggered.connect(self._generate_glossary)
        file_menu.addSeparator()
        act_exit = file_menu.addAction("Выход")
        act_exit.triggered.connect(self.close)
        act_exit.setShortcut(QKeySequence("Ctrl+Q"))

        tools_menu = menubar.addMenu("Инструменты")
        act_validate = tools_menu.addAction("Проверить pob-redux (bun run check)…")
        act_validate.triggered.connect(self._validate_pobredux)
        act_export_game = tools_menu.addAction(
            "Экспорт из ресурсов GGG (PyPoE/RePoE)…"
        )
        act_export_game.triggered.connect(self._run_game_export)
        act_export_all = tools_menu.addAction("Экспорт + проверка pob-redux")
        act_export_all.triggered.connect(self._export_and_validate)

        help_menu = menubar.addMenu("Справка")
        act_about = help_menu.addAction("О программе")
        act_about.triggered.connect(self._about)

    # ------------------------------------------------------------------ #
    # Actions
    # ------------------------------------------------------------------ #
    def _save_dict(self):
        self.dictionary.save()
        self.dict_tab.refresh()
        self._unsaved_changes = False
        self.statusBar().showMessage(
            f"Словарь сохранён ({len(self.dictionary.entries)} записей)", 3000
        )

    def _import_from_pobredux(self):
        if not self.pob_redux_lib or not self.pob_redux_lib.is_dir():
            QMessageBox.warning(
                self, "Папка не указана",
                "Сначала выберите папку src/lib pob-redux в меню Файл.",
            )
            return
        # Snapshot before import for rollback safety
        try:
            self.dictionary.snapshot("import_pobredux")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка снимка", str(exc))
            return
        self.statusBar().showMessage("Импорт из pob-redux .ts …")
        worker = ImportWorker(self.pob_redux_lib, self.dictionary, game=self.game_filter)
        worker.finished.connect(self._import_finished)
        worker.start()
        self._import_worker = worker

    @Slot(object)
    def _import_finished(self, result):
        if isinstance(result, Exception):
            self.statusBar().showMessage(f"Ошибка импорта: {result}")
            QMessageBox.critical(self, "Ошибка импорта", str(result))
            return
        if result.get("cancelled"):
            self.statusBar().showMessage("Импорт остановлен пользователем", 3000)
            return
        total = result.get("total", 0)
        added = result.get("added", 0)
        updated = result.get("updated", 0)
        self.dict_tab.refresh()
        self.statusBar().showMessage(
            f"Импорт завершён: {total} записей, добавлено {added}, обновлено {updated}"
        )
        self.mark_workflow_step("pobredux_imported")

    def _generate_glossary(self):
        glossary = generate_glossary(self.dictionary)
        try:
            save_glossary(glossary, self.glossary_path)
            self.statusBar().showMessage(
                f"Глоссарий сохранён: {len(glossary)} терминов → {self.glossary_path}",
                3000,
            )
            QMessageBox.information(
                self,
                "Глоссарий",
                f"Сгенерировано {len(glossary)} терминов.\nСохранено в:\n{self.glossary_path}",
            )
            self.mark_workflow_step("glossary")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка глоссария", str(exc))

    def _validate_pobredux(self):
        if not self.pob_redux_lib or not self.pob_redux_lib.is_dir():
            QMessageBox.warning(
                self, "Папка не указана",
                "Сначала выберите папку src/lib pob-redux.",
            )
            return
        from ..core.exporter import validate_pobredux

        root = self.pob_redux_lib.parent.parent
        self.statusBar().showMessage("Запуск bun run check …")
        result = validate_pobredux(root, check_only=True)
        if result["success"]:
            self.statusBar().showMessage("bun run check: OK", 3000)
            QMessageBox.information(self, "Проверка", "bun run check прошёл успешно.")
        else:
            self.statusBar().showMessage("bun run check: ОШИБКА", 3000)
            QMessageBox.critical(
                self,
                "Ошибка проверки",
                f"Код возврата: {result['returncode']}\n\nSTDERR:\n{result['stderr']}\n\nSTDOUT:\n{result['stdout']}",
            )

    def _export_and_validate(self):
        if not self.pob_redux_lib or not self.pob_redux_lib.is_dir():
            QMessageBox.warning(
                self, "Папка не указана",
                "Сначала выберите папку src/lib pob-redux.",
            )
            return
        self.statusBar().showMessage("Экспорт в pob-redux …")
        try:
            summary = export_and_validate(
                self.dictionary,
                self.pob_redux_lib,
                data_dir=self.data_dir,
                run_bun_check=True,
                run_bun_build=False,
                game=self.game_filter,
            )
            self.dict_tab.refresh()
            val = summary.get("bun_validation", {})
            if val.get("success"):
                self.statusBar().showMessage(
                    f"Экспорт + bun run check OK ({len(self.dictionary.entries)} записей)",
                    3000,
                )
            else:
                self.statusBar().showMessage("Экспорт OK, bun run check: ОШИБКА", 3000)
            QMessageBox.information(
                self,
                "Экспорт завершён",
                f".ts файлы экспортированы.\n"
                f"Записей: {len(self.dictionary.entries)}\n"
                f"bun run check: {'OK' if val.get('success') else 'ОШИБКА'}",
            )
            self.mark_workflow_step("exported")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка экспорта", str(exc))

    def _run_game_export(self):
        """Экспорт из ресурсов игры через PyPoE/RePoE."""
        from PySide6.QtWidgets import QInputDialog

        # Проверяем, что импорт из pob-redux был выполнен
        if not self.can_proceed_to('game_exported'):
            QMessageBox.warning(
                self, "Этап не завершён",
                "Сначала импортируйте переводы из pob-redux .ts файлов.\n"
                "Перейдите на вкладку «Парсинг» и импортируйте .ts файлы.",
            )
            return

        extractor_root, ok = QInputDialog.getText(
            self,
            "Путь к PoE2-Localization-Extractor",
            "Укажите путь к папке PoE2-Localization-Extractor:",
            text=str(Path.cwd()),
        )
        if not ok or not extractor_root:
            return

        extractor_root = Path(extractor_root)
        if not extractor_root.is_dir():
            QMessageBox.warning(
                self, "Папка не найдена",
                f"Не найдена папка:\n{extractor_root}",
            )
            return

        scripts = ["mods", "ui", "buffs", "base_items", "misc", "uniques", "stat_translations"]
        script, ok = QInputDialog.getItem(
            self, "Выберите скрипт экспорта",
            "Скрипт:", scripts, 0, False
        )
        if not ok:
            return
        output_dir = self.data_dir / "poe2_sources" / script
        self.statusBar().showMessage(f"Запуск экспорта {script} …")
        try:
            exporter = GameDataExporter(extractor_root=extractor_root)
            added, updated = exporter.export_and_import(
                script, output_dir, self.dictionary,
                game=self.game_filter, status="candidate",
            )
            self.dict_tab.refresh()
            self.statusBar().showMessage(
                f"Экспорт {script}: добавлено {added}, обновлено {updated}",
                3000,
            )
            QMessageBox.information(
                self,
                "Экспорт из ресурсов GGG",
                f"Скрипт: {script}\n"
                f"Добавлено: {added}, обновлено: {updated}\n"
                f"Выход: {output_dir}",
            )
            self.mark_workflow_step("game_exported")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка экспорта GGG", str(exc))

    def _load_settings(self):
        pob_redux = self._settings.value("pob_redux_lib", "")
        game = self._settings.value("game_filter", "poe2")
        nim_key = self._settings.value("nim_api_key", "")
        nim_endpoint = self._settings.value("nim_endpoint", "https://integrate.api.nvidia.com/v1")
        nim_model = self._settings.value("nim_model", "nvidia/riva-translate-4b-instruct-v2")
        if pob_redux and Path(pob_redux).is_dir():
            self.pob_redux_lib = Path(pob_redux)
            self.pob_redux_edit.setText(str(self.pob_redux_lib))
            self.compare_tab.set_lib_dir(self.pob_redux_lib)
            self.export_tab.set_lib_dir(self.pob_redux_lib)
        game_map = {"poe2": 0, "poe1": 1, "both": 2}
        self.game_filter = game if game in game_map else "poe2"
        self.game_combo.setCurrentIndex(game_map.get(self.game_filter, 0))
        self.nim_api_key = nim_key or ""
        self.nim_endpoint = nim_endpoint or "https://integrate.api.nvidia.com/v1"
        self.nim_model = nim_model or "nvidia/riva-translate-4b-instruct-v2"
        self.nim_key_edit.setText(self.nim_api_key)
        self.nim_model_edit.setText(self.nim_model)
        self.glossary_tab.set_glossary_path(self.glossary_path)
        self.dict_tab.set_llm_settings(
            api_key=self.nim_api_key,
            endpoint=self.nim_endpoint,
            model=self.nim_model,
            cache_path=self.data_dir / "llm_cache.json",
            target_lang="ru",
        )
        self._auto_detect_paths()

    def _update_pob_redux_version_label(self):
        """Refresh the pob-redux version label from package.json."""
        from ..core.autodetect import get_pob_redux_version

        ver = get_pob_redux_version(self.pob_redux_lib)
        if ver:
            self.dictionary.pob_redux_version = ver
            self.pob_redux_version_label.setText(f"pob-redux: {ver}")
            # Warn if the loaded dictionary targets a different pob-redux version
            compat = self.dictionary.check_version_compatibility(ver)
            if not compat["compatible"]:
                for w in compat["warnings"]:
                    self.statusBar().showMessage(w, 0)
        else:
            self.pob_redux_version_label.setText("pob-redux: —")

    def _auto_detect_paths(self):
        """Автоматически находит путь к pob-redux src/lib."""
        if self.pob_redux_lib is None:
            detected = find_pob_redux_lib()
            if detected:
                self.pob_redux_lib = detected
                self.pob_redux_edit.setText(str(detected))
                self.compare_tab.set_lib_dir(detected)
                self.export_tab.set_lib_dir(detected)
                self._save_settings()
                self._update_pob_redux_version_label()

    def _save_settings(self):
        self._settings.setValue(
            "pob_redux_lib", str(self.pob_redux_lib) if self.pob_redux_lib else ""
        )
        self._settings.setValue("game_filter", self.game_filter)
        self._settings.setValue("nim_api_key", self.nim_api_key)
        self._settings.setValue("nim_endpoint", self.nim_endpoint)
        self._settings.setValue("nim_model", self.nim_model)

    def mark_workflow_step(self, step: str):
        """Пометить этап как завершенный."""
        if step in self._workflow_state:
            self._workflow_state[step] = True
            self._update_workflow_ui()
            self._save_settings()

    def can_proceed_to(self, step: str) -> bool:
        """Проверить, можно ли перейти к следующему этапу.
        
        Порядок этапов:
        pobredux_import -> game_exported -> compared -> glossary -> exported
        """
        step_order = [
            "pobredux_imported",
            "game_exported",
            "compared",
            "glossary",
            "exported",
        ]
        
        if step not in step_order:
            return True
        
        step_idx = step_order.index(step)
        # Все предыдущие этапы должны быть завершены
        for prev_step in step_order[:step_idx]:
            if not self._workflow_state.get(prev_step, False):
                return False
        return True

    def _update_workflow_ui(self):
        """Обновить состояние UI в зависимости от пройденных этапов."""
        # Обновим вкладку сравнения - можно ли сканировать
        if hasattr(self, 'compare_tab'):
            can_compare = self._workflow_state.get("pobredux_imported", False) or \
                          self._workflow_state.get("game_exported", False)
            self.compare_tab.btn_scan.setEnabled(can_compare)
            self.compare_tab.btn_scan_patch.setEnabled(
                self._workflow_state.get("pobredux_imported", False)
            )

        # Обновим вкладку экспорта - можно ли экспортировать
        if hasattr(self, 'export_tab'):
            can_export = self._workflow_state.get("compared", False)
            self.export_tab.btn_export.setEnabled(can_export)

    def mark_unsaved(self):
        """Пометить словарь как имеющий несохранённые изменения."""
        self._unsaved_changes = True

    def _apply_dark_theme(self):
        """Apply dark theme to the application."""
        palette = QPalette()
        palette.setColor(QPalette.Window, QColor(53, 53, 53))
        palette.setColor(QPalette.WindowText, Qt.GlobalColor.white)
        palette.setColor(QPalette.Base, QColor(25, 25, 25))
        palette.setColor(QPalette.AlternateBase, QColor(53, 53, 53))
        palette.setColor(QPalette.ToolTipBase, Qt.GlobalColor.white)
        palette.setColor(QPalette.ToolTipText, Qt.GlobalColor.white)
        palette.setColor(QPalette.Text, Qt.GlobalColor.white)
        palette.setColor(QPalette.Button, QColor(53, 53, 53))
        palette.setColor(QPalette.ButtonText, Qt.GlobalColor.white)
        palette.setColor(QPalette.BrightText, Qt.GlobalColor.white)
        palette.setColor(QPalette.Link, QColor(42, 130, 218))
        palette.setColor(QPalette.Highlight, QColor(42, 130, 218))
        palette.setColor(QPalette.HighlightedText, Qt.GlobalColor.white)
        self.setPalette(palette)

    def closeEvent(self, event):
        """Auto-save dictionary before closing the application."""
        if self._unsaved_changes:
            reply = QMessageBox.question(
                self,
                "Несохранённые изменения",
                "Словарь был изменён. Сохранить изменения перед выходом?",
                QMessageBox.StandardButton.Save
                | QMessageBox.StandardButton.Discard
                | QMessageBox.StandardButton.Cancel,
                QMessageBox.StandardButton.Save,
            )
            if reply == QMessageBox.StandardButton.Save:
                self._save_dict()
                event.accept()
            elif reply == QMessageBox.StandardButton.Discard:
                event.accept()
            else:
                event.ignore()
                return
        super().closeEvent(event)

    def _about(self):
        QMessageBox.about(
            self,
            "О программе",
            "PoE: Словарь и патчер переводов v0.2.0\n"
            "Python + PySide6.\n"
            "Источники: клиенты PoE / PoE2 (через PyPoE/RePoE).\n"
            "Цель: pob-redux (src/lib/*.ts).",
        )