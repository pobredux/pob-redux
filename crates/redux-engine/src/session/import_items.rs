//! Items of a character, as pathofexile.com gives them.

use std::collections::BTreeMap;

use redux_core::{Game, NodeId, Result};
use redux_data::describe::{StatWords, ITEM_STATS};
use redux_items::craft::affix_line;
use redux_items::data::{Affix, ItemData, Pool};
use redux_items::item::{flag, AffixSlot, Item, ModLine, Socket, INFLUENCES};
use redux_items::pattern::{capture, escape, find, gmatch, gsub, gsub_with};
use redux_items::range::{roll_range, Range, RANGE};
use redux_items::read::{runeforged_prefix, sanitise};
use redux_items::val::Val;
use serde_json::Value;

use super::items::saved;
use super::Session;

const POE1_PLACES: [(&str, &str); 19] = [
    ("Weapon", "Weapon 1"),
    ("Offhand", "Weapon 2"),
    ("Weapon2", "Weapon 1 Swap"),
    ("Offhand2", "Weapon 2 Swap"),
    ("Helm", "Helmet"),
    ("BodyArmour", "Body Armour"),
    ("Gloves", "Gloves"),
    ("Boots", "Boots"),
    ("Amulet", "Amulet"),
    ("Ring", "Ring 1"),
    ("Ring2", "Ring 2"),
    ("Ring3", "Ring 3"),
    ("Belt", "Belt"),
    ("BrequelGrafts", "Graft 1"),
    ("BrequelGrafts2", "Graft 2"),
    ("VisceraHead", "Head"),
    ("VisceraBody", "Body"),
    ("VisceraArm", "Arm"),
    ("VisceraLeg", "Leg"),
];
const POE2_PLACES: [(&str, &str); 21] = [
    ("Weapon", "Weapon 1"),
    ("Offhand", "Weapon 2"),
    ("Weapon2", "Weapon 1 Swap"),
    ("Offhand2", "Weapon 2 Swap"),
    ("Weapon3", "Weapon 1 Set 3"),
    ("Offhand3", "Weapon 2 Set 3"),
    ("Helm", "Helmet"),
    ("BodyArmour", "Body Armour"),
    ("Gloves", "Gloves"),
    ("Boots", "Boots"),
    ("Amulet", "Amulet"),
    ("Ring", "Ring 1"),
    ("Ring2", "Ring 2"),
    ("Ring3", "Ring 3"),
    ("Belt", "Belt"),
    ("IncursionArmLeft", "Arm 2"),
    ("IncursionArmRight", "Arm 1"),
    ("IncursionLegLeft", "Leg 2"),
    ("IncursionLegRight", "Leg 1"),
    ("AssassinCoin1", "Prospero's Coin 1"),
    ("AssassinCoin2", "Prospero's Coin 2"),
];
const OTHER_WEAPON_SETS: [&str; 4] = ["Weapon2", "Offhand2", "Weapon3", "Offhand3"];
const POE1_CATALYSTS: [&str; 12] = [
    "Attack", "Speed", "Suffix", "Life and Mana", "Caster", "Attribute", "Physical and Chaos Damage", "Resistance", "Prefix", "Defense", "Elemental Damage", "Critical",
];
const FOILS: [&str; 12] = [
    "Amethyst", "Verdant", "Ruby", "Cobalt", "Sunset", "Aureate", "Celestial Quartz", "Celestial Ruby", "Celestial Emerald", "Celestial Aureate", "Celestial Pearl",
    "Celestial Amethyst",
];
const MOD_LISTS: [(&str, &str); 3] = [("implicit", "implicitMods"), ("explicit", "explicitMods"), ("enchant", "enchantMods")];
const POE2_POOLS: [&str; 11] = ["Item", "Flask", "Charm", "Prospero's Coin", "IncursionLimb", "Jewel", "Corruption", "Runes", "Exclusive", "Desecrated", "Bloodmarked"];
const SOCKETED_JEWELS: [&str; 4] = ["Diamond", "Emerald", "Ruby", "Sapphire"];
const TWO_TONED: &str = "Two-Toned Boots";
const ROLLED: &str = "(%-?%d+%.?%d*)";

