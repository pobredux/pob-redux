# План разработки приложения: PoE Translation Dictionary & Patcher

**Цель:** Создать приложение на Python + PySide6, которое парсит игровые данные Path of Exile / Path of Exile 2 (из форков PoB1Fork и PoB2Fork, а при необходимости — из ресурсов GGG через PyPoE/RePoE), строит многоязычный словарь терминов и генерирует точные переводы для патчера pob-redux.

**Язык реализации:** Python 3.11+  
**UI:** PySide6  
**Целевая игра:** PoE1 + PoE2 (с акцентом на PoE2 0.5)  
**Целевой патч:** pob-redux (`src/lib/poe2-mod-translations.ts`, `src/lib/poe2-tree-translations.ts` и аналогичные)

---

## 1. Источники данных

### 1.1 PoB2Fork (`F:\Development\Dev\mydev\PoB2Fork`)
| Путь | Что содержит | Для чего использовать |
|------|-------------|----------------------|
| `PoE2-Localization-Extractor/` | Экспортеры переводов из ресурсов GGG | Парсинг новых патчей игры, выгрузка модов, UI, статов, предметов, баффов |
| `PoE2-Localization-Extractor/PyPoE\` | Библиотека парсинга ресурсов GGG | Чтение `.dat`, манифестов, игровых ресурсов |
| `PoE2-Localization-Extractor/RePoE\` | Альтернативная библиотека парсинга | Резервный/дополнительный парсер |
| `PoE2-Localization-Extractor/exports\` | Уже выгруженные данные | Готовые словари для первичной загрузки |
| `PathOfBuilding-PoE2/src/Data/ModTranslationsRU.lua` | 4134 точных перевода модов предметов | Основной источник для `poe2-mod-translations.ts` |
| `PathOfBuilding-PoE2/src/Data/TreeNodesRU.lua` | 2140 точных переводов узлов дерева | Основной источник для `poe2-tree-translations.ts` |
| `PathOfBuilding-PoE2/src/Data/GemNamesRU.lua` | Переводы камней | Будущее расширение словаря |
| `PathOfBuilding-PoE2/src/Data/ItemNamesRU.lua` | Переводы предметов | Будущее расширение словаря |

### 1.2 PoB1Fork (`F:\Development\Dev\mydev\PoB1Fork`)
| Путь | Что содержит | Для чего использовать |
|------|-------------|----------------------|
| `PathOfBuilding/tools/ru_i18n/` | Генераторы и валидаторы переводов PoE1 | Шаблон для генерации новых переводов, валидация словарей |
| `PathOfBuilding/src/Data/ModTranslationsRU.lua` | Переводы модов PoE1 | Источник для словаря PoE1 |
| `PathOfBuilding/src/Data/UITranslationsRU.lua` | Переводы интерфейса PoE1 | Источник для словаря UI PoE1 |
| `docs-internal/TZ-09-PoE1-ModTranslations.md` | Техническое задание интеграции | Справочник по требованиям к интеграции |

### 1.3 pob-redux (цель патча)
- `src/lib/poe2-mod-translations.ts` — уже сгенерировано (4134 записи)
- `src/lib/poe2-tree-translations.ts` — уже сгенерировано (2140 записи)
- `src/lib/components/ItemTooltipBox.svelte`, `ItemFrame.svelte` — уже пропатчены
- `src/lib/tree/model.ts` — уже пропатчен

---

## 2. Архитектура приложения

Приложение состоит из четырёх слоёв:

```
┌─────────────────────────────────────────────────────────────┐
│  СЛОЙ UI (PySide6)                                          │
│  ├── Главное окно: выбор проекта (PoE1/PoE2), версия игры   │
│  ├── Вкладка "Словари": просмотр, редактирование, импорт    │
│  ├── Вкладка "Парсинг": запуск экспорта из файлов игры      │
│  ├── Вкладка "Проверка": сверка с pob-redux, пропуски       │
│  └── Вкладка "Экспорт": генерация .ts / .json для патчера   │
└─────────────────────────────────────────────────────────────┘
                          ↓
┌─────────────────────────────────────────────────────────────┐
│  СЛОЙ БИЗНЕС-ЛОГИКИ (Python)                                │
│  ├── DictionaryManager — хранение, поиск, объединение       │
│  ├── ParserEngine — запуск скриптов экспорта (PyPoE/RePoE)   │
│  ├── Comparator — сверка с pob-redux, поиск пропусков       │
│  └── Exporter — генерация TypeScript/JSON для патчера       │
└─────────────────────────────────────────────────────────────┘
                          ↓
