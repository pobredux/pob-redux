"""UI: вкладка «Словари» — просмотр, редактирование, фильтрация записей."""

from __future__ import annotations

import json
from pathlib import Path
from typing import Optional

from PySide6.QtCore import QThread, Qt, Signal, Slot
from PySide6.QtGui import QKeySequence, QShortcut
from PySide6.QtCore import QThread, Qt, Signal, Slot
from PySide6.QtGui import QColor, QKeySequence, QShortcut
from PySide6.QtWidgets import (
    QAbstractItemView,
    QCheckBox,
    QComboBox,
    QFileDialog,
    QHBoxLayout,
    QHeaderView,
    QLineEdit,
    QMenu,
    QMessageBox,
    QProgressBar,
    QPushButton,
    QTableWidget,
    QTableWidgetItem,
    QVBoxLayout,
    QWidget,
)

from ..core.dictionary import (
    CATEGORIES,
    GAMES,
    STATUSES,
    DictionaryEntry,
    MasterDictionary,
)
from ..core.glossary import generate_glossary
from ..core.llm_adapter import build_adapter

COLUMNS = ["EN", "RU", "Категория", "Игра", "Источник", "Статус", "Цвет-коды"]


class AutoTranslateWorker(QThread):
    """Worker for auto-translating needs-translation entries via LLM."""

    log = Signal(str)
    progress = Signal(int, int)
    finished = Signal(int)  # number translated

    def __init__(
        self,
        dictionary: MasterDictionary,
        adapter_kind: str,
        api_key: str = "",
        endpoint: str = "",
        model: str = "",
        cache_path: Optional[Path] = None,
        patch_translations: Optional[dict[str, str]] = None,
        glossary: Optional[dict[str, str]] = None,
        few_shots: Optional[list[tuple[str, str]]] = None,
        target_lang: str = "ru",
    ):
        super().__init__()
        self.dictionary = dictionary
        self.adapter_kind = adapter_kind
        self.api_key = api_key
        self.endpoint = endpoint
        self.model = model
        self.cache_path = cache_path
        self.patch_translations = patch_translations or {}
        self.glossary = glossary or {}
        self.few_shots = few_shots or []
        self.target_lang = target_lang
        self._cancelled = False

    def cancel(self):
        self._cancelled = True

    def run(self):
        try:
            adapter_kwargs: dict = {}
            if self.adapter_kind == "nim":
                adapter_kwargs["base_url"] = self.endpoint or "https://integrate.api.nvidia.com/v1"
                adapter_kwargs["api_key"] = self.api_key
                if self.model:
                    adapter_kwargs["model"] = self.model
            elif self.adapter_kind in ("local", "llama_cpp"):
                adapter_kwargs["endpoint"] = self.endpoint
                if self.model:
                    adapter_kwargs["model"] = self.model

            adapter = build_adapter(
                self.adapter_kind,
                cache_path=self.cache_path,
                **adapter_kwargs,
            )
            candidate_entries = [
                e for e in self.dictionary.entries if e.status == "needs-translation"
            ]
            total = len(candidate_entries)
            if total == 0:
                self.finished.emit(0)
                return

            translated = 0
            skipped_in_patch = 0
            for i, entry in enumerate(candidate_entries):
                if self._cancelled:
                    break
                # D: skip if this English string already has a translation in the patch.
                if entry.en in self.patch_translations:
                    skipped_in_patch += 1
                    continue
                ru = adapter.translate(
                    entry.en,
                    context=entry.category or "mod",
                    glossary=self.glossary,
                    few_shots=self.few_shots,
                    target_lang=self.target_lang,
                )
                if ru:
                    entry.ru = ru
                    entry.status = "needs-review"  # LLM output needs human review
                    entry.color_codes = bool(
                        entry.color_codes
                        or re.compile(r"\^x[0-9A-Fa-f]{6}|\^N").search(ru)
                    )
                    translated += 1
                self.progress.emit(i + 1, total)
                self.log.emit(f"  {entry.en} -> {ru or '(пропуск)'}")

            self.dictionary.save()
            self.finished.emit(translated)
        except Exception as exc:  # noqa: BLE001
            self.finished.emit(-1)
            self.log.emit(f"!!! Ошибка: {exc}")