/// An item that is ready to be worn.
pub(super) struct Arrived {
    pub item: Item,
    pub slot: String,
}

pub(super) struct Reader<'a> {
    pub data: &'a ItemData,
    /// Empty in PoE1, whose items come with text only.
    pub stats: &'a StatWords,
    pub jewel_slots: &'a [NodeId],
    pub first_weapons_only: bool,
}

pub(super) fn list<'v>(value: &'v Value, name: &str) -> &'v [Value] {
    value[name].as_array().map_or(&[], Vec::as_slice)
}

pub(super) fn text_of(value: &Value) -> String {
    match value {
        Value::String(own) => own.clone(),
        Value::Number(own) => own.to_string(),
        _ => String::new(),
    }
}

/// The first value of a property.
pub(super) fn shown(property: &Value) -> String {
    text_of(&property["values"][0][0])
}

pub(super) fn first_number(text: &str) -> Option<f64> {
    capture(text, "(%d+)")?.parse().ok()
}

/// Text without the marks the website puts around its words.
pub(super) fn plain(text: &str) -> String {
    let text = gsub(text, "<[^>]+>{([^}]+)}", "%1");
    let text = gsub(&text, "%[([^|%]]+)%]", "%1");
    gsub(&text, "%[[^|]+|([^|]+)%]", "%1").into_owned()
}

fn lines_of(value: &Value) -> impl Iterator<Item = String> + '_ {
    let text = value.as_str().or_else(|| value["description"].as_str()).unwrap_or_default();
    text.split('\n').filter(|line| !line.is_empty()).map(str::to_string)
}

fn flags_of(value: &Value, names: &[(&str, u32)]) -> u32 {
    names.iter().filter(|(name, _)| value["flags"][name] == true || value[name] == true).map(|(_, bit)| bit).sum()
}

fn is_on(value: &Value) -> bool {
    !matches!(value, Value::Null | Value::Bool(false))
}

/// The line with each rolled value before its range, and the share of the range each value has.
fn with_ranges(line: &str, rolled: &str) -> Option<(String, Vec<f64>)> {
    let mut pattern = String::from("^");
    let mut from = 0;
    for own in gmatch(line, RANGE) {
        pattern.push_str(&escape(&line[from..own.start]));
        pattern.push_str(ROLLED);
        from = own.end;
    }
    pattern.push_str(&escape(&line[from..]));
    pattern.push('$');
    let found = find(rolled, &pattern)?;
    let mut shares = Vec::new();
    let out = gsub_with(line, "%((%-?%d+%.?%d*)%-(%-?%d+%.?%d*)%)", |own| {
        let value = found.cap(shares.len());
        let number = |text: &str| text.parse().unwrap_or(0.0);
        shares.push(roll_range(number(value), number(own.cap(0)), number(own.cap(1))));
        Some(format!("{value}({}-{})", own.cap(0), own.cap(1)))
    });
    Some((out.into_owned(), shares))
}

#[derive(Default)]
struct ModLines {
    implicit: Vec<ModLine>,
    explicit: Vec<ModLine>,
    enchant: Vec<ModLine>,
    prefixes: Vec<AffixSlot>,
    suffixes: Vec<AffixSlot>,
}

impl ModLines {
    fn list(&mut self, name: &str) -> &mut Vec<ModLine> {
        match name {
            "implicit" => &mut self.implicit,
            "enchant" => &mut self.enchant,
            _ => &mut self.explicit,
        }
    }
}

