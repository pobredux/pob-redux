# Руководство по переводу отсутствующих строк UI (ru.json)

В этом документе собраны **275 ключей**, которых нет в `messages/ru.json`, но есть в `messages/en.json`.  
При отсутствии перевода pob-redux показывает английский текст (по правилам Paraglide JS).

## Как использовать этот документ

1. Найдите категорию и ключ.
2. Переведите английское значение на русский.
3. Добавьте строку в `messages/ru.json` в формате:

   ```json
   "ключ": "перевод",
   ```

   Важно: оставляйте все плейсхолдеры `{placeholder}` без изменений.
4. После редактирования запустите проверку:

   ```bash
   bun run check
   ```

---

## Категория: `tts` (12 ключей)

Настройки речевого ввода / синтеза речи (TTS).

| Ключ                             | Английский                                                                                                                                                                               | Русский перевод                                                                                                                                                                                                               |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tts_engine`                     | Speech engine                                                                                                                                                                            | Речевой движок                                                                                                                                                                                                                |
| `tts_engine_phonon`              | Phonon (English)                                                                                                                                                                         | Phonon (English)                                                                                                                                                                                                              |
| `tts_engine_server`              | Speech server                                                                                                                                                                            | Речевой сервер                                                                                                                                                                                                                |
| `tts_engine_phonon_hint`         | Phonon runs inside this app and reads English only.                                                                                                                                      | Phonon работает внутри этого приложения и читает только на английском.                                                                                                                                                        |
| `tts_engine_server_hint`         | A text-to-speech server you run, such as VoxCPM2 with vLLM-Omni or llama.cpp-omni. It reads answers in other languages too. On a processor alone it is several times slower than speech. | Сервер преобразования текста в речь, который вы используете, например VoxCPM2 с vLLM-Omni или llama.cpp-omni. Он озвучивает ответы и на других языках. Без использования процессора это происходит в несколько раз медленнее. |
| `tts_server_address`             | Server address                                                                                                                                                                           | Адрес сервера                                                                                                                                                                                                                 |
| `tts_server_address_hint`        | The server's `/v1/audio/speech` address and model name: openbmb/VoxCPM2 for vLLM-Omni, voxcpm for llama.cpp-omni. Answers are sent to this address to be read aloud.                     | Адрес сервера /v1/audio/speech и название модели: openbmb/VoxCPM2 для vLLM-Omni, voxcpm для llama.cpp-omni. Ответы отправляются на этот адрес для последующего озвучивания.                                                   |
| `tts_server_reference`           | Voice sample                                                                                                                                                                             | Образец голоса                                                                                                                                                                                                                |
| `tts_server_reference_none`      | None. The server may pick a different voice for each sentence.                                                                                                                           | Нет. Сервер может выбирать разный голос для каждого предложения.                                                                                                                                                              |
| `tts_server_reference_pick`      | Choose WAV…                                                                                                                                                                              | Выберите WAV…                                                                                                                                                                                                                 |
| `tts_server_reference_text`      | Sample transcript                                                                                                                                                                        | Пример расшифровки                                                                                                                                                                                                            |
| `tts_server_reference_text_hint` | Optional. What is said in the sample, so the voice is copied more closely.                                                                                                               | Необязательно. Чтобы голос был скопирован точнее, нужно произнести то, что указано в образце.                                                                                                                                 |

---

## Категория: `calcs` (5 ключей)

Расчёты Build Health.

| Ключ                        | Английский          | Русский перевод                                |
| --------------------------- | ------------------- | ---------------------------------------------- |
| `calcs_to`                  | to                  | до                                             |
| `calcs_fuses`               | Fuses               | примечание - вне контекста перевод не возможен |
| `calcs_total_dot`           | total DoT           | общий постепенный урон                         |
| `calcs_avg_combined_impact` | Avg Combined Impact | Средний общий урон                             |
| `calcs_max_combined_impact` | Max Combined Impact | Максимальный суммарный урон                    |

---

## Категория: `chat` (14 ключей)

Чат и ассистент.

| Ключ                   | Английский                                                                 | Русский перевод                                                                     |
| ---------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| `chat_copy_failed`     | Could not copy: {error}                                                    | Не удалось скопировать: {error}                                                     |
| `chat_builtin_tools`   | Built-in tools ({count})                                                   | Встроенные инструменты ({count})                                                    |
| `chat_tool_read`       | read                                                                       | чтение                                                                              |
| `chat_tool_write`      | write                                                                      | запись                                                                              |
| `chat_use_tool`        | Use {name} and tell me what it returns.                                    | Используйте {name} и скажите мне, что оно возвращает.                               |
| `chat_err_model`       | {provider} cannot serve this model. Pick another in the model list.        | {provider} не может обслуживать эту модель. Выберите другую в списке моделей.       |
| `chat_err_unreachable` | Could not reach {provider}. Check that it is running.                      | Не удалось связаться с {provider}. Проверьте, запущен ли он.                        |
| `chat_err_refused`     | {provider} refused the request. Check the API key in Settings > Assistant. | {provider} отклонил запрос. Проверьте API-ключ в разделе «Настройки» > «Ассистент». |
| `chat_warm_loading`    | loading {model}                                                            | загрузка {model}                                                                    |
| `chat_warm_priming`    | priming the prompt                                                         | подготовка промпта                                                                  |
| `chat_warm_ready`      | ready                                                                      | готов                                                                               |
| `chat_warm_loaded_in`  | Model loaded in {seconds}s and its prompt cached.                          | Модель загружена за {seconds} с, а её промпт кэширован.                             |
| `chat_warm_loaded`     | Model loaded and its prompt cached.                                        | Модель загружена, а её промпт кэширован.                                            |
| `chat_undo_warning`    | [object Object]                                                            | [object Object]                                                                     |

---

## Категория: `opt` (3 ключей)

Оптимизатор 빌да.

| Ключ                         | Английский       | Русский перевод   |
| ---------------------------- | ---------------- | ----------------- |
| `opt_defence_armour_evasion` | Armour / Evasion | Броня / Уклонение |
| `opt_defence_armour_es`      | Armour / ES      | Броня / ЭЩ        |
| `opt_defence_evasion_es`     | Evasion / ES     | Уклонение / ЭЩ    |

---

## Категория: `trader` (14 ключей)

Трейдер / поиск предметов.

| Ключ                         | Английский            | Русский перевод              |
| ---------------------------- | --------------------- | ---------------------------- |
| `trader_status_securable`    | Instant buyout        | Мгновенный выкуп             |
| `trader_status_available`    | Buyout or fixed price | Выкуп или фиксированная цена |
| `trader_status_onlineleague` | Online in this league | В этой лиге — онлайн         |
| `trader_status_online`       | Online anywhere       | Онлайн — где угодно          |
| `trader_status_any`          | Any listing           | Любое объявление             |
| `trader_mode_copy`           | Copy Current          | Скопировать текущее          |
| `trader_mode_keep`           | Keep                  | Сохранить                    |
| `trader_mode_remove`         | Remove                | Удалить                      |
| `trader_mode_keep_regular`   | Keep regular          | Сохранять текущие вещи       |
| `trader_mode_keep_presence`  | Keep regular+presence | Оставлять обычные + наличие  |
| `trader_jewel_base`          | Base                  | База                         |
| `trader_jewel_abyss`         | Abyss                 | Бездна                       |
| `trader_jewel_radius`        | Radius                | Радиус                       |
| `trader_jewel_any`           | Any                   | Любой                        |

---

## Категория: `engine` (227 ключей)

Предупреждения и надписи движка PoB (build health findings, sanity check messages).

### Элементы и стихии

| Ключ               | Английский | Русский перевод |
| ------------------ | ---------- | --------------- |
| `engine_fire`      | fire       | огонь           |
| `engine_cold`      | cold       | холод           |
| `engine_lightning` | lightning  | молния          |

### Ресурсы и атрибуты

| Ключ                              | Английский             | Русский перевод              |
| --------------------------------- | ---------------------- | ---------------------------- |
| `engine_pool_mana`                | mana                   | мана                         |
| `engine_pool_life`                | life                   | здоровье                     |
| `engine_pool_es`                  | energy shield          | энергетический щит           |
| `engine_attr_str`                 | Str                    | Сил                          |
| `engine_attr_dex`                 | Dex                    | Лвк                          |
| `engine_attr_int`                 | Int                    | Инт                          |
| `engine_attr_omni`                | Omni                   | Всез                         |
| `engine_attr_strength`            | Strength               | Сила                         |
| `engine_attr_dexterity`           | Dexterity              | Ловкость                     |
| `engine_attr_intelligence`        | Intelligence           | Интеллект                    |
| `engine_attr_omniscience`         | Omniscience            | Всезнание                    |
| `engine_pob_pool_life`            | Life                   | Здоровье                     |
| `engine_pob_pool_mana`            | Mana                   | мана                         |
| `engine_pob_pool_rage`            | Rage                   | Свирепость                   |
| `engine_pob_pool_es`              | Energy Shield          | Энергетический щит           |
| `engine_pob_pool_ward`            | Runic Ward             | Рунический барьер            |
| `engine_pob_pool_es_mana`         | Energy Shield and Mana | Энергетический щит и Мана    |
| `engine_pob_pool_unreserved_life` | Unreserved life        | Незарезервированное здоровье |
| `engine_pob_pool_unreserved_mana` | Unreserved Mana        | Незарезервированная мана     |

### Резисты и урон

| Ключ                     | Английский                                                                            | Русский перевод                                                                                               |
| ------------------------ | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| `engine_res_capped`      | {element} {value} (cap {cap})                                                         | {element} {value} (cap {cap})                                                                                 |
| `engine_res_dot`         | {element} {value} ({keep} of DoT)                                                     | {element} {value} ({keep} of DoT)                                                                             |
| `engine_res_plain`       | {element} {value}                                                                     | {element} {value}                                                                                             |
| `engine_chaos_ele`       | chaos resistance is {value} ({share} of elemental damage is taken as chaos)           | сопротивление хаосу равно {value}  ({share}  получаемого урона от стихий становится уроном хаосом)            |
| `engine_chaos_dot`       | chaos hits are converted, but chaos resistance is {value} against chaos DoT ({keep}), | удары хаосом преобразуются, но сопротивление хаосу равно  {value} против постепенного урона от хаоса ({keep}) |
| `engine_chaos_low`       | chaos resistance is {value}                                                           | сопротивление хаосу равно {value}                                                                             |
| `engine_dot_only_resist` | hits converted, but negative resistance still applies to damage over time: {list}     | попадания преобразованы, но отрицательное сопротивление по-прежнему применяется к постепенному урону: {list}  |

### Источники

| Ключ                        | Английский                                              | Русский перевод                                                  |
| --------------------------- | ------------------------------------------------------- | ---------------------------------------------------------------- |
| `engine_this_support`       | This support                                            |                                                                  |
| `engine_gem_fallback`       | gem                                                     | камень                                                           |
| `engine_from_item`          | item {name} ({slot})                                    | предмет {name} ({slot})                                          |
| `engine_from_gem`           | gem {name} {level}                                      | камень {name} {level}                                            |
| `engine_from_support_gems`  | {count} {attr} support gems (5 each, one shared source) | {count} {attr} камень поддержки (по 5 штук, один общий источник) |
| `engine_from_lineage`       | lineage support {name} (group {group})                  | династический камень поддержки {name} (группа {group})           |
| `engine_from_skill_tier`    | skill {name} (tier {tier}, group {group})               | навык {name} (уровень {tier}, группа {group})                    |
| `engine_from_support_tier`  | support {name} (tier {tier}, group {group})             | поддержка {name} (уровень {tier}, группа {group})                |
| `engine_from_skill_level`   | skill {name} {level} (group {group})                    | навык {name} {level} (группа {group})                            |
| `engine_from_support_level` | support {name} {level} (group {group})                  | поддержка {name} {level} (группа {group})                        |

### Пассивное дерево и очки

| Ключ                             | Английский                                                                  | Русский перевод                                                                                |
| -------------------------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `engine_below_cap`               | below cap: {list}                                                           | ниже порогового значения: {list}                                                               |
| `engine_below_75`                | below the 75% cap: {list}                                                   | ниже максимума в 75%: {list}                                                                   |
| `engine_points_over`             | {spent} passive points spent but at level {level} the maximum is {max}      | Распределено {spent} пассивных очков, но на уровне {level} максимум составляет {max}           |
| `engine_points_unspent`          | {spent} of {available} available passive points spent                       | Распределено {spent} из {available} пассивных очков                                            |
| `engine_no_ascendancy`           | no ascendancy chosen                                                        | восхождение не выбрано                                                                         |
| `engine_ascendancy_points`       | {used} of {expected} expected ascendancy points allocated (level {level})   | Распределено {used} из {expected} очков восхождения (уровень {level})                          |
| `engine_ascendancy_unobtainable` | ascendancy ({name}, {points} point(s)) is not obtainable at level {level}   | восхождение ({name}, {points} очко(в)) недоступно на уровне {level}                            |
| `engine_ascendancy_chosen`       | chosen                                                                      | выбрано                                                                                        |
| `engine_ascendancy_over`         | {used} ascendancy points allocated, but level {level} expects at most {max} | распределено очков восхождения: {used}, однако для уровня {level} предусмотрено не более {max} |

### Поддержка скилов

| Ключ                       | Английский                                                                                                                 | Русский перевод                                                                                                                                                                                       |
| -------------------------- | -------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `engine_supports_at_level` | {skill} has {count} supports at level {level} (base sockets: {base}; Lesser Jeweller's Orbs drop around Act 3 / level 25+) | У навыка {skill} на уровне {level} есть {count} гнезд для камней поддержки (базовое количество гнезд: {base}; «Малые сферы ювелира» начинают выпадать примерно с 3-го акта / 25-го уровня персонажа). |
| `engine_supports_poe2`     | main skill {skill} has {count} support(s) (expected {target}+ at level {level})                                            | у основного навыка {skill} есть {count} вспомогательный(-ые) навык(-и) (ожидается {target}+ на уровне {level})                                                                                        |
| `engine_supports_poe1`     | main skill {skill} has {count} effective support(s)                                                                        | у основного навыка {skill} есть {count} эффективных вспомогательных навыка(-ов)                                                                                                                       |

### Поддержка (support gems)

| Ключ                    | Английский                                    | Русский перевод                                   |
| ----------------------- | --------------------------------------------- | ------------------------------------------------- |
| `engine_dead_support`   | {gem} in group {group} does nothing: {reason} | {gem} в группе {group} ничего не делает: {reason} |
| `engine_cannot_support` | {support} cannot support {skills}.{rule}      | {support} не может поддерживать {skills}.{rule}   |

### Ресурсы и лимиты

| Ключ                   | Английский                                                             | Русский перевод                                                                       |
| ---------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| `engine_cost_over`     | the main skill costs more {pool} than is left unreserved               | основной навык требует больше {ресурса}, чем остаётся в нерезервированном виде        |
| `engine_main_disabled` | PoB disables the main skill: {reason}                                  | PoB отключает основное умение: {reason}                                               |
| `engine_keypress`      | {count} skills need a keypress                                         | Для использования {count} навыков требуется нажатие клавиши                           |
| `engine_flasks_empty`  | {empty} of {total} flask slots empty                                   | {empty} из {total} ячеек для флаконов свободно                                        |
| `engine_no_pantheon`   | no pantheon gods chosen                                                | боги пантеона не выбраны                                                              |
| `engine_spirit_over`   | spirit is over-reserved by {over} ({reserved} reserved of {spirit})    | Дух имеет избыточный резерв в размере {over} ({reserved} зарезервировано из {spirit}) |
| `engine_spirit_free`   | {free} of {spirit} spirit unreserved                                   | {free} из {spirit} Духа незарезервированно                                            |
| `engine_charms_empty`  | {empty} of {limit} charm slots empty                                   | {empty} из {limit} ячеек для оберегов свободны                                        |
| `engine_charms_over`   | {count} charms equipped but the character allows {limit} charm slot(s) | {count} оберегов одето, но для персонажа доступно {limit} слотов для оберегов         |

### Пулы защиты (Life / ES / CI / EB)

| Ключ              | Английский                                                                  | Русский перевод                                                                                |
| ----------------- | --------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| `engine_pool_ci`  | energy shield {es} at level {level} (Chaos Inoculation)                     | энергетический щит {es} за уровень {level} («Иммунитет к Хаосу»)                               |
| `engine_pool_eb`  | life {life} at level {level} (Eldritch Battery moves energy shield to mana) | жизнь {life} за уровень {level} («Мистический накопитель» переносит энергетический щит в ману) |
| `engine_pool_low` | life {life} and energy shield {es} at level {level}                         | здоровье {life} и энергетический щит {es} за уровень {level}                                   |
| `engine_rf_ci`    | Righteous Fire cannot run with Chaos Inoculation                            | «Праведный огонь» не может работать с «Иммунитет к Хаосу»                                      |
| `engine_rf_net`   | Righteous Fire outburns recovery (net {net}/s)                              | «Праведный огонь» наносит урон, превышающий восстановление (значение: {net}/с)                 |

### Движение

| Ключ                      | Английский                                                      | Русский перевод                                                               |
| ------------------------- | --------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| `engine_move_quicksilver` | movement speed is {value} (Quicksilver Flask not active in PoB) | скорость передвижения составляет {value} (Серебряный флакон в PoB не активен) |
| `engine_move`             | movement speed is {value}                                       | скорость передвижения составляет {value}                                      |

### Атрибуты и уровень

| Ключ                  | Английский                                                             | Русский перевод                                                          |
| --------------------- | ---------------------------------------------------------------------- | ------------------------------------------------------------------------ |
| `engine_attr_short`   | {attr} {need} needed, {have} available (from {from})                   | {attr}: требуется {need}, доступно {have} (источник: {from})             |
| `engine_level_short`  | character level {need} needed, the build is level {have} (from {from}) | требуется уровень персонажа: {need}, уровень в билде: {have} (от {from}) |
| `engine_reduced_attr` | affix(es) spent on reduced attribute requirements: {list}              | Свойства на снижение требований к характеристикам: {list}                |

### Гемы

| Ключ                     | Английский                              | Русский перевод                                 |
| ------------------------ | --------------------------------------- | ----------------------------------------------- |
| `engine_gem_problems`    | {count} gem problem(s): {list}          | {count} — проблем с камнями: {list}             |
| `engine_gem_unsupported` | {gem} is not supported yet              | {gem} пока не поддерживается                    |
| `engine_gem_not_active`  | {gem} cannot be used as an active skill | {gem} — нельзя использовать как активное умение |

### Granted (полученные скилы)

| Ключ                             | Английский                                                   | Русский перевод                                                      |
| -------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------------- |
| `engine_granted_default`         | default attack of {weapon}; comes with the weapon, not a gem | Базовая атака оружия {weapon}; встроена в оружие, не является камнем |
| `engine_granted_weapon_fallback` | the weapon                                                   | оружие                                                               |
| `engine_granted_weapon`          | comes with {weapon}, not a gem                               | встроен в оружие {weapon}, не является камнем                        |
| `engine_granted_item`            | granted by an item or effect, not a gem                      | даруется предметом или эффектом, не является камнем                  |

### Оптимизатор (engine_opt_*)

| Ключ                    | Английский                                                            | Русский перевод                                                                   |
| ----------------------- | --------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| `engine_opt_starting`   | starting                                                              | начало                                                                            |
| `engine_opt_done`       | done                                                                  | готово                                                                            |
| `engine_opt_gear_step`  | {slot}: affix {step} of {steps}, {count} candidates scored            | {slot}: аффикс {step} из {steps}, {count} вариантов оценено                       |
| `engine_opt_skill_step` | {skill}: slot {group}, pass {pass}/{passes} ({done}/{total} supports) | {skill}: группа {group}, проход {pass}/{passes} ({done}/{total} камней поддержки) |
| `engine_opt_group`      | Group {n}                                                             | Группа {n}                                                                        |

### Пропуски оптимизатора (engine_skip_*)

| Ключ                                 | Английский                                                  | Русский перевод                                                   |
| ------------------------------------ | ----------------------------------------------------------- | ----------------------------------------------------------------- |
| `engine_skip_not_gear`               | not a gear slot                                             | не является слотом снаряжения                                     |
| `engine_skip_scores_higher_equipped` | the current item scores higher once the new one is equipped | используемый предмет лучше чем сравниваемый                       |
| `engine_skip_no_slot`                | no such slot                                                | слот не найден                                                    |
| `engine_skip_unique`                 | unique kept                                                 | Уник оставлен                                                     |
| `engine_skip_base_missing`           | base not found: {name}                                      | База не найдена: {name}                                           |
| `engine_skip_no_affixes`             | base takes no affixes                                       | База не может иметь аффиксов                                      |
| `engine_skip_no_improvement`         | no affix improved the build                                 | Нет улучшающих аффиксов                                           |
| `engine_skip_scores_higher`          | the current item scores higher                              | текущий предмет лучше                                             |
| `engine_skip_no_base`                | no {kind} base at level {level}                             | Нет базы {kind} на {level} ур.                                    |
| `engine_skip_no_weapon`              | no weapon base for the main skill at level {level}          | на {level} уровне нет подходящей базы оружия для основного умения |
| `engine_skip_two_handed`             | two-handed weapon in Weapon 1                               | в слоте «Оружие 1» надето двуручное оружие                        |
| `engine_skip_no_shield_need`         | no skill needs a shield                                     | ни одному умению не требуется щит                                 |
| `engine_skip_no_shield`              | no shield base at level {level}                             | нет базы щита на {level} ур.                                      |
| `engine_skip_not_optimised`          | slot is not optimized                                       | слот не оптимизируется                                            |
| `engine_skip_group_disabled`         | group is disabled                                           | группа отключена                                                  |
| `engine_skip_no_active`              | no active skill in group                                    |                                                                   |
| `engine_skip_no_supports`            | no unlocked support gems                                    |                                                                   |

### Дерево пассивов (engine_tree_*)

| Ключ                          | Английский                                                        | Русский перевод |
| ----------------------------- | ----------------------------------------------------------------- | --------------- |
| `engine_tree_keystones`       | keystones                                                         |                 |
| `engine_tree_sockets`         | jewel sockets                                                     |                 |
| `engine_tree_block_set`       | Cannot allocate {kind} while weapon set {set} is selected         |                 |
| `engine_tree_block_connected` | Cannot allocate {kind} connected to weapon set passives           |                 |
| `engine_tree_block_remove`    | Cannot remove main tree {kind} while weapon set {set} is selected |                 |
| `engine_tree_no_path`         | No path reaches this node in weapon set {set}                     |                 |

### Трейдер (engine_trade_*)

| Ключ                           | Английский                                            | Русский перевод |
| ------------------------------ | ----------------------------------------------------- | --------------- |
| `engine_trade_invalid_url`     | Invalid URL                                           |                 |
| `engine_trade_response_code`   | Response code: {code}                                 |                 |
| `engine_trade_no_results`      | this row has no trade results                         |                 |
| `engine_trade_not_wanted`      | that trade request is no longer wanted                |                 |
| `engine_trade_failed_response` | Failed to Get Trade response                          |                 |
| `engine_trade_unknown`         | Encountered unknown error, check console for details. |                 |
| `engine_trade_auth`            | Authorization is invalid. Please Re-Log and reset     |                 |
| `engine_trade_json`            | JSON Parse Error: {detail}                            |                 |
| `engine_trade_items_failed`    | Failed to Get Trade Items: {detail}                   |                 |
| `engine_trade_leagues`         | Failed to parse trade leagues JSON                    |                 |
| `engine_trade_reauth`          | Please re-authenticate                                |                 |

### Списки торговли (engine_listed_*)

| Ключ                           | Английский                 | Русский перевод |
| ------------------------------ | -------------------------- | --------------- |
| `engine_listed_instant`        | Instant Buyout             |                 |
| `engine_listed_instant_person` | Instant Buyout & In Person |                 |
| `engine_listed_person`         | In Person (Online)         |                 |
| `engine_listed_any`            | Any                        |                 |

### Timeless Search (engine_timeless_*)

| Ключ                          | Английский                                                   | Русский перевод |
| ----------------------------- | ------------------------------------------------------------ | --------------- |
| `engine_timeless_unknown`     | Unknown                                                      |                 |
| `engine_timeless_any`         | Any                                                          |                 |
| `engine_timeless_total`       | Total {stat}                                                 |                 |
| `engine_timeless_total_stats` | Every addition to {stat} around the socket, counted together |                 |
| `engine_timeless_devotion`    | Devotion                                                     |                 |

### Источники узлов дерева (engine_source_*, engine_node_*)

| Ключ                            | Английский             | Русский перевод |
| ------------------------------- | ---------------------- | --------------- |
| `engine_source_node`            | {type} Node            |                 |
| `engine_source_bloodline_node`  | Bloodline {type} Node  |                 |
| `engine_source_ascendancy_node` | Ascendancy {type} Node |                 |
| `engine_node_normal`            | Normal                 |                 |
| `engine_node_notable`           | Notable                |                 |
| `engine_node_keystone`          | Keystone               |                 |
| `engine_node_mastery`           | Mastery                |                 |
| `engine_source_crafted`         | Crafted mod            |                 |
| `engine_source_item`            | Item mod               |                 |
| `engine_source_veiled`          | Veiled mod             |                 |

### Пати (engine_party_*)

| Ключ                           | Английский            | Русский перевод |
| ------------------------------ | --------------------- | --------------- |
| `engine_party_cluster_passive` | Cluster jewel passive |                 |
| `engine_party_passive`         | Passive skill         |                 |

### Сравнение билдов (engine_compare_*)

| Ключ                        | Английский | Русский перевод |
| --------------------------- | ---------- | --------------- |
| `engine_compare_this_build` | This build |                 |

---

## Исправления (engine_fix_*)

| Ключ                          | Английский                                                                                                                                                                                                                                       | Русский перевод |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------- |
| `engine_fix_trial_poe2`       | The first Trial of the Sekhemas unlocks in Act 2 around level 22. Clear the ascendancy or raise the character level.                                                                                                                             |                 |
| `engine_fix_lab_poe1`         | The Normal Labyrinth unlocks in Act 3 around level 33. Clear the ascendancy or raise the character level.                                                                                                                                        |                 |
| `engine_fix_ascendancy_over`  | Lower ascendancy points to match the trials/labyrinths available at this level, or raise character level.                                                                                                                                        |                 |
| `engine_fix_supports_early`   | Trim to 2 supports per skill for Act 1–2, or note that extra sockets require traded Jeweller's Orbs.                                                                                                                                             |                 |
| `engine_fix_over_level`       | Replace with an item or gem obtainable at this level (list_gems, list_valid_supports, list_bases), run set_gem_levels, or call set_level if planned for a higher level.                                                                          |                 |
| `engine_fix_res_poe2`         | Characters start at -50%. Quest rewards first, then suffixes on belt, boots, rings and body armour. An elemental rune in an armour piece is +14%.                                                                                                |                 |
| `engine_fix_res_fire_all`     | Your fire resistance also raises cold and lightning resistance. Stack fire resistance on gear or a Ruby Flask to cap all three.                                                                                                                  |                 |
| `engine_fix_res_poe1`         | The campaign leaves -60% after Act 10. Resistance suffixes on rings, amulet, belt, boots, gloves and helmet close it; a Purity aura or a resistance flask covers a gap.                                                                          |                 |
| `engine_fix_res_note`         | Note: PoB defaults to the Act 10 -60% penalty; lower it on the Config tab if still in the campaign.                                                                                                                                              |                 |
| `engine_fix_res_dot`          | Hit damage is fully shifted away from these elements, so only matching ground effects or DoTs still use this resistance.                                                                                                                         |                 |
| `engine_fix_chaos_ele`        | Elemental damage shifted to chaos uses chaos resistance instead of elemental resistance. Cap chaos resistance first.                                                                                                                             |                 |
| `engine_fix_chaos_dot`        | Chaos hits are fully shifted away, so only chaos damage over time still uses chaos resistance.                                                                                                                                                   |                 |
| `engine_fix_chaos_poe2`       | Chaos damage removes twice as much energy shield, and poison bypasses it entirely.                                                                                                                                                               |                 |
| `engine_fix_chaos_es`         | Chaos damage is blocked by energy shield on this build, but negative chaos resistance still multiplies hits against your pool.                                                                                                                   |                 |
| `engine_fix_chaos_poe1`       | Chaos damage bypasses energy shield and hits life directly.                                                                                                                                                                                      |                 |
| `engine_fix_points_over`      | Either the level is unset or the tree is over budget. Call set_level if the level is wrong.                                                                                                                                                      |                 |
| `engine_fix_points_unspent`   | Unspent points.                                                                                                                                                                                                                                  |                 |
| `engine_fix_ascendancy`       | Ascendancies carry 8 points of build-defining bonuses and are usually the reason to pick a class.                                                                                                                                                |                 |
| `engine_fix_supports_poe2`    | Published builds scale supports with Jeweller's Orbs through the campaign and run 4-5 in endgame. Call list_valid_supports for the legal options.                                                                                                |                 |
| `engine_fix_supports_poe1`    | 246 of 324 ladder characters in our PoE1 corpus run their largest link with 5 supports, a 6-link. Call list_valid_supports for the legal options.                                                                                                |                 |
| `engine_fix_dead_support`     | Replace it with a support from list_valid_supports for that group.                                                                                                                                                                               |                 |
| `engine_fix_cost`             | PoB counts the skill as unusable. Drop or swap a reservation, move a reservation to another pool, add reservation efficiency, or enable any reduced-cost flask or Inspiration charges on Config.                                                 |                 |
| `engine_fix_pob_warning`      | Path of Building shows this warning in its sidebar. Fix it before judging the numbers.                                                                                                                                                           |                 |
| `engine_fix_main_disabled`    | Equip what the skill needs, or choose another main skill with set_main_skill.                                                                                                                                                                    |                 |
| `engine_fix_keypress_poe2`    | Most builds settle at 4-5. Extra power is usually better spent on a persistent buff, trigger or meta gem.                                                                                                                                        |                 |
| `engine_fix_keypress_poe1`    | Nine in ten builds in our PoE1 corpus press 10 skills or fewer. Extra power is usually better spent on an aura, a trigger setup or a guard skill.                                                                                                |                 |
| `engine_fix_flasks_ci`        | Utility flasks (resistance, armour, evasion or quicksilver) cover most gaps. Flasks with 'used when' enchants need no keypress.                                                                                                                  |                 |
| `engine_fix_flasks`           | A life flask, a resistance or armour utility flask and a quicksilver flask cover most gaps. Flasks with 'used when' enchants need no keypress.                                                                                                   |                 |
| `engine_fix_pantheon`         | Pantheon powers are free defences unlocked in the campaign; set them on the Config tab so the calculation includes them.                                                                                                                         |                 |
| `engine_fix_spirit_over`      | Disable or trim a persistent buff, minion or meta gem, or add spirit on sceptre, amulet or body armour.                                                                                                                                          |                 |
| `engine_fix_spirit_free`      | Spirit is only useful when spent. A herald reserves 30; meta gems reserve more.                                                                                                                                                                  |                 |
| `engine_fix_charms_empty`     | Charms trigger automatically and are the cheapest answer to a specific ailment. Unique charms add a large rider on top.                                                                                                                          |                 |
| `engine_fix_charms_oasis`     | Oasis sets your charm limit to 0, so equipped charms do nothing.                                                                                                                                                                                 |                 |
| `engine_fix_charms_over`      | The extra charms do nothing. Charm slots are a belt property; a Heavy Belt base can carry up to 3.                                                                                                                                               |                 |
| `engine_fix_pool_ci`          | Chaos Inoculation sets maximum life to 1, so energy shield is your entire hit pool.                                                                                                                                                              |                 |
| `engine_fix_pool_eb`          | Without Mind Over Matter, energy shield under Eldritch Battery does not protect life against hits.                                                                                                                                               |                 |
| `engine_fix_pool_low`         | Defensive pools are very low for this level.                                                                                                                                                                                                     |                 |
| `engine_fix_rf_ci`            | Righteous Fire shuts off at 1 life. Drop Chaos Inoculation or swap Righteous Fire.                                                                                                                                                               |                 |
| `engine_fix_rf_net`           | Raise maximum fire resistance, add life or energy shield regeneration, or enable active recovery buffs on the Config tab.                                                                                                                        |                 |
| `engine_fix_move_quicksilver` | Toggle your Quicksilver Flask active on the Items tab to include its movement speed, or add movement speed on boots.                                                                                                                             |                 |
| `engine_fix_move_kaom`        | Kaom's Roots carries no movement speed by design; rely on travel skills or a Quicksilver Flask.                                                                                                                                                  |                 |
| `engine_fix_move_travel`      | Your travel skill covers movement, though boots movement speed still speeds up dodging and Shield Charge.                                                                                                                                        |                 |
| `engine_fix_move_poe2`        | 57 of 63 published builds carry movement speed on boots, usually 20-35%. It shortens the campaign and is a primary avoidance layer.                                                                                                              |                 |
| `engine_fix_move_poe1`        | 317 of 327 ladder characters in our PoE1 corpus have at least +15% and 302 at least +30%, counting their flasks as active as PoB does. It shortens the campaign and is a primary avoidance layer.                                                |                 |
| `engine_fix_attr`             | The requirement is the highest single source, not a sum. Meet it with attribute travel nodes, an attribute affix, or a lower gem level; or swap the binding item or gem.                                                                         |                 |
| `engine_fix_level`            | set_gem_levels lowers gems to what the level allows; swap the item for one the character can wear, or call set_level if the build is planned for a higher level.                                                                                 |                 |
| `engine_fix_reduced_attr`     | Usually a dead affix: the same suffix slot could carry resistance, life or an attribute, which meets the requirement and adds something. Keep it only when the item is otherwise the best available and nothing else would meet the requirement. |                 |
| `engine_fix_gems`             | PoB sets these for a gem name it does not recognise, or a support where an active skill is needed. Fix the name, or replace the gem.                                                                                                             |                 |

---

## Предупреждения (engine_w_*)

| Ключ                       | Английский                                                                                                                | Русский перевод |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `engine_w_points`          | You have too many passive points allocated                                                                                |                 |
| `engine_w_asc`             | You have too many ascendancy points allocated                                                                             |                 |
| `engine_w_asc2`            | You have too many secondary ascendancy points allocated                                                                   |                 |
| `engine_w_weapon_set_over` | You have allocated {count} too many weapon set {set} passives                                                             |                 |
| `engine_w_weapon_set_free` | You have {count} Weapon set {set} passives available                                                                      |                 |
| `engine_w_cost`            | You do not have enough {pool} to use: {skills}                                                                            |                 |
| `engine_w_cost_pct`        | You do not have enough {pool}% to use: {skills}                                                                           |                 |
| `engine_w_eternal_life`    | You cannot pay Life costs of skills while You have Energy Shield and have Eternal Life allocated                          |                 |
| `engine_w_vixen_speed`     | You may have too much cast speed or too little cooldown reduction to effectively use Vixen's Curse replacement            |                 |
| `engine_w_vixen_gloves`    | Vixen's calculation mode for Doom Blast is selected but you do not have Vixen's Entrapment Embroidered Gloves equipped    |                 |
| `engine_w_aspect`          | You have more than one Aspect skill active                                                                                |                 |
| `engine_w_jewel_limit`     | You are exceeding jewel limit with the jewel {name}                                                                       |                 |
| `engine_w_augment_limit`   | You are exceeding augment limit with: {name}                                                                              |                 |
| `engine_w_gems_slot`       | You have too many gems in your {slot} slot                                                                                |                 |
| `engine_w_gems_group`      | You have too many gems in your {group} socket group                                                                       |                 |
| `engine_w_anoint`          | You have eligible items missing an anoint: {list}                                                                         |                 |
| `engine_w_lineage`         | You have too many {name} lineage support gems allocated. Max allowed is {max}.                                            |                 |
| `engine_w_lineage_at`      | You have too many {name} lineage support gems allocated. Max allowed is {max}. Locations: {list}                          |                 |
| `engine_w_gem_groups`      | You have too many gem groups allocated. Max allowed is {max}. You have {count} non-item/non-granted gem groups allocated. |                 |
| `engine_w_dps_cap`         | {stat} exceeds in game limit                                                                                              |                 |
| `engine_w_minion_stat`     | Minion {stat}                                                                                                             |                 |
| `engine_w_attr_req`        | You do not meet the {attr} requirement of {source}                                                                        |                 |
| `engine_w_attr_support`    | your total {attr} support gems.                                                                                           |                 |
| `engine_w_precise`         | You do not have enough Accuracy for Precise Technique                                                                     |                 |
| `engine_w_life_low`        | Your unreserved Life is below 1                                                                                           |                 |
| `engine_w_mana_negative`   | Your unreserved Mana is negative                                                                                          |                 |
| `engine_w_spirit_negative` | Your unreserved Spirit is negative                                                                                        |                 |

---

## Деисполнимые скиллы (engine_d_*)

| Ключ                     | Английский                                       | Русский перевод |
| ------------------------ | ------------------------------------------------ | --------------- |
| `engine_d_shield`        | This skill requires a Shield                     |                 |
| `engine_d_staff`         | This skill requires a Staff                      |                 |
| `engine_d_main_hand`     | Main Hand weapon is not usable with this skill   |                 |
| `engine_d_off_hand`      | Off Hand weapon is not usable with this skill    |                 |
| `engine_d_weapon_types`  | Weapon Types Need to be Different                |                 |
| `engine_d_no_weapon`     | No usable weapon equipped                        |                 |
| `engine_d_type_disabled` | Skills of this type are disabled                 |                 |
| `engine_d_two_triggers`  | This skill is supported by more than one trigger |                 |
| `engine_d_reserve_mana`  | This skill requires reserving Mana               |                 |
| `engine_d_saviour`       | No Saviour active skill found                    |                 |
| `engine_d_tawhoa`        | No Tawhoa's Chosen active skill found            |                 |
| `engine_d_phasing`       | This skill is requires you to be phasing         |                 |

---

## После редактирования

1. Сохраните `messages/ru.json`.
2. Запустите проверку:

   ```bash
   bun run check
   ```
3. Если всё чисто — коммитьте изменения.

---

## Примечания по терминологии PoE/PoE2 (русский)

При переведении ключей `engine_*` ориентируйтесь на официальную русскую локализацию игры:

- **fire** — огонь
- **cold** — холод
- **lightning** — молния
- **chaos** — хаос
- **energy shield** — энергетический щит
- **life** — здоровье
- **mana** — мана
- **spirit** — дух
- **ascendancy** — восхождение
- **support gem** — камень поддержки
- **keystone** — ключевое умение
- **notable** — значимое умение
- **mastery** — мастерство
- **jewel socket** — гнездо самоцвета
- **flask** — флакон
- **pantheon** — пантеон
- **charm** — оберег
- **resistance** — сопротивление
- **DoT** — постепенный урон
- **cap** — лимит / предел