class DictionaryTab(QWidget):
    """Вкладка «Словари» — просмотр, редактирование, фильтрация записей."""

    def __init__(self, dictionary: MasterDictionary, parent=None):
        super().__init__(parent)
        self.dictionary = dictionary
        self._shown: list[DictionaryEntry] = []
        self.game_filter: str = "poe2"
        self._llm_api_key: str = ""
        self._llm_endpoint: str = ""
        self._llm_model: str = ""
        self._llm_target_lang: str = "ru"
        self._cache_path: Path | None = None

        layout = QVBoxLayout(self)

        # --- Filter bar ---
        filter_layout = QHBoxLayout()
        self.search_edit = QLineEdit()
        self.search_edit.setPlaceholderText("Поиск по EN / RU …")
        self.search_edit.textChanged.connect(self._apply_filter)
        filter_layout.addWidget(self.search_edit)

        self.cat_filter = QLineEdit()
        self.cat_filter.setPlaceholderText("Категория (mod/tree/…)")
        self.cat_filter.setMaxLength(20)
        self.cat_filter.textChanged.connect(self._apply_filter)
        filter_layout.addWidget(self.cat_filter)

        self.status_filter = QComboBox()
        self.status_filter.addItem("Все статусы", "")
        for s in STATUSES:
            self.status_filter.addItem(s, s)
        self.status_filter.currentIndexChanged.connect(self._apply_filter)
        filter_layout.addWidget(self.status_filter)

        self.chk_untranslated_only = QCheckBox("Только без перевода")
        self.chk_untranslated_only.stateChanged.connect(self._apply_filter)
        filter_layout.addWidget(self.chk_untranslated_only)

        self.btn_refresh = QPushButton("Обновить")
        self.btn_refresh.clicked.connect(self.refresh)
        filter_layout.addWidget(self.btn_refresh)

        # LLM adapter for auto-translation
        self.llm_combo = QComboBox()
        self.llm_combo.addItems(["Без LLM (ручной перевод)", "NLLB (локально)", "NVIDIA NIM API", "llama.cpp / локальный"])
        self.llm_combo.setToolTip("Выберите модель для автоперевода")
        filter_layout.addWidget(self.llm_combo)

        self.btn_autotranslate = QPushButton("Автоперевод needs-translation")
        self.btn_autotranslate.clicked.connect(self._autotranslate)
        self.btn_autotranslate.setToolTip("Перевести записи со статусом needs-translation выбранной моделью")
        filter_layout.addWidget(self.btn_autotranslate)

        layout.addLayout(filter_layout)

        # --- Table ---
        self.table = QTableWidget(0, len(COLUMNS))
        self.table.setHorizontalHeaderLabels(COLUMNS)
        self.table.setAlternatingRowColors(True)
        self.table.setSelectionBehavior(QAbstractItemView.SelectRows)
        self.table.setSelectionMode(QAbstractItemView.ExtendedSelection)
        self.table.horizontalHeader().setSectionResizeMode(QHeaderView.Stretch)
        self.table.verticalHeader().setVisible(False)
        self.table.cellChanged.connect(self._on_cell_changed)
        self.table.setContextMenuPolicy(Qt.ContextMenuPolicy.CustomContextMenu)
        self.table.customContextMenuRequested.connect(self._show_context_menu)
        layout.addWidget(self.table)

        # --- Progress bar for auto-translate ---
        self.progress = QProgressBar()
        self.progress.setRange(0, 100)
        self.progress.setValue(0)
        self.progress.hide()
        layout.addWidget(self.progress)

        # --- Buttons ---
        btn_layout = QHBoxLayout()
        self.btn_add = QPushButton("Добавить запись")
        self.btn_add.clicked.connect(self._add_entry)
        btn_layout.addWidget(self.btn_add)

        self.btn_delete = QPushButton("Удалить выбранные")
        self.btn_delete.clicked.connect(self._delete_selected)
        btn_layout.addWidget(self.btn_delete)

        self.btn_copy_en_to_ru = QPushButton("Копировать EN → RU")
        self.btn_copy_en_to_ru.clicked.connect(self._copy_en_to_ru)
        self.btn_copy_en_to_ru.setToolTip("Копировать EN в RU для выделенных строк")
        btn_layout.addWidget(self.btn_copy_en_to_ru)

        self.btn_save = QPushButton("Сохранить словарь")
        self.btn_save.clicked.connect(self._save)
        btn_layout.addWidget(self.btn_save)

        self.btn_import = QPushButton("Импортировать переводы JSON")
        self.btn_import.clicked.connect(self._import_translations)
        btn_layout.addWidget(self.btn_import)

        self.btn_export = QPushButton("Экспортировать переводы JSON")
        self.btn_export.clicked.connect(self._export_translations)
        btn_layout.addWidget(self.btn_export)

        self.btn_snapshot = QPushButton("Снимок")
        self.btn_snapshot.clicked.connect(self._snapshot)
        self.btn_snapshot.setToolTip("Создать резервную копию словаря")
        btn_layout.addWidget(self.btn_snapshot)

        self.btn_rollback = QPushButton("Откат")
        self.btn_rollback.clicked.connect(self._rollback)
        self.btn_rollback.setToolTip("Восстановить последний снимок")
        btn_layout.addWidget(self.btn_rollback)

        layout.addLayout(btn_layout)

        self.refresh()

        # Горячие клавиши
        self._setup_keyboard_shortcuts()

        # Горячая клавиша Ctrl+A для выделения всех записей в таблице
        self.select_all_shortcut = QShortcut(QKeySequence("Ctrl+A"), self.table)
        self.select_all_shortcut.activated.connect(self._select_all_rows)

    # ------------------------------------------------------------------ #
    def set_game_filter(self, game: str):
        self.game_filter = game

    def set_llm_settings(
        self,
        api_key: str = "",
        endpoint: str = "",
        model: str = "",
        cache_path: Optional[Path] = None,
        target_lang: str = "ru",
    ):
        """Set LLM adapter settings from MainWindow."""
        self._llm_api_key = api_key
        self._llm_endpoint = endpoint
        self._llm_model = model
        self._llm_target_lang = target_lang
        self._cache_path = cache_path

    # ------------------------------------------------------------------ #
    # Data
    # ------------------------------------------------------------------ #
    def refresh(self):
        self.table.blockSignals(True)
        self.table.setRowCount(0)
        query = self.search_edit.text().strip()
        cat_query = self.cat_filter.text().strip().lower()
        status_filter = self.status_filter.currentData()
        only_untranslated = self.chk_untranslated_only.isChecked()

        entries = self.dictionary.search(query) if query else list(self.dictionary.entries)
        if cat_query:
            entries = [e for e in entries if e.category.lower().startswith(cat_query)]
        if status_filter:
            entries = [e for e in entries if e.status == status_filter]
        if only_untranslated:
            entries = [e for e in entries if not e.ru or e.status == "needs-translation"]

        self._shown = entries
        self.table.setRowCount(len(entries))
        for row, entry in enumerate(entries):
            self._fill_row(row, entry)
        self.table.blockSignals(False)
        self._status(len(entries))

    def _fill_row(self, row: int, entry: DictionaryEntry):
        values = [
            entry.en,
            entry.ru,
            entry.category,
            entry.game,
            entry.source,
            entry.status,
            "да" if entry.color_codes else "нет",
        ]
        for col, text in enumerate(values):
            item = QTableWidgetItem(text)
            if col in (0, 1):
                item.setFlags(item.flags() | Qt.ItemIsEditable)
            self.table.setItem(row, col, item)
        # Подсветка строк без перевода
        if not entry.ru or entry.status == "needs-translation":
            for col in range(self.table.columnCount()):
                item = self.table.item(row, col)
                if item:
                    item.setBackground(QColor(255, 200, 200))  # светло-красный

    def _status(self, count: int):
        # status bar updated by main window; keep a local hint via parent
        pass

    # ------------------------------------------------------------------ #
    # Actions
    # ------------------------------------------------------------------ #
    @Slot()
    def _apply_filter(self):
        self.refresh()

    @Slot(int, int)
    def _on_cell_changed(self, row: int, column: int):
        if self.table.signalsBlocked():
            return
        if row < 0 or row >= len(self._shown):
            return
        entry = self._shown[row]
        item = self.table.item(row, column)
        if item is None:
            return
        value = item.text()
        if column == 0:
            entry.en = value
        elif column == 1:
            entry.ru = value
        elif column == 2:
            entry.category = value if value in CATEGORIES else entry.category
        elif column == 3:
            entry.game = value if value in GAMES else entry.game
        elif column == 4:
            entry.source = value
        elif column == 5:
            entry.status = value if value in STATUSES else entry.status

    @Slot()
    def _add_entry(self):
        entry = DictionaryEntry(en="", ru="", category="mod", game="poe2", status="candidate")
        self.dictionary.entries.append(entry)
        self._shown.append(entry)
        row = self.table.rowCount()
        self.table.insertRow(row)
        self._fill_row(row, entry)
        self.table.editItem(self.table.item(row, 0))
        # Mark unsaved changes
        mw = self.parent()
        if mw and hasattr(mw, 'mark_unsaved'):
            mw.mark_unsaved()

    @Slot()
    def _delete_selected(self):
        rows = sorted({i.row() for i in self.table.selectedIndexes()}, reverse=True)
        if not rows:
            return
        for row in rows:
            if 0 <= row < len(self._shown):
                entry = self._shown[row]
                self.dictionary.entries.remove(entry)
        self.refresh()
        # Mark unsaved changes
        mw = self.parent()
        if mw and hasattr(mw, 'mark_unsaved'):
            mw.mark_unsaved()

    @Slot()
    def _save(self):
        self.dictionary.save()
        QMessageBox.information(
            self, "Сохранено",
            f"Словарь сохранён ({len(self.dictionary.entries)} записей).",
        )

    def _setup_keyboard_shortcuts(self):
        """Настройка горячих клавиш для быстрого редактирования."""
        # Enter - редактировать текущую ячейку EN/RU
        enter_shortcut = QShortcut(QKeySequence(Qt.Key.Key_Return), self.table)
        enter_shortcut.activated.connect(self._edit_current_cell)
        
        # Ctrl+D - заполнить из ячейки выше (заполнить вниз)
        fill_down_shortcut = QShortcut(QKeySequence("Ctrl+D"), self.table)
        fill_down_shortcut.activated.connect(self._fill_down)
        
        # Ctrl+C - скопировать выделенное
        copy_shortcut = QShortcut(QKeySequence.StandardKey.Copy, self.table)
        copy_shortcut.activated.connect(self._copy_cell_value)
        
        # Ctrl+V - вставить из буфера обмена
        paste_shortcut = QShortcut(QKeySequence.StandardKey.Paste, self.table)
        paste_shortcut.activated.connect(self._paste_from_clipboard)

    def _show_context_menu(self, position):
        """Показать контекстное меню для таблицы."""
        menu = QMenu(self)
        
        copy_en_action = menu.addAction("Копировать EN")
        copy_en_action.triggered.connect(self._copy_en_to_clipboard)
        
        copy_ru_action = menu.addAction("Копировать RU")
        copy_ru_action.triggered.connect(self._copy_ru_to_clipboard)
        
        copy_en_to_ru_action = menu.addAction("Копировать EN → RU")
        copy_en_to_ru_action.triggered.connect(self._copy_en_to_ru)
        
        paste_action = menu.addAction("Вставить RU")
        paste_action.triggered.connect(self._paste_from_clipboard)
        
        menu.addSeparator()
        
        delete_row_action = menu.addAction("Удалить строку")
        delete_row_action.triggered.connect(self._delete_selected_rows)
        
        menu.exec(self.table.viewport().mapToGlobal(position))

    def _copy_en_to_ru(self):
        """Копировать EN в RU для выделенных строк."""
        rows = sorted({i.row() for i in self.table.selectedIndexes()})
        if not rows:
            return
        
        count = 0
        for row in rows:
            if row < len(self._shown):
                entry = self._shown[row]
                if not entry.ru:  # Только если RU пустое
                    entry.ru = entry.en
                    count += 1
        
        if count > 0:
            self.dictionary.save()
            self.refresh()
            mw = self.parent()
            if mw and hasattr(mw, 'mark_unsaved'):
                mw.mark_unsaved()
            QMessageBox.information(
                self, "Копирование EN → RU",
                f"Скопировано {count} записей.",
            )

    def _copy_en_to_clipboard(self):
        """Копировать EN выбранной строки в буфер обмена."""
        row = self.table.currentRow()
        if 0 <= row < len(self._shown):
            from PySide6.QtWidgets import QApplication
            QApplication.clipboard().setText(self._shown[row].en)

    def _copy_ru_to_clipboard(self):
        """Копировать RU выбранной строки в буфер обмена."""
        row = self.table.currentRow()
        if 0 <= row < len(self._shown):
            from PySide6.QtWidgets import QApplication
            QApplication.clipboard().setText(self._shown[row].ru)

    def _copy_cell_value(self):
        """Копировать значение текущей ячейки в буфер обмена."""
        row = self.table.currentRow()
        col = self.table.currentColumn()
        if 0 <= row < len(self._shown) and col is not None:
            item = self.table.item(row, col)
            if item:
                from PySide6.QtWidgets import QApplication
                QApplication.clipboard().setText(item.text())

    def _paste_from_clipboard(self):
        """Вставить из буфера обмена в текущую ячейку."""
        from PySide6.QtWidgets import QApplication
        clipboard_text = QApplication.clipboard().text()
        row = self.table.currentRow()
        col = self.table.currentColumn()
        if 0 <= row < len(self._shown) and col is not None:
            item = self.table.item(row, col)
            if item:
                item.setText(clipboard_text)
                self.table.editItem(item)

    def _edit_current_cell(self):
        """Редактировать текущую ячейку (Enter)."""
        row = self.table.currentRow()
        col = self.table.currentColumn()
        if 0 <= row < len(self._shown) and col is not None:
            self.table.editItem(self.table.item(row, col))

    def _fill_down(self):
        """Заполнить выбранные ячейки значением из первой выбранной строки."""
        rows = sorted({i.row() for i in self.table.selectedIndexes()})
        if len(rows) < 2:
            return
        
        first_row = rows[0]
        col = self.table.currentColumn()
        if col is None or col < 0:
            return
        
        first_item = self.table.item(first_row, col)
        if not first_item:
            return
        
        value = first_item.text()
        for row in rows[1:]:
            item = self.table.item(row, col)
            if item:
                item.setText(value)
                self.table.editItem(item)

    def _delete_selected_rows(self):
        """Удалить выбранные строки."""
        self._delete_selected()

    @Slot()
    def _import_translations(self):
        """Импортировать переводы из JSON файла (формат pob-redux messages/ru.json)."""
        path, _ = QFileDialog.getOpenFileName(
            self, "Импортировать переводы из JSON", str(Path.cwd()),
            "JSON (*.json);;Все файлы (*)"
        )
        if not path:
            return
        try:
            with open(path, "r", encoding="utf-8") as fh:
                imported = json.load(fh)
        except Exception as exc:
            QMessageBox.critical(self, "Ошибка чтения файла", str(exc))
            return

        updated = 0
        skipped = 0
        for en_text, ru_text in imported.items():
            found = False
            for entry in self.dictionary.entries:
                if entry.en == en_text:
                    entry.ru = ru_text
                    if entry.status == "needs-translation":
                        entry.status = "needs-review"
                    found = True
                    updated += 1
                    break
            if not found:
                skipped += 1

        self.dictionary.save()
        self.refresh()
        QMessageBox.information(
            self, "Импорт завершён",
            f"Обновлено записей: {updated}\n"
            f"Не найдено в словаре: {skipped}\n"
            f"Всего в словаре: {len(self.dictionary.entries)}",
        )
        mw = self.parent()
        if mw and hasattr(mw, 'mark_unsaved'):
            mw.mark_unsaved()

    @Slot()
    def _export_translations(self):
        """Экспортировать переводы в JSON (формат pob-redux messages/ru.json)."""
        path, _ = QFileDialog.getSaveFileName(
            self, "Экспортировать переводы в JSON", str(Path.cwd() / "translations_ru.json"),
            "JSON (*.json);;Все файлы (*)"
        )
        if not path:
            return

        exported = {}
        for e in self.dictionary.entries:
            if e.ru:  # только записи с переводом
                exported[e.en] = e.ru

        try:
            with open(path, "w", encoding="utf-8") as fh:
                json.dump(exported, fh, ensure_ascii=False, indent=2)
        except Exception as exc:
            QMessageBox.critical(self, "Ошибка сохранения", str(exc))
            return

        QMessageBox.information(
            self, "Экспорт завершён",
            f"Экспортировано переводов: {len(exported)}\n"
            f"Файл: {path}",
        )

    @Slot()
    def _select_all_rows(self):
        """Выделить все строки в таблице по горячей клавише Ctrl+A."""
        self.table.selectAll()

    @Slot()
    def _snapshot(self):
        """Create a manual snapshot of the current dictionary state."""
        try:
            snap_path = self.dictionary.snapshot()
            QMessageBox.information(
                self, "Снимок создан",
                f"Снимок сохранён:\n{snap_path}",
            )
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка снимка", str(exc))

    @Slot()
    def _rollback(self):
        """Restore from the most recent snapshot."""
        snaps = self.dictionary.list_snapshots()
        if not snaps:
            QMessageBox.warning(
                self, "Нет снимков",
                "Нет сохранённых снимков для отката.",
            )
            return
        latest = snaps[0]
        reply = QMessageBox.question(
            self, "Откат",
            f"Восстановить словарь из снимка:\n{latest.name}\n\n"
            f"Все изменения после этого снимка будут потеряны.",
        )
        if reply != QMessageBox.StandardButton.Yes:
            return
        try:
            count = self.dictionary.restore(latest)
            self.refresh()
            QMessageBox.information(
                self, "Откат выполнен",
                f"Восстановлено {count} записей из снимка:\n{latest.name}",
            )
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка отката", str(exc))

    @Slot()
    def _autotranslate(self):
        kind_map = {
            0: "dummy",
            1: "nllb",
            2: "nim",
            3: "local",
        }
        kind = kind_map.get(self.llm_combo.currentIndex(), "dummy")

        if kind == "dummy":
            QMessageBox.information(
                self, "LLM не выбран",
                "Выберите реальную модель LLM для автоперевода.\n"
                "Сейчас установлен 'Без LLM' — перевод не выполнится.",
            )
            return

        # Build patch translations (entries already in pob-redux .ts -> verified)
        patch_translations: dict[str, str] = {}
        for e in self.dictionary.entries:
            if e.status == "verified" and e.ru:
                patch_translations[e.en] = e.ru

        # A: build glossary from the dictionary (verified + candidate with ru)
        glossary = generate_glossary(self.dictionary)

        # B: few-shot examples from verified entries with non-empty RU
        few_shots: list[tuple[str, str]] = []
        for e in self.dictionary.entries:
            if e.status == "verified" and e.ru:
                few_shots.append((e.en, e.ru))
                if len(few_shots) >= 8:
                    break

        candidate_entries = [
            e for e in self.dictionary.entries if e.status == "needs-translation"
        ]
        # D: filter out those already in patch
        candidates_to_translate = [
            e for e in candidate_entries if e.en not in patch_translations
        ]
        candidate_count = len(candidates_to_translate)

        if candidate_count == 0:
            QMessageBox.information(
                self, "Нет задач",
                "Все записи уже имеют перевод (статус verified / candidate / needs-review)\n"
                "или уже присутствуют в pob-redux .ts.",
            )
            return

        reply = QMessageBox.question(
            self, "Автоперевод",
            f"Перевести {candidate_count} записей со статусом 'needs-translation'?\n"
            f"Модель: {self.llm_combo.currentText()}\n"
            "Результаты будут помечены как 'needs-review' (требуют проверки).",
        )
        if reply != QMessageBox.StandardButton.Yes:
            return

        self.btn_autotranslate.setEnabled(False)
        self.progress.show()
        self.progress.setValue(0)

        # Create snapshot before auto-translate for rollback safety
        try:
            self.dictionary.snapshot("autotranslate")
        except Exception as exc:  # noqa: BLE001
            QMessageBox.critical(self, "Ошибка снимка", str(exc))
            self.btn_autotranslate.setEnabled(True)
            self.progress.hide()
            return

        cache_path = self._cache_path or Path("data/llm_cache.json")

        self.worker = AutoTranslateWorker(
            self.dictionary,
            kind,
            api_key=self._llm_api_key,
            endpoint=self._llm_endpoint,
            model=self._llm_model,
            cache_path=cache_path,
            patch_translations=patch_translations,
            glossary=glossary,
            few_shots=few_shots,
            target_lang=self._llm_target_lang,
        )
        self.worker.log.connect(self._llm_log)
        self.worker.progress.connect(self._llm_progress)
        self.worker.finished.connect(self._llm_finished)
        self.worker.start()

    def _llm_log(self, text: str):
        # Could log to a dedicated area; for now print to status via parent
        pass

    def _llm_progress(self, current: int, total: int):
        if total > 0:
            self.progress.setValue(int(current / total * 100))

    def _llm_finished(self, count: int):
        self.progress.hide()
        self.btn_autotranslate.setEnabled(True)
        self.refresh()
        # Mark unsaved changes after autotranslation
        mw = self.parent()
        if mw and hasattr(mw, 'mark_unsaved'):
            mw.mark_unsaved()
        if count < 0:
            QMessageBox.critical(self, "Ошибка LLM", "Автоперевод завершился с ошибкой.")
        else:
            QMessageBox.information(
                self, "Автоперевод завершён",
                f"Переведено записей: {count}\n"
                "Все новые переводы имеют статус 'needs-review' — проверьте их перед экспортом.",
            )
        self.worker = None