impl Reader<'_> {
    fn is_poe2(&self) -> bool {
        self.data.is_poe2()
    }

    pub fn clean(&self, text: &str) -> String {
        sanitise(text, self.is_poe2())
    }

    pub fn place_of(&self, own: &Value) -> Option<String> {
        let inventory = own["inventoryId"].as_str()?;
        let x = own["x"].as_u64().unwrap_or(0);
        if inventory == "PassiveJewels" {
            return self.jewel_slots.get(usize::try_from(x).ok()?).map(|node| format!("Jewel {node}"));
        }
        if inventory == "Flask" {
            return Some(if self.is_poe2() && x > 1 { format!("Charm {}", x - 1) } else { format!("Flask {}", x + 1) });
        }
        if self.first_weapons_only && OTHER_WEAPON_SETS.contains(&inventory) {
            return None;
        }
        let places = if self.is_poe2() { &POE2_PLACES[..] } else { &POE1_PLACES[..] };
        places.iter().find(|(name, _)| *name == inventory).map(|(_, slot)| slot.to_string())
    }

    fn rarity(&self, own: &Value) -> Option<&'static str> {
        Some(match own["frameType"].as_u64()? {
            0 => "NORMAL",
            1 => "MAGIC",
            2 => "RARE",
            3 => "UNIQUE",
            9 | 10 => "RELIC",
            15 if !self.is_poe2() => "NORMAL",
            11 if self.is_poe2() => "NORMAL",
            12 if self.is_poe2() => "MAGIC",
            13 if self.is_poe2() => "RARE",
            14 if self.is_poe2() => "UNIQUE",
            _ => return None,
        })
    }

    /// The item and what it holds in jewel sockets. An item of an unknown base is left out.
    pub fn read(&self, own: &Value, slot: &str) -> Option<Vec<Arrived>> {
        let mut own = own.clone();
        let mut item = Item::default();
        item.rarity = self.rarity(&own)?.into();
        self.name(&mut item, &mut own);
        item.base = item.base_name.as_ref().and_then(|name| self.data.base_named(name)).cloned();
        let base = item.base.clone()?;
        item.unique_id = own["id"].as_str().map(str::to_string);
        item.item_level = own["ilvl"].as_f64().filter(|level| *level > 0.0);
        let has_quality = if self.is_poe2() { base.has("quality") } else { ["weapon", "armour", "flask", "tincture"].iter().any(|kind| base.has(kind)) };
        item.quality = has_quality.then_some(0.0);
        self.read_properties(&mut item, &own);
        self.read_state(&mut item, &own);
        let inside = self.read_sockets(&mut item, &mut own, slot);
        self.read_requirements(&mut item, &own);
        self.read_lines(&mut item, &own);
        if item.crafted {
            let limits = Item::from_raw(self.data, &item.text(self.data));
            if item.prefixes.slots.len() > limits.prefixes.slots.len() || item.suffixes.slots.len() > limits.suffixes.slots.len() {
                item.crafted = false;
                item.prefixes.slots.clear();
                item.suffixes.slots.clear();
                item.explicit_lines.iter_mut().for_each(|line| line.set(flag::CUSTOM, false));
            }
        }
        if self.is_poe2() {
            item.base = None;
        }
        let read = Item::from_raw(self.data, &item.text(self.data));
        read.base.as_ref()?;
        let mut out = inside;
        out.push(Arrived { item: read, slot: slot.into() });
        Some(out)
    }

    fn name(&self, item: &mut Item, own: &mut Value) {
        let said = |name: &str| self.clean(own[name].as_str().unwrap_or_default());
        let kind = said("typeLine");
        if own["name"].as_str().is_some_and(|name| !name.is_empty()) {
            let mut base = kind.replace("Synthesised ", "");
            if !self.is_poe2() {
                base = base.strip_prefix("Vestigial ").map_or(base.clone(), str::to_string);
            }
            let title = said("name");
            item.name = format!("{title}, {base}");
            item.title = Some(title);
            item.base_name = Some(if !self.is_poe2() && base == TWO_TONED { format!("{TWO_TONED} (Armour/Energy Shield)") } else { base });
            return;
        }
        item.name = kind;
        let named = if self.is_poe2() {
            let base = said("baseType");
            item.name.find(&base).map(|at| (base.clone(), at, base.len()))
        } else {
            if item.name.contains("Energy Blade") {
                let types = self.data.rest.get("weaponTypeInfo");
                let one_handed = list(own, "properties").iter().any(|own| types.get(own["name"].as_str().unwrap_or_default()).get("oneHand").truthy());
                item.name = format!("Energy Blade {} Handed", if one_handed { "One" } else { "Two" });
                item.rarity = "NORMAL".into();
                own["implicitMods"] = Value::Array(Vec::new());
                own["explicitMods"] = Value::Array(Vec::new());
            }
            let two_toned = || item.name.find(TWO_TONED).map(|at| (format!("{TWO_TONED} (Armour/Energy Shield)"), at, TWO_TONED.len()));
            self.data.base_within(&item.name).map(|(base, at)| (base.to_string(), at, base.len())).or_else(two_toned)
        };
        if let Some((base, at, length)) = named {
            item.name_prefix = item.name[..at].into();
            item.name_suffix = item.name[at + length..].into();
            item.base_name = Some(base);
        }
    }

    fn read_properties(&self, item: &mut Item, own: &Value) {
        for property in list(own, "properties") {
            let name = property["name"].as_str().unwrap_or_default();
            let name = if self.is_poe2() { plain(name) } else { name.to_string() };
            let value = shown(property);
            match name.as_str() {
                "Quality" => item.quality = first_number(&value),
                "Radius" => item.jewel_radius_label = Some(value.clone()),
                "Limited to" => item.limit = value.parse().ok(),
                "Memory Strands" if !self.is_poe2() => item.memory_strands = value.parse().ok(),
                "Evasion Rating" | "Energy Shield" if !self.is_poe2() => self.settle_two_toned(item, &name),
                _ if name.contains("Intangibility") && !self.is_poe2() => item.intangibility = first_number(&value),
                _ => {
                    if let Some(kind) = capture(&name, "Quality %((.*) Modifiers%)") {
                        let known = redux_items::item::catalysts(true).iter().position(|(_, own, _)| *own == kind);
                        let known = if self.is_poe2() { known } else { POE1_CATALYSTS.iter().position(|own| *own == kind) };
                        item.catalyst = known.map(|at| at + 1);
                        item.catalyst_quality = first_number(&value);
                    }
                }
            }
            let defence = match name.as_str() {
                "Energy Shield" => "EnergyShield",
                "Armour" => "Armour",
                "Evasion Rating" => "Evasion",
                "Runic Ward" if self.is_poe2() => "Ward",
                "Ward" if !self.is_poe2() => "Ward",
                _ => continue,
            };
            let sum: f64 = list(property, "values").iter().filter_map(|value| text_of(&value[0]).parse::<f64>().ok()).sum();
            let held = item.armour.get(defence).and_then(Val::as_num).unwrap_or(0.0);
            item.armour.insert(defence.into(), Val::Num(held + sum));
        }
    }

    fn settle_two_toned(&self, item: &mut Item, defence: &str) {
        let next = match (defence, item.base_name.as_deref().and_then(|name| name.strip_prefix(TWO_TONED))) {
            ("Evasion Rating", Some(" (Armour/Energy Shield)")) => " (Armour/Evasion)",
            ("Energy Shield", Some(" (Armour/Evasion)")) => " (Evasion/Energy Shield)",
            _ => return,
        };
        let name = format!("{TWO_TONED}{next}");
        item.base = self.data.base_named(&name).cloned();
        item.base_name = Some(name);
    }

    fn read_state(&self, item: &mut Item, own: &Value) {
        let on = |name: &str| is_on(&own[name]);
        item.mirrored = on("duplicated") || on("mirrored");
        item.corrupted = on("corrupted");
        item.fractured = on("fractured");
        if self.is_poe2() {
            item.sanctified = on("sanctified");
            item.double_corrupted = on("doubleCorrupted");
            item.desecrated = on("desecrated");
            item.mutated = on("mutated");
            return;
        }
        item.split = on("split");
        item.synthesised = on("synthesised");
        item.vestigial = on("vestigial");
        for (held, (key, name)) in item.influences.iter_mut().zip(INFLUENCES) {
            let also = match key {
                "cleansing" => "searing",
                "tangle" => "tangled",
                _ => "",
            };
            *held = is_on(&own["influences"][name.to_lowercase()]) || !also.is_empty() && on(also);
        }
        if on("foilVariation") || on("isRelic") {
            let named = own["foilVariation"].as_u64().and_then(|at| FOILS.get(usize::try_from(at).ok()?.checked_sub(1)?));
            item.foil = Some(named.map_or("Rainbow", |own| own).into());
        }
    }

    fn read_sockets(&self, item: &mut Item, own: &mut Value, slot: &str) -> Vec<Arrived> {
        let mut inside = Vec::new();
        if self.is_poe2() {
            let sockets = list(own, "sockets");
            let holds_jewel = |socket: &Value| socket["type"] == "jewel";
            item.jewel_socket_count = sockets.iter().filter(|own| holds_jewel(own)).count();
            item.socket_count = sockets.len() - item.jewel_socket_count;
            for held in list(own, "socketedItems") {
                let base = held["baseType"].as_str().unwrap_or_default();
                if !SOCKETED_JEWELS.contains(&base) {
                    item.runes.push(base.into());
                    continue;
                }
                let at = held["socket"].as_u64().unwrap_or(0) as usize;
                let others = sockets.iter().take(at + 1).filter(|own| !holds_jewel(own)).count();
                inside.extend(self.read(held, &format!("{slot} Jewel Socket {}", at + 1 - others.min(at))).into_iter().flatten());
            }
            return inside;
        }
        for socket in list(own, "sockets") {
            let color = socket["sColour"].as_str().and_then(|own| own.chars().next()).unwrap_or('R');
            item.sockets.push(Socket { color, group: socket["group"].as_u64().unwrap_or(0) as u32 });
        }
        let abyssal = item.sockets.iter().filter(|own| own.color == 'A').count();
        item.abyssal_socket_count = abyssal;
        if let Some(lines) = own["explicitMods"].as_array_mut().filter(|_| abyssal > 0 && item.name.contains("Energy Blade")) {
            lines.push(format!("Has {abyssal} Abyssal Sockets").into());
        }
        let jewels = list(own, "socketedItems").iter().filter(|held| is_on(&held["abyssJewel"]));
        for (held, at) in jewels.zip(1..) {
            inside.extend(self.read(held, &format!("{slot} Abyssal Socket {at}")).into_iter().flatten());
        }
        inside
    }

    fn read_requirements(&self, item: &mut Item, own: &Value) {
        if list(own, "socketedItems").is_empty() {
            for need in list(own, "requirements") {
                match need["name"].as_str().unwrap_or_default() {
                    "Level" => item.requirements.level = first_number(&shown(need)),
                    "Class:" => item.class_restriction = Some(shown(need)),
                    "Charm Slots:" if self.is_poe2() => item.charm_limit = shown(need).parse().ok(),
                    _ => {}
                }
            }
        }
        if self.is_poe2() && matches!(item.rarity.as_str(), "UNIQUE" | "RELIC") {
            let known = self.data.uniques().get(&item.name).or_else(|| {
                let (title, base) = (item.title.as_ref()?, item.base_name.as_ref()?);
                let original = runeforged_prefix(base).and_then(|prefix| base.get(prefix.len() + 1..)).unwrap_or(base);
                let title = self.data.rest.get("renamedUniques").get(title).as_str().unwrap_or(title);
                self.data.uniques().get(&format!("{title}, {original}"))
            });
            if let Some(known) = known {
                item.requirements.level = known.requirements.natural_level.or(known.requirements.level);
            }
        }
    }

    fn line(&self, text: &str, flags: u32) -> ModLine {
        ModLine { flags, ..ModLine::from_text(self.data, text) }
    }

    fn read_lines(&self, item: &mut Item, own: &Value) {
        if self.is_poe2() { self.read_poe2_lines(item, own) } else { self.read_poe1_lines(item, own) }
        let custom = if item.crafted { flag::CUSTOM } else { 0 };
        for line in list(own, "flavourText").iter().flat_map(lines_of) {
            let inner = line.find('{').zip(line.find('}')).filter(|(open, close)| close > open).map(|(open, close)| &line[open + 1..close]);
            let line = self.line(inner.unwrap_or(&line), custom);
            if line.parsed.as_ref().is_some_and(|own| own.mods.is_some()) {
                item.explicit_lines.push(line);
            }
        }
    }

    fn read_poe1_lines(&self, item: &mut Item, own: &Value) {
        let read = |name: &str, always: u32, flags: &[(&str, u32)]| -> Vec<ModLine> {
            let own = list(own, name).iter();
            own.flat_map(|own| lines_of(own).map(move |line| (line, always | flags_of(own, flags)))).map(|(line, flags)| self.line(&line, flags)).collect()
        };
        item.enchant_lines = read("enchantMods", flag::CRAFTED, &[]);
        item.scourge_lines = read("scourgeMods", flag::SCOURGE, &[]);
        item.implicit_lines = read("implicitMods", 0, &[("vestigial", flag::VESTIGIAL)]);
        item.explicit_lines = read("fracturedMods", flag::FRACTURED, &[]);
        let flags = [("fractured", flag::FRACTURED), ("crafted", flag::CRAFTED), ("mutated", flag::MUTATED), ("vestigial", flag::VESTIGIAL)];
        item.explicit_lines.extend(read("explicitMods", 0, &flags));
        item.crucible_lines = read("crucibleMods", flag::CRUCIBLE, &[]);
        item.explicit_lines.extend(read("craftedMods", flag::CRAFTED, &[]));
        item.explicit_lines.extend(read("mutatedMods", flag::MUTATED, &[]));
    }

    fn read_poe2_lines(&self, item: &mut Item, own: &Value) {
        let base = item.base.as_ref().filter(|_| matches!(item.rarity.as_str(), "MAGIC" | "RARE"));
        let pool = base.and_then(|base| self.data.affix_pool(base));
        let mut lines = if self.knows_mods(own) {
            item.crafted = base.is_some();
            self.lines_from_mods(own, pool.as_deref())
        } else {
            let mut lines = ModLines::default();
            let flags = [("fractured", flag::FRACTURED), ("crafted", flag::CRAFTED), ("mutated", flag::MUTATED), ("desecrated", flag::DESECRATED)];
            for (name, said) in MOD_LISTS {
                let always = if name == "enchant" { flag::ENCHANT } else { 0 };
                let own = list(own, said).iter().flat_map(|own| lines_of(own).map(move |line| ModLine { line, flags: always | flags_of(own, &flags), ..Default::default() }));
                lines.list(name).extend(own);
            }
            lines
        };
        let grants = |own: &Value| {
            let level = text_of(&own["values"][0][0]);
            format!("{}: {}", text_of(&own["name"]), if level.is_empty() { "unknown" } else { &level })
        };
        lines.implicit.extend(list(own, "grantedSkills").iter().map(|own| self.line(&grants(own), 0)));
        item.rune_lines = list(own, "runeMods").iter().flat_map(lines_of).map(|line| self.line(&line, flag::ENCHANT | flag::RUNE)).collect();
        (item.enchant_lines, item.implicit_lines, item.explicit_lines) = (lines.enchant, lines.implicit, lines.explicit);
        (item.prefixes.slots, item.suffixes.slots) = (lines.prefixes, lines.suffixes);
    }

    fn known_mod(&self, own: &Value) -> Option<&Affix> {
        let id = own["id"].as_str()?;
        POE2_POOLS.iter().find_map(|pool| self.data.pool(pool)?.get(id)).map(|own| &**own)
    }

    fn describe(&self, own: &Value) -> Vec<String> {
        let stats: BTreeMap<String, f64> = own["stats"].as_object().into_iter().flatten().filter_map(|(name, value)| Some((name.clone(), value.as_f64()?))).collect();
        self.stats.describe(&stats, ITEM_STATS).into_iter().map(|own| own.line).collect()
    }

    /// Whether the ids of the modifiers give every line, so that the item keeps its affixes and their tags.
    fn knows_mods(&self, own: &Value) -> bool {
        let mut counts = BTreeMap::from(MOD_LISTS.map(|(name, _)| (name, 0)));
        for (group, mods) in own["mods"].as_object().into_iter().flatten() {
            let group = if counts.contains_key(group.as_str()) { group.as_str() } else { "explicit" };
            for own in mods.as_array().into_iter().flatten() {
                let lines = self.describe(own);
                if self.known_mod(own).is_none() && lines.iter().any(|line| line.contains(|c: char| c.is_ascii_digit())) {
                    return false;
                }
                counts.entry(group_name(group)).and_modify(|count| *count += lines.len());
            }
        }
        MOD_LISTS.iter().all(|(name, said)| list(own, said).len() <= counts[name])
    }

    fn lines_from_mods(&self, own: &Value, pool: Option<&Pool>) -> ModLines {
        let mut out = ModLines::default();
        let groups: BTreeMap<&String, &Value> = own["mods"].as_object().into_iter().flatten().collect();
        for (group, mods) in groups {
            let own_flag = match group.as_str() {
                "enchant" => flag::ENCHANT,
                "fractured" => flag::FRACTURED,
                "crafted" => flag::CRAFTED,
                "desecrated" => flag::DESECRATED,
                "mutated" => flag::MUTATED,
                _ => 0,
            };
            let name = group_name(group);
            for own in mods.as_array().into_iter().flatten() {
                let known = self.known_mod(own);
                let mut lines = self.describe(own);
                let radius = known.and_then(|own| own.raw.get("nodeType").as_num());
                let prefix = match radius.map(|kind| kind as u32) {
                    Some(1) => "Small Passive Skills in Radius also grant ",
                    Some(2) => "Notable Passive Skills in Radius also grant ",
                    _ => "",
                };
                lines.iter_mut().for_each(|line| line.insert_str(0, prefix));
                let (lines, shares) = ranged_lines(known, lines);
                let id = own["id"].as_str().unwrap_or_default();
                let affix = known.filter(|own| pool.is_some_and(|pool| pool.contains_key(id)) && (own.is("Prefix") || own.is("Suffix")));
                let affix = affix.zip(shares);
                let custom = pool.is_some() && name == "explicit" && affix.is_none();
                for (at, line) in lines.into_iter().enumerate() {
                    let mut line = match known {
                        Some(own) => affix_line(own, at, line),
                        None => ModLine { line, ..Default::default() },
                    };
                    line.set(own_flag, true);
                    line.set(flag::CUSTOM, custom);
                    out.list(name).push(line);
                }
                if let Some((own, shares)) = affix {
                    let range = if shares.len() > 1 { Some(Range::Many(shares)) } else { shares.first().map(|own| Range::One(*own)) };
                    let slot = AffixSlot { mod_id: id.into(), range, flags: own_flag };
                    if own.is("Prefix") { out.prefixes.push(slot) } else { out.suffixes.push(slot) }
                }
            }
        }
        for (name, _) in MOD_LISTS {
            out.list(name).sort_by(|a, b| a.order.unwrap_or(0.0).total_cmp(&b.order.unwrap_or(0.0)));
        }
        out
    }
}