┌─────────────────────────────────────────────────────────────┐
│  СЛОЙ ДАННЫХ                                                │
│  ├── master_dictionary.json — главный словарь (все языки)   │
│  ├── glossary.json — глоссарий терминов (Life → Здоровье)   │
│  ├── poe1_sources/, poe2_sources/ — сырые выгрузки          │
│  └── backups/ — резервные копии перед изменением            │
└─────────────────────────────────────────────────────────────┘
                          ↓
┌─────────────────────────────────────────────────────────────┐
│  ВНЕШНИЕ ИНСТРУМЕНТЫ                                        │
│  ├── PyPoE / RePoE — парсинг ресурсов GGG                   │
│  ├── LLM (опционально) — генерация переводов для новых строк│
│  └── pob-redux — целевой репозиторий для патча              │
└─────────────────────────────────────────────────────────────┘
```

---

## 3. Модули приложения (Python)

### 3.1 `core/dictionary.py`
- Класс `MasterDictionary` — загрузка, сохранение, поиск записей
- Структура записи:
  ```json
  {
    "en": "Increased Maximum Life",
    "ru": "Увеличение максимума здоровья",
    "category": "mod",      // mod | tree | gem | item | ui | stat
    "source": "ModTranslationsRU.lua",
    "game": "poe2",         // poe1 | poe2 | both
    "status": "verified",   // verified | candidate | needs-review
    "color_codes": false    // true если строка содержит ^x / ^N
  }
  ```
- Методы: `merge()`, `export_ts()`, `find_missing_in_pobredux()`

### 3.2 `core/parser.py`
- Обёртка над существующими скриптами `PoE2-Localization-Extractor/*.py`
- Запуск `export_mods_ru.py`, `export_ui_ru.py` и т.д. через `subprocess`
- Парсинг Lua-файлов `ModTranslationsRU.lua`, `TreeNodesRU.lua` через регулярные выражения
- Нормализация строк (удаление дублей, обрезка запятых в конце)

### 3.3 `core/comparator.py`
- Сравнение `master_dictionary.json` с текущим содержимым `pob-redux/src/lib/poe2-*-translations.ts`
- Поиск строк, присутствующих в игре, но отсутствующих в патче
- Выделение строк, которые изменились в новой версии игры

### 3.4 `core/exporter.py`
- Генерация TypeScript-файлов (`poe2-mod-translations.ts` и т.д.)
- Генерация JSON-словаря для патчера
- Формирование резервных копий перед записью

### 3.5 `core/llm_adapter.py` (опционально)
- Интерфейс к локальной модели (NLLB, Qwen, Nemotron-Mini) или NVIDIA NIM API
- Генерация перевода для строк, которых нет в словаре
- Промпт: "Переведи мод предмета Path of Exile 2 на русский. Сохраняй терминологию игры. Не добавляй пояснений."

---

## 4. Интерфейс PySide6

### 4.1 Главное окно (`MainWindow`)
- Меню: Файл (Открыть папку pob-redux, Сохранить, Экспорт), Справка
- Статусная строка: количество записей, статус последней операции

### 4.2 Вкладка "Словари" (`DictionaryTab`)
- Таблица записей: EN | RU | Категория | Игра | Источник | Статус
- Поиск и фильтр по полям
- Редактирование ячеек прямо в таблице
- Кнопки: "Добавить запись", "Удалить", "Проверить орфографию"

### 4.3 Вкладка "Парсинг" (`ParserTab`)
- Выбор источника: PoB1Fork, PoB2Fork, GGG клиент (через PyPoE)
- Выбор типа данных: моды, дерево, камни, предметы, UI, статы
- Кнопка "Запустить экспорт"
- Лог выполнения в реальном времени (QTextEdit)
- Прогресс-бар

### 4.4 Вкладка "Проверка" (`CompareTab`)
- Выбор целевой папки pob-redux
- Автоматическое сканирование `src/lib/poe2-*-translations.ts`
- Отчёт: "В словаре: N, В патче: M, Пропущено: K"
- Список пропущенных строк с кнопкой "Добавить в словарь"

### 4.5 Вкладка "Экспорт" (`ExportTab`)
- Выбор целевых файлов для генерации
- Настройка пути к pob-redux
- Кнопка "Экспортировать в pob-redux"
- Создание резервных копий в `backups/`

---

## 4. Формат данных

### master_dictionary.json
```json
{
  "version": "1.0",
  "game": "poe2",
  "updated": "2026-12-07T19:30:00",
  "entries": [
    {
      "en": "Increased Maximum Life",
      "ru": "Увеличение максимума здоровья",
      "category": "mod",
      "source": "ModTranslationsRU.lua",
      "status": "verified"
    },
    {
      "en": "Life",
      "ru": "Здоровье",
      "category": "tree",
      "source": "TreeNodesRU.lua",
      "status": "verified"
    }
  ]
}
```

### glossary.json
```json
{
  "Life": "Здоровье",
  "Mana": "Мана",
  "Critical Chance": "Шанс критического удара",
  "Resistance": "Сопротивление"
}
```

---

## 5. Этапы разработки

### Этап 1: Инфраструктура и загрузка существующих данных (1–2 дня)
- Создать структуру проекта на Python
- Реализовать `DictionaryManager` с загрузкой `master_dictionary.json`
- Импортировать существующие 4134 + 2140 записи из уже сгенерированных `.ts` файлов (или обратно из Lua-источников)
- Настроить PySide6 каркас приложения (главное окно, навигация)

### Этап 2: Парсер источников (2–3 дня)
- Реализовать парсер Lua-файлов `ModTranslationsRU.lua`, `TreeNodesRU.lua`, `GemNamesRU.lua`, `ItemNamesRU.lua`
- Интеграция со скриптами `PoE2-Localization-Extractor` для выгрузки из ресурсов GGG
- Нормализация и дедупликация строк
- Сохранение в `master_dictionary.json`

### Этап 3: UI PySide6 (3–4 дня)
- Главное окно с вкладками
- Таблица словаря с редактированием
- Вкладка парсинга с логом
- Вкладка сравнения с pob-redux
- Вкладка экспорта с бэкапами

### Этап 4: Сверка и генерация патча (2 дня)
- Сравнение словаря с текущими `.ts` файлами pob-redux
- Генерация обновлённых `poe2-mod-translations.ts`, `poe2-tree-translations.ts`
- Генерация reserva копий
- Валидация синтаксиса TypeScript (вызов `bun run check` из Python через `subprocess`)

### Этап 5: Опционально — LLM fallback (1–2 дня)
- Интеграция с локальной моделью (NLLB / Qwen / Nemotron-Mini) через `ctranslate2` или `llama.cpp`
- Или через NVIDIA NIM API
- Автогенерация перевода для новых строк с пометкой `status: candidate`

### Этап 6: Тестирование и отладка (2–3 дня)
- Прогон на реальных данных PoE2 0.5
- Проверка сохранения цвет-кодов `^xRRGGBB`
- Сверка с pob-redux: `bun run check` и `bun run build`
- Пользовательское тестирование интерфейса

---

## 6. Связь с патчером pob-redux

Приложение generates файлы, которые 직접 копируются в `F:\Development\Dev\pob-redux\src\lib\`:

| Исходник | Целевой файл в pob-redux |
|----------|-------------------------|
| `master_dictionary.json` (category=mod) | `src/lib/poe2-mod-translations.ts` |
| `master_dictionary.json` (category=tree) | `src/lib/poe2-tree-translations.ts` |
| `master_dictionary.json` (category=gem) | `src/lib/poe2-gem-translations.ts` (будущее) |
| `master_dictionary.json` (category=item) | `src/lib/poe2-item-translations.ts` (будущее) |

После копирования в pob-redux пользователь запускает `bun run check` и `bun run build` для проверки.

---

## 7. Риски и ограничения

| Риск | Митигация |
|------|-----------|
| Строки в pob-redux могут не точным совпадением с Lua-источником | Регулярная сверка через `Comparator`; фолбэк на паттерны (как в текущем `translatePoE2ModLine`) |
| Цвет-коды `^xRRGGBB` могут потеряться при экспорте | Хранить флаг `color_codes` в записи; экспортировать с сохранением кодов |
| Новые патчи игры добавляют тысячи строк | Использовать `PoE2-Localization-Extractor` для перевыгрузки; LLM для предварительного перевода новых строк |
| PySide6 доступен не на всех платформах одинаково | Тестировать на Windows (целевая платформа pob-redux) |

---

## 8. Готовность к старту

Уже готово:
- `src/lib/poe2-mod-translations.ts` (4134 записи) — в pob-redux
- `src/lib/poe2-tree-translations.ts` (2140 записи) — в pob-redux
- Инструменты парсинга в `PoB2Fork\PoE2-Localization-Extractor\`
- Инструменты валидации в `PoB1Fork\PathOfBuilding\tools\ru_i18n\`

Необходимо:
- Создать репозиторий/папку для нового приложения на Python
- Написать `core/dictionary.py` и `core/parser.py`
- Создать главное окно PySide6

---

## 9. Команда и ответственность

- Разработка приложения: пользователь (с помощью AI-ассистента)
- Источники переводов: PoB1Fork, PoB2Fork
- Цель: pob-redux

---

*План составлен на основе анализа папок PoB1Fork и PoB2Fork, а также текущего состояния репозитория pob-redux.*