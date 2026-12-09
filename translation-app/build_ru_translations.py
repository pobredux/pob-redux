#!/usr/bin/env python3
"""Сборка полного файла переводов ru.json для pob-redux v0.8.21.
Использует терминологию из poedb.tw/ru и poe2db.tw/ru.
"""

import json
import re
from pathlib import Path

POB_ROOT = Path("F:/Development/Dev/pob-redux")
EN_FILE = POB_ROOT / "messages" / "en.json"
RU_FILE = POB_ROOT / "messages" / "ru.json"
POB_RU_FILE = POB_ROOT / "messages" / "pob" / "ru.json"
OUTPUT_FILE = Path("F:/Development/Dev/pob-redux/translation-app/data/ru_translations_pending.json")


def load_json(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"))


def save_json(path: Path, data: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2), encoding="utf-8")


# --------------------------------------------------------------------------- #
# Глоссарий терминов PoE/PoE2 на русском (по poedb.tw/ru и poe2db.tw/ru)
# --------------------------------------------------------------------------- #
GLOSSARY: dict[str, str] = {
    # Категории предметов
    "Unique Item": "Уникальный предмет",
    "Rare Item": "Редкий предмет",
    "Magic Item": "Волшебный предмет",
    "Normal Item": "Обычный предмет",
    "Currency Item": "Валюта",
    "Divination Card": "Гадальная карта",
    "Quest Item": "Квестовый предмет",
    "Map": "Карта",
    "Waystone": "Самоцвет",
    "Jewel": "Самоцвет",
    "Cluster Jewel": "Кластерный самоцвет",
    "Item": "Предмет",
    "Item Level": "Уровень предмета",
    "Area Level": "Уровень зоны",
    "Quality": "Качество",
    "Sockets": "Гнёзда",
    "Linked Sockets": "Связанные гнёзда",
    "Implicit Mod": "Неявный модификатор",
    "Explicit Mod": "Явный модификатор",
    "Crafted Mod": "Изготовленный модификатор",
    "Corrupted": "Осквернённый",
    "Unidentified": "Неопознанный",
    "Fractured": "Повреждённый",
    "Synthesised": "Синтезированный",
    "Mirrored": "Зеркальный",

    # Атрибуты
    "Strength": "Сила",
    "Dexterity": "Ловкость",
    "Intelligence": "Интеллект",
    "Life": "Здоровье",
    "Mana": "Мана",
    "Energy Shield": "Энергетический щит",
    "Armour": "Броня",
    "Evasion": "Уклонение",
    "Ward": "Рунический барьер",
    "Spirit": "Дух",

    # Статы
    "Damage": "Урон",
    "Fire Damage": "Урон от огня",
    "Cold Damage": "Урон от холода",
    "Lightning Damage": "Урон от молнии",
    "Chaos Damage": "Урон от хаоса",
    "Physical Damage": "Физический урон",
    "Elemental Damage": "Стихийный урон",
    "Critical Strike": "Критический удар",
    "Critical Strike Chance": "Шанс критического удара",
    "Critical Strike Multiplier": "Множитель критического урона",
    "Attack Speed": "Скорость атаки",
    "Cast Speed": "Скорость колдовства",
    "Movement Speed": "Скорость перемещения",

    # Сопротивления
    "Resistance": "Сопротивление",
    "Fire Resistance": "Сопротивление огню",
    "Cold Resistance": "Сопротивление холоду",
    "Lightning Resistance": "Сопротивление молнии",
    "Chaos Resistance": "Сопротивление хаосу",
    "All Elemental Resistances": "Все стихийные сопротивления",

    # Статусы
    "Chill": "Охлаждение",
    "Freeze": "Заморозка",
    "Shock": "Ошеломление",
    "Ignite": "Поджог",
    "Bleed": "Кровотечение",
    "Poison": "Отравление",
    "Curse": "Проклятие",

    # Типы умений
    "Skill": "Умение",
    "Skill Gem": "Камень умения",
    "Support Gem": "Камень поддержки",
    "Gem": "Камень",
    "Totem": "Тотем",
    "Trap": "Ловушка",
    "Mine": "Мина",
    "Minion": "Прислужник",
    "Herald": "Глашатай",

    # Модификаторы
    "More": "Больше",
    "Less": "Меньше",
    "Increased": "Увеличение",
    "Reduced": "Снижение",
    "Added": "Добавленный",

    # Статусы
    "Chill": "Охлаждение",
    "Freeze": "Заморозка",
    "Shock": "Ошеломление",
    "Ignite": "Поджог",
    "Bleed": "Кровотечение",
    "Poison": "Отравление",
    "Curse": "Проклятие",

    # Дерево навыков
    "Skill Tree": "Дерево навыков",
    "Passive Skill": "Пассивное умение",
    "Notable": "Заметное умение",
    "Keystone": "Кейстоун",
    "Mastery": "Мастерство",
    "Jewel Socket": "Гнездо самоцвета",
    "Cluster Jewel": "Кластерный самоцвет",
    "Ascendancy": "Возвышение",
    "Ascendancy Points": "Очки возвышения",
    "Travel Nodes": "Узлы перемещения",

    # Флаконы
    "Flask": "Колба",
    "Life Flask": "Колба здоровья",
    "Mana Flask": "Колба маны",
    "Hybrid Flask": "Гибридная колба",
    "Utility Flask": "Утилитарная колба",
    "Quicksilver Flask": "Колба ртути",
    "Ruby Flask": "Рубиновая колба",
    "Sapphire Flask": "Сапфировая колба",
    "Topaz Flask": "Топазовая колба",
    "Amethyst Flask": "Аметистовая колба",
    "Granite Flask": "Гранитная колба",
    "Iron Flask": "Железная колба",
    "Silver Flask": "Серебряная колба",
    "Stibnite Flask": "Стибнитовая колба",
    "Flask Charges": "Заряды колбы",

    # Статусы сборки
    "Avg Combined Impact": "Средний комбинированный урон",
    "Max Combined Impact": "Максимальный комбинированный урон",
    "Fuses": "Разряды зарядов",
    "total DoT": "Постепенный урон",
    "to": "до",

    # Торговец
    "Abyss": "Бездна",
    "Any": "Любой",
    "Base": "База",
    "Copy Current": "Скопировать текущий",
    "Keep": "Оставить",
    "Keep regular": "Оставить обычные",
    "Keep regular+presence": "Оставить обычные+присутствие",
    "Remove": "Удалить",
    "Any listing": "Любое объявление",
    "Buyout or fixed price": "Выкуп или фиксированная цена",
    "Online anywhere": "Онлайн где угодно",
    "Online in this league": "Онлайн в этой лиге",
    "Instant buyout": "Мгновенный выкуп",

    # Опции защиты
    "Armour / ES": "Броня / ЭС",
    "Armour / Evasion": "Броня / Уклонение",
    "Evasion / ES": "Уклонение / ЭС",

    # Предупреждения
    "You have too many passive points allocated": "У вас слишком много пассивных очков выделено",
    "You have too many ascendancy points allocated": "У вас слишком много очков возвышения выделено",
    "You have too many secondary ascendancy points allocated": "У вас слишком много вторичных очков возвышения выделено",
    "You do not meet the {attr} requirement of {source}": "Вы не соответствуете требованию {attr} от {source}",
    "You are exceeding augment limit with: {name}": "Вы превышаете лимит наложения сфер с: {name}",
    "You do not have enough {pool} to use: {skills}": "У вас недостаточно {pool} для использования: {skills}",
    "You do not have enough {pool}% to use: {skills}": "У вас недостаточно {pool}% для использования: {skills}",
    "{stat} exceeds in game limit": "{stat} превышает игровой лимит",
    "You have too many gems in your {group} socket group": "У вас слишком много камней в группе гнёзд {group}",
    "You have too many gems in your {slot} slot": "У вас слишком много камней в слоте {slot}",
    "You are exceeding jewel limit with the jewel {name}": "Вы превышаете лимит самоцветов с самоцветом {name}",
    "Your unreserved Life is below 1": "Ваше не удержанное здоровье ниже 1",
    "Your unreserved Mana is negative": "Ваше не удержанная мана отрицательна",
    "Your unreserved Spirit is negative": "Ваше не удержанный дух отрицателен",
    "You have too many {name} lineage support gems allocated": "У вас слишком много {name} поддерживающих камней рода выделено",
    "Max allowed is {max}.": "Макс. {max}.",
    "Minion {stat}": "Прислужник {stat}",
    "You have more than one Aspect skill active": "У вас более одного активного умения Аспекта",
    "You are exceeding jewel limit with the jewel {name}": "Вы превышаете лимит самоцветов с самоцветом {name}",
    "You have too many gems in your {group} socket group": "У вас слишком много камней в группе гнёзд {group}",
    "You have too many gems in your {slot} slot": "У вас слишком много камней в слоте {slot}",

    # Чат
    "Built-in tools ({count})": "Встроенные инструменты ({count})",
    "Could not copy: {error}": "Не удалось скопировать: {error}",
    "{provider} cannot serve this model. Pick another in the model list.": "{provider} не может обслуживать эту модель. Выберите другую в списке моделей.",
    "{provider} refused the request. Check the API key in Settings > Assistant.": "{provider} отклонил запрос. Проверьте ключ API в Настройки > Ассистент.",
    "Could not reach {provider}. Check that it is running.": "Не удалось достичь {provider}. Убедитесь, что он запущен.",
    "read": "чтение",
    "write": "запись",
    "Use {name} and tell me what it returns.": "Используйте {name} и сообщите результат.",
    "Model loaded and its prompt cached.": "Модель загружена и подсказка закэширована.",
    "Model loaded in {seconds}s and its prompt cached.": "Модель загружена за {seconds}с и подсказка закэширована.",
    "loading {model}": "загрузка {model}",
    "priming the prompt": "подготовка подсказки",
    "ready": "готово",
    "Use {name} and tell me what it returns.": "Используйте {name} и сообщите результат.",

    #.engine_*
    "chosen": "выбран",
    "Below cap": "Ниже лимита",
    "Below the 75% cap": "Ниже лимита 75%",
    "Chill": "Охлаждение",
    "Freeze": "Заморозка",
    "Shock": "Ошеломление",
    "Ignite": "Поджог",
    "Bleed": "Кровотечение",
    "Poison": "Отравление",
    "Curse": "Проклятие",
    "This build": "Эта сборка",
    "This skill requires a Shield": "Это умение требует Щит",
    "This skill requires a Staff": "Это умение требует Посох",
    "Main Hand weapon is not usable with this skill": "Оружие основной руки не применимо с этим умением",
    "Off Hand weapon is not usable with this skill": "Оружие во второстепенной руке не применимо с этим умением",
    "Weapon Types Need to be Different": "Типы оружия должны отличаться",
    "No usable weapon equipped": "Не оснащено пригодным оружием",
    "Skills of this type are disabled": "Умения этого типа отключены",
    "This skill is supported by more than one trigger": "Это умение поддерживается более чем одним триггером",
    "This skill requires reserving Mana": "Это умение требует зарезервировать Ману",
    "No Saviour active skill found": "Активное умение Спаситель не найдено",
    "No Tawhoa's Chosen active skill found": "Активное умение Избранный Тавхоа не найдено",
    "This skill is requires you to be phasing": "Это умение требует, чтобы вы были в фазе",
    "{gem} is not supported yet": "{gem} ещё не поддерживается",
    "{gem} cannot be used as an active skill": "{gem} не может использоваться как активное умение",
    "{gem} in group {group} does nothing: {reason}": "{gem} в группе {group} ничего не делает: {reason}",
    "default attack of {weapon}; comes with the weapon, not a gem": "атака по умолчанию {weapon}; приходит с оружием, не с камнем",
    "granted by an item or effect, not a gem": "предоставлено предметом или эффектом, не камнем",
    "comes with {weapon}, not a gem": "приходит с {weapon}, не с камнем",
    "the weapon": "оружие",
    "{count} skills need a keypress": "{count} умений требуют нажатия клавиши",
    "character level {need} needed, the build is level {have} (from {from})": "требуется уровень персонажа {need}, построение уровня {have} (из {from})",
    "cold": "холод",
    "fire": "огонь",
    "lightning": "молния",
    "chaos": "хаос",
    "physical": "физический",
    "Any": "Любой",
    "Instant Buyout": "Мгновенный выкуп",
    "Instant Buyout & In Person": "Мгновенный выкуп и при личной встрече",
    "In Person (Online)": "При личной встрече (Онлайн)",
    "PoB disables the main skill: {reason}": "PoB отключает основное умение: {reason}",
    "Movement Speed is {value}": "Скорость передвижения {value}",
    "Movement Speed is {value} (Quicksilver Flask not active in PoB)": "Скорость передвижения {value} (Колба ртути не активна в PoB)",
    "no ascendancy chosen": "возвышение не выбрано",
    "no pantheon gods chosen": "боги пантеона не выбраны",
    "Keystone": "Кейстоун",
    "Mastery": "Мастерство",
    "Normal": "Обычный",
    "Notable": "Заметное",
    "done": "готово",
    "{slot}: affix {step} of {steps}, {count} candidates scored": "{slot}: аффикс {step} из {steps}, {count} кандидатов оценено",
    "Group {n}": "Группа {n}",
    "starting": "начало",
    "Cluster jewel passive": "Пассив умения кластерного камня",
    "Passive skill": "Пассивное умение",
    "Energy Shield": "Энергетический щит",
    "Energy Shield and Mana": "Энергетический щит и Мана",
    "Life": "Здоровье",
    "Mana": "Мана",
    "Rage": "Свирепость",
    "Unreserved life": "Не удержано Здоровье",
    "Unreserved Mana": "Не удержана Мана",
    "Runic Ward": "Рунический барьер",
    "{spent} passive points spent but at level {level} the maximum is {max}": "{spent} пассивных очков выделено, но на уровне {level} максимум {max}",
    "{spent} of {available} available passive points spent": "{spent} из {available} доступных пассивных очков выделено",
    "Energy Shield {es} at level {level} (Chaos Inoculation)": "Энергетический щит {es} на уровне {level} (Инквизиция Хаоса)",
    "life {life} at level {level} (Eldritch Battery moves energy shield to mana)": "Здоровье {life} на уровне {level} (Братство Эфира переносит Энергетический щит в Ману)",
    "Energy Shield {es} at level {level} (Chaos Inoculation)": "Энергетический щит {es} на уровне {level} (Инквизиция Хаоса)",
    "Life {life} at level {level} (Eldritch Battery moves energy shield to mana)": "Здоровье {life} на уровне {level} (Братство Эфира переносит Энергетический щит в Ману)",
    "Life {life} and Energy Shield {es} at level {level}": "Здоровье {life} и Энергетический щит {es} на уровне {level}",
    "Mana": "Мана",
    "{count} affix(es) spent on reduced attribute requirements: {list}": "{count} аффикс(ов) потрачено на снижение требований к атрибутам: {list}",
    "{element} {value} (cap {cap})": "{element} {value} (лимит {cap})",
    "{element} {value} ({keep} of DoT)": "{element} {value} ({keep} от урона со временем)",
    "{element} {value}": "{element} {value}",
    "Righteous Fire cannot run with Chaos Inoculation": "Праведный Огонь не может работать с Инквизицией Хаоса",
    "Righteous Fire outburns recovery (net {net}/s)": "Праведный Огонь превосходит Восстановление (чисто {net}/с)",
    "base not found: {name}": "база не найдена: {name}",
    "group is disabled": "группа отключена",
    "no active skill in group": "в группе нет активного умения",
    "base takes no affixes": "база не принимает аффиксы",
    "no {kind} base at level {level}": "нет базы {kind} уровня {level}",
    "no affix improved the build": "ни один аффикс не улучшил построение",
    "no shield base at level {level}": "нет базы щита уровня {level}",
    "no skill needs a shield": "ни одно умение не требует щит",
    "no such slot": "такого слота нет",
    "no unlocked support gems": "нет разблокированных вспомогательных камней",
    "no weapon base for the main skill at level {level}": "нет базы оружия для основного умения уровня {level}",
    "not a gear slot": "не слот снаряжения",
    "slot is not optimized": "слот не оптимизирован",
    "two-handed weapon in Weapon 1": "двуручное оружие в Оружии 1",
    "unique kept": "уникальный оставлен",
    "Ascendancy {type} Node": "Узел возвышения {type}",
    "Bloodline {type} Node": "Узел легенды {type}",
    "Crafted mod": "Аффикс изготовления",
    "Item mod": "Аффикс предмета",
    "{type} Node": "Узел {type}",
    "Veiled mod": "Завешанный аффикс",
    "{free} of {spirit} spirit unreserved": "{free} из {Дух} Духа не удержано",
    "spirit is over-reserved by {over} ({reserved} reserved of {spirit})": "Дух перенагружен на {over} ({удержано} удержано из {Дух})",
    "{skill} has {count} supports at level {level} (base sockets: {base}; Lesser Jeweller's Orbs drop around Act 3 / level 25+)": "{skill} имеет {count} поддерживающих камней на уровне {level} (базовые гнёзда: {base}; маленькие Ювелирные Орбы выпадают около Акта 3 / уровня 25+)",
    "main skill {skill} has {count} effective support(s)": "основное умение {skill} имеет {count} эффективных поддерживающих камней",
    "main skill {skill} has {count} support(s) (expected {target}+ at level {level})": "основное умение {skill} имеет {count} поддерживающих камней (ожидается {target}+ на уровне {level})",
    "This support": "Эта поддержка",
    "Any": "Любой",
    "Devotion": "Преданность",
    "Total {stat}": "Итого {stat}",
    "Every addition to {stat} around the socket, counted together": "Каждое добавление к {stat} вокруг гнезда, подсчитанное вместе",
    "Unknown": "Неизвестно",
    "Authorization is invalid. Please Re-Log and reset": "Авторизация недействительна. Пожалуйста, перезайдите и сбросьте",
    "Failed to Get Trade response": "Не удалось получить ответ торговли",
    "Invalid URL": "Неверный URL",
    "Failed to Get Trade Items: {detail}": "Не удалось получить предметы торговли: {detail}",
    "JSON Parse Error: {detail}": "Ошибка разбора JSON: {detail}",
    "Failed to parse trade leagues JSON": "Не удалось разобрать JSON лиг торговли",
    "this row has no trade results": "в этой строке нет результатов торговли",
    "that trade request is no longer wanted": "этот запрос на торговлю больше не нужен",
    "Please re-authenticate": "Пожалуйста, пройдите аутентификацию заново",
    "Response code: {code}": "Код ответа: {code}",
    "Encountered unknown error, check console for details.": "Встречена неизвестная ошибка, проверьте консоль для деталей.",
    "Cannot allocate {kind} connected to weapon set passives": "Нельзя выделить {kind}, подключённый к пассивам набора оружия",
    "Cannot remove main tree {kind} while weapon set {set} is selected": "Нельзя удалить {kind} основного дерева, пока выбран набор оружия {set}",
    "Cannot allocate {kind} while weapon set {set} is selected": "Нельзя выделить {kind}, пока выбран набор оружия {set}",
    "keystones": "кейстоуны",
    "No path reaches this node in weapon set {set}": "В наборе оружия {set} нет пути до этого узла",
    "jewel sockets": "гнёзда самоцветов",
    "You have eligible items missing an anoint: {list}": "У вас есть подходящие предметы без помазания: {list}",
    "You have too many ascendancy points allocated": "У вас слишком много очков возвышения выделено",
    "You have too many secondary ascendancy points allocated": "У вас слишком много вторичных очков возвышения выделено",
    "You have more than one Aspect skill active": "У вас более одного активного умения Аспекта",
    "You do not meet the {attr} requirement of {source}": "Вы не соответствуете требованию {attr} от {source}",
    "You are exceeding augment limit with: {name}": "Вы превышаете лимит наложения сфер с: {name}",
    "You do not have enough {pool} to use: {skills}": "У вас недостаточно {pool} для использования: {skills}",
    "You do not have enough {pool}% to use: {skills}": "У вас недостаточно {pool}% для использования: {skills}",
    "{stat} exceeds in game limit": "{stat} превышает игровой лимит",
    "You have too many gems in your {group} socket group": "У вас слишком много камней в группе гнёзд {group}",
    "You have too many gems in your {slot} slot": "У вас слишком много камней в слоте {slot}",
    "You are exceeding jewel limit with the jewel {name}": "Вы превышаете лимит самоцветов с самоцветом {name}",
    "Your unreserved Life is below 1": "Ваше не удержанное здоровье ниже 1",
    "Your unreserved Mana is negative": "Ваше не удержанная мана отрицательна",
    "Your unreserved Spirit is negative": "Ваше не удержанный дух отрицателен",
    "You have too many {name} lineage support gems allocated. Max allowed is {max}.": "У вас слишком много {name} поддерживающих камней рода выделено. Макс. {max}.",
    "You have too many {name} lineage support gems allocated. Max allowed is {max}. Locations: {list}": "У вас слишком много {name} поддерживающих камней рода выделено. Макс. {max}. Расположение: {list}",
    "You do not have enough Accuracy for Precise Technique": "У вас недостаточно меткость для Точной Техники",
    "Your unreserved Spirit is negative": "Ваше не удержанный дух отрицателен",
    "Vixen's calculation mode for Doom Blast is selected but you do not have Vixen's Entrapment Embroidered Gloves equipped": "Режим расчёта Виксен для Взрыва Судьбы выбран, но у вас не оборудованы перчатки Запутывания Виксен",
    "You may have too much cast speed or too little cooldown reduction to effectively use Vixen's Curse replacement": "У вас может быть слишком высокая скорость колдовства или слишком мало сокращения перезарядки для эффективного использования замены Проклятия Виксен",
    "You have {count} Weapon set {set} passives available": "У вас есть {count} пассивов набора оружия {set} доступно",
    "You have allocated {count} too many weapon set {set} passives": "Вы выделили на {count} слишком много пассивов набора оружия {set}",
}


def main() -> None:
    en_data = load_json(EN_FILE)
    ru_data = load_json(RU_FILE)

    en_keys = set(en_data.keys())
    ru_keys = set(ru_data.keys())
    missing_keys = sorted(en_keys - ru_keys)

    print(f"EN keys: {len(en_keys)}")
    print(f"RU keys: {len(ru_keys)}")
    print(f"Missing keys: {len(missing_keys)}")
    print()

    translations: dict[str, str] = {}
    translated = 0
    untranslated = 0

    for key in missing_keys:
        en_text = en_data[key]
        if not isinstance(en_text, str):
            untranslated += 1
            print(f"  SKIP (non-string): {key}: {type(en_text).__name__}")
            continue

        if en_text in GLOSSARY:
            translations[key] = GLOSSARY[en_text]
            translated += 1
        else:
            untranslated += 1
            print(f"  UNTRANSLATED: {key}: {en_text!r}")

    print()
    print(f"Translated: {translated}")
    print(f"Untranslated: {untranslated}")
    print(f"Total: {translated + untranslated}")

    save_json(OUTPUT_FILE, translations)
    print(f"\nSaved {translated} translations to {OUTPUT_FILE}")


if __name__ == "__main__":
    main()