fn group_name(group: &str) -> &'static str {
    match group {
        "implicit" => "implicit",
        "enchant" => "enchant",
        _ => "explicit",
    }
}

/// The lines of a modifier with their ranges, and where each value lies when every line fits the modifier.
fn ranged_lines(known: Option<&Affix>, lines: Vec<String>) -> (Vec<String>, Option<Vec<f64>>) {
    let mut shares = known.filter(|own| own.lines.len() == lines.len()).map(|_| Vec::new());
    let mut out = Vec::with_capacity(lines.len());
    for (at, line) in lines.into_iter().enumerate() {
        let ranged = match (&shares, known) {
            (Some(_), Some(own)) => with_ranges(&own.lines[at], &line),
            _ => None,
        };
        match (ranged, &mut shares) {
            (Some((line, own)), Some(shares)) => {
                shares.extend(own);
                out.push(line);
            }
            _ => {
                shares = None;
                out.push(line);
            }
        }
    }
    (out, shares)
}

impl Session {
    pub(super) fn item_reader(&self, first_weapons_only: bool) -> Result<Reader<'_>> {
        let words = self.engine.words();
        let jewel_slots = &self.engine.tree().jewel_slots;
        Ok(Reader { data: words.items(self.game())?, stats: words.item_stats()?, jewel_slots, first_weapons_only })
    }

    /// Stores an item under the number of the same item, or under a free one.
    pub(super) fn store(&mut self, item: &mut Item) -> Result<u32> {
        let held = item.unique_id.as_ref().and_then(|own| self.build.items.values().filter(|held| super::merge::unique_id(held) == Some(own)).map(|held| held.id).min());
        let id = held.or_else(|| (1..).find(|id| !self.build.items.contains_key(id))).unwrap_or(1);
        item.id = Some(id.into());
        let own = saved(item, self.engine.words().items(self.game())?)?;
        if self.build.items.insert(id, own).is_none() {
            self.build.item_order.push(id);
        }
        Ok(id)
    }

    /// Stores the items and puts each in its slot, or in that slot of another item set.
    pub(super) fn receive(&mut self, arrived: Vec<Arrived>, set: Option<u32>) -> Result<()> {
        for Arrived { mut item, slot } in arrived {
            let id = self.store(&mut item)?;
            match set.filter(|set| *set != self.build.active_item_set) {
                Some(set) => {
                    if let Some(set) = self.build.item_sets.iter_mut().find(|own| own.id == set) {
                        set.slots.insert(slot, id);
                    }
                }
                None => {
                    let was_active = self.build.active_item_set_ref().and_then(|set| set.active_slots.get(&slot)).copied();
                    self.put(&slot, id);
                    let open = self.build.active_item_set;
                    if let Some(set) = self.build.item_sets.iter_mut().find(|own| own.id == open).filter(|_| was_active.is_none()) {
                        set.active_slots.remove(&slot);
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn body_rune_slot(&self, own: &Value) -> Option<&'static str> {
        let at = own["x"].as_u64().filter(|_| self.game() == Game::Poe2 && own["inventoryId"] == "Chakra")?;
        super::gear::BODY_RUNES.get(usize::try_from(at).ok()?).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rolled_line_keeps_the_place_of_each_value() {
        let (line, shares) = with_ranges("Adds (1-3) to (30-40) Lightning Damage", "Adds 2 to 35 Lightning Damage").unwrap();
        assert_eq!((line.as_str(), shares), ("Adds 2(1-3) to 35(30-40) Lightning Damage", vec![0.5, 0.5]));
        assert_eq!(with_ranges("+(5-8) to Strength", "+7 to Dexterity"), None);
    }
}
