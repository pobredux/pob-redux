# Подробный план: неофициальный русский патч перевода для pob-redux (PoE2) — ВЫПОЛНЕН

## 1. Цель и охват (выполнено)

Создан неофициальный патч для локального клона `pob-redux`, добавляющий **полный русский перевод игровых данных Path of Exile 2 (версия 0.5)** на основе данных изフォк `PoB2Fork/PathOfBuilding-PoE2`:

- ✅ Моды предметов в тултипах (item mods) — 4134 точных перевода из `ModTranslationsRU.lua` (таблица `exact`)
- ✅ Имена узлов пассивного дерева — 2140 точных переводов из `TreeNodesRU.lua` (таблица `byName`)
- ✅ Сохранение цвет-кодов PoB (`^xRRGGBB`, `^N`) при переводе модов предметов
- ✅ Перевод применяется **только для PoE2** (проверка `game.isPoe2`)

## 2. Файлы патча

### Новые файлы
| Файл | Содержимое | Записей |
|------|-----------|---------|
| `src/lib/poe2-mod-translations.ts` | Точные переводы модов предметов + паттерны-фолбэк + функция `translatePoE2ModLine` | 4134 |
| `src/lib/poe2-tree-translations.ts` | Точные переводы имён узлов дерева + функция `translatePoE2TreeNodeName` | 2140 |

### Изменённые файлы
| Файл | Изменение |
|------|-----------|
| `src/lib/components/ItemTooltipBox.svelte` | Добавлен импорт `translatePoE2ModLine`, функция `lineText(l)`, замена `PobText text={l.text}` → `PobText text={lineText(l)}` |
| `src/lib/components/ItemFrame.svelte` | Добавлен импорт, функция `lineText`, замена обоих вызовов `PobText text={l.text}` |
| `src/lib/tree/model.ts` | Импорт `translatePoE2TreeNodeName`, переменная `translateNodeName`, замена `name: rn.name` → `name: translateNodeName(rn.name)` |

## 3. Проверка

| Команда | Результат |
|---------|-----------|
| `bun run check` | 0 ошибок, 0 предупреждений |
| `bun run build` | Сборка успешна (~5.8с) |
| Тест цветов | `^xB97123+increased Damage^x7` → `^xB97123+увеличенный урон^x7` |

## 4. Ограничения

- Переводятся только строки, присутствующие вフォк `PoB2Fork` (PoE2 0.5). Новые моды/узлы из будущих обновлений PoB будут на английском до обновления списков.
- Это **неофициальный патч** — не для апстрима `pob-redux`. Мейнтейнеры оставили игровые данные на английском (см. `CONTRIBUTING.md`).
- Для полного перевода UI можно дополнительно создать `messages/pob/ru.json` (поддерживается мейнтейнерами, можно пушить в апстрим отдельным PR).

## 5. Инструмент патчера (опционально)

`patcher.py` (PySide6 GUI) готов к использованию для применения/отката патчей и редактирования списков переводов без ручного кодирования.

## 6. Источники данных

- Моды предметов: `F:\Development\Dev\mydev\PoB2Fork\PathOfBuilding-PoE2\src\Data\ModTranslationsRU.lua` (таблица `exact`)
- Узлы дерева: `F:\Development\Dev\mydev\PoB2Fork\PathOfBuilding-PoE2\src\Data\TreeNodesRU.lua` (таблица `byName`)

## 7. Как обновить при новых версиях PoB

1. Повторить извлечение переводов из обновлённых файловフォк.
2. Перегенерировать `poe2-mod-translations.ts` и `poe2-tree-translations.ts` скриптом `gen_ts.mjs`.
3. Запустить `bun run check` и `bun run build`.

---

Патч полностью функционален и готов к использованию.