use serde_json::{json, Value};

use super::compare::Calculation;
use super::stonefist::Fists;
use super::{lists, Bench, Slot};
use crate::data::ItemData;
use crate::item::{flag, Item, ModLine, Stats};
use crate::pattern::{find, gsub};
use crate::range::{apply_range, is_zero_display_line, Range};
use crate::val::Val;

const SMALL: f64 = 16.0;
const BIG: f64 = 18.0;
const TITLE: f64 = 22.0;
const CAPS: &str = "FONTIN SC";
const ITALIC: &str = "FONTIN SC ITALIC";
const LABEL: &str = "^x7F7F7F";
const MAGIC: &str = "^x8888FF";
const NEGATIVE: &str = "^xDD0022";
const POSITIVE: &str = "^x33FF77";
const UNIQUE: &str = "^xAF6025";
const SOURCE: &str = "^x88FFFF";
const CRAFTED: &str = "^xB8DAF1";
const FRACTURED: &str = "^xA29160";
const UNSUPPORTED: &str = "^xF05050";
pub(super) const TIP: &str = "^x80A080";
const STRENGTH: &str = "^xE05030";
const DEXTERITY: &str = "^x70FF70";
const INTELLIGENCE: &str = "^x7070FF";
const NOT_COUNTED: &str = " ^8(not calculated)";
const SKILL_TIP: &str = "Tip: Hold Shift";

const CATALYSTS_POE2: [&str; 13] = [
    "Life Modifiers",
    "Mana Modifiers",
    "Defence Modifiers",
    "Physical",
    "Fire Modifiers",
    "Cold Modifiers",
    "Lightning Modifiers",
    "Chaos Modifiers",
    "Attack Modifiers",
    "Caster Modifiers",
    "Speed Modifiers",
    "Attribute Modifiers",
    "Minion Modifiers",
];
const CATALYSTS_POE1: [&str; 12] = [
    "Attack Modifiers",
    "Speed Modifiers",
    "Suffix Modifiers",
    "Life and Mana Modifiers",
    "Caster Modifiers",
    "Attribute Modifiers",
    "Physical and Chaos Modifiers",
    "Resistance Modifiers",
    "Prefix Modifiers",
    "Defence Modifiers",
    "Elemental Modifiers",
    "Critical Modifiers",
];
const SPECTRUM_POE1: [(&str, &str); 12] = [
    ("Power", "UniqueJewel170"),
    ("Endurance", "UniqueJewel168"),
    ("Frenzy", "UniqueJewel169"),
    ("Elemental Damage", "UniqueJewel168"),
    ("Elemental Ailments", "UniqueJewel166"),
    ("Elemental Resistances", "UniqueJewel76"),
    ("Armour", "UniqueJewel76"),
    ("Maximum Life", "UniqueJewel165"),
    ("Critical Strike Multiplier", "UniqueJewel167"),
    ("Critical Strike Chance", "UniqueJewel75"),
    ("Mana", "UniqueJewel75"),
    ("\0", ""),
];

#[derive(Clone, Debug, PartialEq)]
pub struct TooltipLine {
    pub size: f64,
    /// None is a line that separates two parts.
    pub text: Option<String>,
    pub font: Option<&'static str>,
}

#[derive(Clone, Debug, Default)]
pub struct Tooltip {
    pub lines: Vec<TooltipLine>,
    pub header: String,
    pub runic: bool,
    closes_colours: bool,
}

impl Tooltip {
    pub fn add(&mut self, size: f64, text: impl AsRef<str>, font: Option<&'static str>) {
        let mut active: Option<String> = None;
        for line in text.as_ref().split('\n') {
            let mut line = format!("{}{line}", active.as_deref().unwrap_or(""));
            if self.closes_colours {
                for (at, _) in line.match_indices('^') {
                    match line.as_bytes().get(at + 1) {
                        Some(b'x') if line.get(at + 2..at + 8).is_some_and(|hex| hex.bytes().all(|b| b.is_ascii_hexdigit())) => active = Some(line[at..at + 8].to_string()),
                        Some(b'7') => active = None,
                        _ => {}
                    }
                }
                if active.is_some() {
                    line.push_str("^7");
                }
            }
            self.lines.push(TooltipLine { size, text: Some(line), font: Some(font.unwrap_or("VAR")) });
        }
    }

    pub fn separate(&mut self, size: f64) {
        if self.lines.last().is_none_or(|l| l.text.is_some()) {
            self.lines.push(TooltipLine { size, text: None, font: None });
        }
    }

    fn big(&mut self, text: impl AsRef<str>) {
        self.add(BIG, text, Some(CAPS));
    }

    fn small(&mut self, text: impl AsRef<str>) {
        self.add(SMALL, text, Some(CAPS));
    }

    pub fn json(&self) -> Value {
        let shown = self.lines.iter().filter(|l| !l.text.as_deref().is_some_and(|t| t.contains(SKILL_TIP)));
        let lines: Vec<Value> = shown
            .map(|l| {
                let centred = l.text.is_some();
                json!({ "size": super::number(l.size), "text": l.text.as_deref().unwrap_or(""), "center": centred, "sep": !centred, "font": l.font })
            })
            .collect();
        json!({ "lines": lines, "header": self.header, "runic": self.runic, "uniqueGem": false })
    }
}

pub(super) fn rarity_colour(rarity: &str) -> &'static str {
    match rarity {
        "MAGIC" => MAGIC,
        "RARE" => "^xFFFF77",
        "UNIQUE" => UNIQUE,
        "RELIC" => "^x60C060",
        _ => "^xC8C8C8",
    }
}

fn changed(value: f64, base: Option<f64>) -> &'static str {
    if base.is_some_and(|b| b != value) {
        MAGIC
    } else {
        "^7"
    }
}

fn needed(value: f64, base: Option<f64>, limit: f64) -> &'static str {
    if value > limit {
        NEGATIVE
    } else {
        changed(value, base)
    }
}

pub(super) fn whole(value: f64) -> String {
    format!("{}", value.trunc() as i64)
}

fn source_text(text: &str) -> String {
    [("unique", UNIQUE), ("normal", "^xC8C8C8"), ("currency", "^xAA9E82"), ("prophecy", "^xB54BFF")]
        .iter()
        .fold(text.to_string(), |text, (kind, colour)| gsub(&text, &format!("{kind}{{([^}}]+)}}"), &format!("{colour}%1{SOURCE}")).into_owned())
}

fn plain_base_name(name: &str) -> String {
    gsub(name, " %(.+%)", "").into_owned()
}

pub(super) fn stat(stats: &Stats, key: &str) -> Option<f64> {
    stats.get(key).and_then(Val::as_num)
}

fn label(poe2: bool, data: &ItemData, item: &Item) -> String {
    let Some(base) = &item.base else {
        return String::new();
    };
    let named = data.rest.get("weaponTypes").get(&base.kind).get("label").as_str().filter(|_| base.has("weapon"));
    let kind = named.unwrap_or_else(|| base.sub_type.as_deref().filter(|_| !poe2).unwrap_or(&base.kind));
    kind.to_string()
}

/// The text of a modifier with its colour, or None for a line that has no value.
pub(crate) fn mod_text(data: &ItemData, line: &ModLine, stored: bool) -> Option<String> {
    let poe2 = data.is_poe2();
    let scalar = match line.display_scalar.filter(|_| poe2) {
        Some(shown) => Some(line.value_scalar.unwrap_or(1.0) * shown),
        None => line.value_scalar,
    };
    let rolls = line.range.is_some() || if poe2 { line.display_scalar.is_some() } else { line.corrupted_range.is_some() };
    let text = if !stored && rolls {
        apply_range(data, &line.line, &Range::One(line.range.unwrap_or(data.default_range)), scalar, line.corrupted_range)
    } else {
        line.line.clone()
    };
    if is_zero_display_line(data, &text) {
        return None;
    }
    if line.is(flag::DISABLED) {
        return Some(format!("{LABEL}{text}"));
    }
    if line.extra.is_some() {
        return Some(format!("{UNSUPPORTED}{text}{NOT_COUNTED}"));
    }
    let custom = "^x5CF0BB";
    let colours: &[(u32, &str)] = if poe2 {
        let custom = if line.is(flag::DESECRATED) { MAGIC } else { custom };
        &[(flag::FRACTURED, FRACTURED), (flag::CRAFTED, CRAFTED), (flag::ENCHANT, CRAFTED), (flag::MUTATED, "^xAE2E3B"), (flag::CUSTOM, custom)]
    } else {
        &[
            (flag::FRACTURED, FRACTURED),
            (flag::CRAFTED, CRAFTED),
            (flag::MUTATED, "^xCD2285"),
            (flag::SCOURGE, "^xFF6E25"),
            (flag::CUSTOM, custom),
            (flag::CRUCIBLE, "^xFFA500"),
            (flag::VESTIGIAL, "^xCBA5F1"),
        ]
    };
    let colour = colours.iter().find(|(bits, _)| line.is(*bits)).map_or(MAGIC, |(_, colour)| colour);
    Some(format!("{colour}{text}"))
}

fn scaled_line(data: &ItemData, line: &ModLine, scale: f64) -> ModLine {
    let mut out = line.clone();
    for part in line.mods() {
        let unscalable = part.tags.iter().any(|t| t.has("unscalable"));
        let inner = part.value.get("mod");
        let (value, name, kind) = match part.value.as_num() {
            Some(value) => (Some(value), &*part.name, &*part.kind),
            None if inner.is_table() => (inner.get("value").as_num(), inner.get("name").as_str().unwrap_or(""), inner.get("type").as_str().unwrap_or("")),
            None => (part.value.get("value").as_num(), "", "fixed"),
        };
        let Some(mut value) = value else {
            continue;
        };
        if !unscalable && kind != "fixed" {
            let listed = data.rest.get("highPrecisionMods").get(name).get(kind).as_num();
            let precision = listed.or_else(|| data.rest.get("defaultHighPrecision").as_num().filter(|_| value.fract() != 0.0));
            value = match precision {
                Some(places) => (value * scale * 10f64.powf(places)).floor() / 10f64.powf(places),
                None => ((value * scale * 100.0 + 0.5).floor() / 100.0).trunc(),
            };
        }
        if let Some(found) = find(&out.line, "%d*%.?%d+") {
            let range = found.start..found.end;
            out.line.replace_range(range, &crate::number::text(value.abs()));
        }
    }
    out
}

impl Bench {
    /// Everything of PoB's item tooltip above the comparison with the build.
    pub fn tooltip(&self, data: &ItemData, item: &Item, slot: Option<&Slot>, stored: bool) -> Tooltip {
        let poe2 = data.is_poe2();
        let mut out = Tooltip { header: item.rarity.to_uppercase(), closes_colours: poe2, ..Default::default() };
        let mut rarity = rarity_colour(&item.rarity);
        if item.base.as_ref().is_some_and(|b| b.kind == "Viscera") {
            out.header = "VISCERA".into();
            rarity = "^x8FA0C2";
        }
        let (Some(base), Some(base_name)) = (&item.base, &item.base_name) else {
            out.add(TITLE, format!("{rarity}{}", item.title.as_deref().unwrap_or(&item.name)), Some(CAPS));
            out.separate(30.0);
            out.add(TITLE, format!("{NEGATIVE}Item base is not supported by the current version."), Some(CAPS));
            return out;
        };
        let fists = Fists::of(data, item).filter(|_| self.facts.stonefist);
        let shown = fists.as_ref().map_or(item, |f| &f.item);
        let base_name = plain_base_name(shown.base_name.as_deref().unwrap_or(base_name));
        match &shown.title {
            Some(title) => {
                out.add(TITLE, format!("{rarity}{title}"), Some(CAPS));
                out.add(TITLE, format!("{rarity}{base_name}"), Some(CAPS));
            }
            None => out.add(TITLE, format!("{rarity}{}{base_name}{}", shown.name_prefix, shown.name_suffix), Some(CAPS)),
        }
        out.runic = poe2 && item.runic;
        out.separate(10.0);
        if stored {
            stored_facts(&mut out, poe2, item);
        }
        let number = if slot.and_then(|s| s.number).unwrap_or(1) == 2 { 1 } else { 0 };
        let flavour = if poe2 { flavour_poe2(data, item) } else { None };
        let quality = item.quality.filter(|q| *q > 0.0).map(|q| format!("{LABEL}Quality: {MAGIC}+{}%", whole(q)));
        if poe2 {
            let origin = flavour.map(|f| f.get("origin")).and_then(Val::as_str).map_or(String::new(), |o| format!("{o} "));
            out.big(format!("{LABEL}{origin}{}", label(true, data, item)));
            quality.iter().for_each(|q| out.big(q));
            for (name, value, of) in [("Charm Slots", item.charm_limit, "charmLimit"), ("Spirit", item.spirit, "spirit")] {
                if let Some(value) = value {
                    out.big(format!("{LABEL}{name}: {}{}", changed(value, base.raw.get(of).as_num()), whole(value)));
                }
            }
        } else if base.has("weapon") {
            out.big(format!("{LABEL}{}", label(false, data, item)));
        }
        if !poe2 && ["weapon", "armour", "flask", "tincture"].iter().any(|k| base.has(k)) {
            quality.iter().for_each(|q| out.big(q));
        }
        if base.has("weapon") {
            if let Some(weapon) = item.weapon[number].as_ref().or(item.weapon[0].as_ref()) {
                weapon_lines(&mut out, poe2, weapon, base.raw.get("weapon"));
            }
        } else if base.has("armour") {
            self.armour_lines(&mut out, poe2, shown, base.raw.get("armour"));
        } else if base.has("flask") {
            flask_lines(&mut out, poe2, &item.flask, base.raw.get("flask"));
            buff_lines(&mut out, item);
        } else if base.has("charm") || base.has("tincture") {
            let (stats, of) = if base.has("charm") { (&item.charm, base.raw.get("charm")) } else { (&item.tincture, base.raw.get("tincture")) };
            let part = |key: &str| (stat(stats, key).unwrap_or(0.0), of.get(key).as_num());
            if base.has("charm") {
                let (lasts, plain) = part("duration");
                out.big(format!("{LABEL}Lasts {}{lasts:.2} {LABEL}Seconds", changed(lasts, plain)));
                charges(&mut out, stats, of);
            } else {
                let ((burn, burns), (cooldown, cools)) = (part("manaBurn"), part("cooldown"));
                out.big(format!("{LABEL}Inflicts Mana Burn every {}{burn:.2} {LABEL}Seconds", changed(burn, burns)));
                out.big(format!("{LABEL}{}{cooldown:.2} {LABEL}Second Cooldown When Deactivated", changed(cooldown, cools)));
            }
            buff_lines(&mut out, item);
        } else if !poe2 && base.kind == "Viscera" {
            let limb = [("viscera_arm", "Upper Limb"), ("viscera_leg", "Lower Limb"), ("viscera_head", "Head"), ("viscera_body", "Torso")];
            if let Some((_, name)) = limb.iter().find(|(tag, _)| base.tag(tag)) {
                out.big(format!("{LABEL}{name}"));
            }
        } else if item.kind() == "Jewel" {
            self.jewel_lines(&mut out, poe2, item, slot);
        }
        let catalysts: &[&str] = if poe2 { &CATALYSTS_POE2 } else { &CATALYSTS_POE1 };
        let catalyst = item.catalyst.and_then(|c| catalysts.get(c.checked_sub(1)?));
        if let Some((name, quality)) = catalyst.zip(item.catalyst_quality.filter(|q| *q > 0.0)) {
            out.big(format!("{LABEL}Quality ({name}): {MAGIC}+{}% (augmented)", whole(quality)));
            out.separate(10.0);
        }
        if poe2 {
            for (count, mark) in [(item.socket_count, "S"), (item.jewel_socket_count, "J")] {
                if count > 0 {
                    out.big(format!("{LABEL}Sockets: {}", vec![mark; count].join(" ")));
                }
            }
            out.separate(10.0);
        } else if !item.sockets.is_empty() {
            out.big(format!("{LABEL}Sockets: {}", socket_text(item)));
        }
        if let Some(tier) = item.talisman_tier {
            out.big(format!("{LABEL}Talisman Tier ^xFFFFFF{}", crate::number::text(tier)));
            out.separate(10.0);
        }
        if !poe2 {
            for (value, text) in [(item.memory_strands, "^xBFE2FAMemory Strands: ^7"), (item.intangibility, "^x9BF4BDIntangibility: ^7")] {
                if let Some(value) = value {
                    out.add(5.0, "", None);
                    out.big(format!("{text}{}{}", whole(value), if text.contains("Intang") { "%" } else { "" }));
                    out.add(5.0, "", None);
                }
            }
            out.separate(10.0);
        }
        self.requirement_lines(&mut out, poe2, item, fists.is_some());
        if let Some(fists) = fists.as_ref().filter(|f| f.estimated || f.partial) {
            out.separate(10.0);
            let why = if fists.partial { "some modifiers could not be resolved" } else { "converted rolls use tier midpoints" };
            out.add(SMALL, format!("^xFF9922Stonefist preview: {why}; import transformed gloves for exact values."), None);
        }
        self.modifier_lines(&mut out, data, (item, shown), slot, stored);
        self.cluster_lines(&mut out, item);
        state_lines(&mut out, poe2, item);
        let lines = if poe2 { flavour.map(|f| f.get("text")) } else { flavour_poe1(data, item, &out) };
        if let Some(lines) = lines {
            for line in lines.strings() {
                out.add(BIG, format!("{UNIQUE}{line}"), Some(ITALIC));
            }
            out.separate(14.0);
        }
        let supports = if poe2 { 0 } else { item.base_mods.iter().filter(|m| &*m.name == "ExtraSupport").count() };
        if item.granted.len() + supports > 0 {
            out.separate(14.0);
            out.add(14.0, format!("{TIP}{SKILL_TIP}"), None);
        }
        out
    }

    fn armour_lines(&self, out: &mut Tooltip, poe2: bool, item: &Item, base: &Val) {
        let stats = &item.armour;
        let value = |name: &str| {
            let flat = stat(stats, name).unwrap_or(0.0);
            match stat(stats, &format!("{name}PerLevel")).filter(|per| poe2 && *per != 0.0) {
                Some(per) => {
                    let part = |key: &str| stat(stats, &format!("{name}{key}")).unwrap_or(0.0);
                    ((part("Flat") + (per * self.level).floor()) * part("Scale") + 0.5).floor()
                }
                None => flat,
            }
        };
        let block = stat(stats, "BlockChance").unwrap_or(0.0);
        if base.has("BlockChance") && block > 0.0 {
            out.big(format!("{LABEL}Chance to Block: {}{}%", changed(block, base.get("BlockChance").as_num()), whole(block)));
        }
        let ward = if poe2 { "Runic Ward" } else { "Ward" };
        for (key, name) in [("Armour", "Armour"), ("Evasion", "Evasion Rating"), ("EnergyShield", "Energy Shield"), ("Ward", ward)] {
            let value = value(key);
            if value > 0.0 {
                out.big(format!("{LABEL}{name}: {}{}", changed(value, stat(stats, &format!("{key}Base"))), whole(value)));
            }
        }
    }

    fn jewel_lines(&self, out: &mut Tooltip, poe2: bool, item: &Item, slot: Option<&Slot>) {
        if let Some(limit) = item.limit {
            out.big(format!("{LABEL}Limited to: ^7{}", crate::number::text(limit)));
        }
        if let Some(class) = &item.class_restriction {
            out.big(format!("{LABEL}Requires Class {}{class}", if *class == self.class { POSITIVE } else { NEGATIVE }));
        }
        if let Some(radius) = &item.jewel_radius_label {
            let lost = item.base.as_ref().is_some_and(|b| b.sub_type.as_deref() == Some("Radius")) && !item.is_unique();
            let grown = self.facts.time_lost_radius;
            let grown = if poe2 && lost && grown > 0.0 { format!(" {LABEL}(+{}% from tree)", crate::number::text(grown)) } else { String::new() };
            out.big(format!("{LABEL}Radius: ^7{radius}{grown}"));
        }
        let held = slot.and_then(|s| s.node_id).zip(item.id).and_then(|(node, id)| self.facts.radius_attributes.get(&(id, node)));
        let parts: Vec<String> = held
            .into_iter()
            .flat_map(|values| [(STRENGTH, "Str"), (DEXTERITY, "Dex"), (INTELLIGENCE, "Int")].into_iter().zip(values))
            .filter(|(_, value)| **value != 0.0)
            .map(|((colour, name), value)| format!("{colour}{} {name}^7", whole(*value)))
            .collect();
        if !parts.is_empty() {
            out.big(format!("{LABEL}Attributes in Radius: {}", parts.join(", ")));
        }
    }

    fn requirement_lines(&self, out: &mut Tooltip, poe2: bool, item: &Item, only_level: bool) {
        let needs = &item.requirements;
        let mut parts = Vec::new();
        if let Some(level) = needs.level.filter(|l| *l > 0.0) {
            parts.push(format!("{LABEL}Level {}{}", needed(level, None, self.level), whole(level)));
        }
        let own = self.attributes.unwrap_or_default();
        if let Some((share, held)) = self.facts.omniscience.filter(|_| !only_level) {
            let omni = (needs.str_mod.max(needs.dex_mod).max(needs.int_mod).max(0.0) * (100.0 / share)).floor();
            if omni > 0.0 || omni > held {
                parts.push(format!("{}{} {LABEL}Omni", needed(omni, Some(0.0), held), whole(omni)));
            }
        } else if !only_level {
            let least = if poe2 { 7.0 } else { 14.0 };
            for (value, plain, have, name) in
                [(needs.str_mod, needs.str, own[0], "Str"), (needs.dex_mod, needs.dex, own[1], "Dex"), (needs.int_mod, needs.int, own[2], "Int")]
            {
                if value > least || value > have {
                    parts.push(format!("{}{} {LABEL}{name}", needed(value, Some(plain), have), whole(value)));
                }
            }
        }
        if !parts.is_empty() {
            out.big(format!("{LABEL}Requires {}", parts.join("^x7F7F7F, ")));
            out.separate(10.0);
        }
    }

    fn modifier_lines(&self, out: &mut Tooltip, data: &ItemData, (item, shown): (&Item, &Item), slot: Option<&Slot>, stored: bool) {
        let poe2 = data.is_poe2();
        let mut scale = 1.0;
        if let Some(effect) = slot.and_then(|s| s.node_id).and_then(|node| self.facts.socket_effect.get(&node)).filter(|_| poe2) {
            if *effect > 0.0 {
                out.separate(10.0);
                out.big(format!("{LABEL}Socketed Jewel Effect: {MAGIC}+{}%", whole(*effect)));
                out.separate(10.0);
            }
            scale += effect / 100.0;
        }
        let lists: [&Vec<ModLine>; 5] = if poe2 {
            [&item.enchant_lines, &item.rune_lines, &shown.implicit_lines, &shown.explicit_lines, &item.crucible_lines]
        } else {
            [&item.enchant_lines, &item.scourge_lines, &item.implicit_lines, &item.explicit_lines, &item.crucible_lines]
        };
        for list in lists.into_iter().filter(|l| !l.is_empty()) {
            for line in list {
                let count = item.line_count(poe2, line);
                if count == 0 {
                    continue;
                }
                let text = if scale == 1.0 { mod_text(data, line, stored) } else { mod_text(data, &scaled_line(data, line, scale), stored) };
                for _ in 0..count {
                    text.iter().for_each(|t| out.big(t));
                }
                if poe2 {
                    self.granted_lines(out, data, line);
                }
            }
            out.separate(10.0);
        }
    }

    fn granted_lines(&self, out: &mut Tooltip, data: &ItemData, line: &ModLine) {
        let colour = |text: &str| if data.parse(text).extra.is_some() { UNSUPPORTED } else { MAGIC };
        let first = line.mods().first();
        if first.is_some_and(|m| &*m.name == "WildwoodEmpowermentsFromCharms") {
            let known = data.rest.get("charmEmpowerments");
            let mut names: Vec<&String> = self.facts.charm_empowerments.iter().filter(|n| known.has(&n.to_ascii_lowercase())).collect();
            names.sort();
            out.small(format!("{LABEL}{}", if names.is_empty() { "No equipped Charms grant Empowerment" } else { "From your Charms:" }));
            for name in names {
                for text in known.get(&name.to_ascii_lowercase()).strings() {
                    out.small(format!("{}{name}: {text}", colour(&text)));
                }
            }
        }
        let lower = line.line.to_ascii_lowercase();
        let affinity = lower.strip_prefix("grants ").filter(|name| name.ends_with(" affinity")).map(|name| data.rest.get("affinities").get(name));
        if let Some(affinity) = affinity.filter(|a| a.is_table()) {
            let tag = affinity.get("tag").as_str().unwrap_or("");
            let count = self.facts.affinity_items.get(tag).copied().unwrap_or(0.0);
            let named = crate::parser::first_upper(&tag.replace('_', " "));
            out.small(format!("{LABEL}Per Equipped Item with a {named} modifier ({}):", whole(count)));
            for (at, text) in affinity.strings().iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                let shade = match colour(text) {
                    MAGIC if at as f64 + 1.0 > count => LABEL,
                    other => other,
                };
                out.small(format!("{shade}{}: {text}", at + 1));
            }
        }
        if let Some(passive) = first.filter(|m| &*m.name == "GrantedPassive") {
            let name = passive.value.as_str().unwrap_or("").trim().to_ascii_lowercase();
            let sockets = passive.value.get("count").as_num().filter(|_| passive.value.get("type").as_str() == Some("SinisterJewelSockets")).unwrap_or(0.0);
            let shown = self.passive_stats.get(&name).into_iter().chain(self.sinister_sockets.iter().take(sockets as usize));
            for text in shown.flatten() {
                out.big(format!("{LABEL}{text}"));
            }
            out.separate(10.0);
        }
    }

    fn cluster_lines(&self, out: &mut Tooltip, item: &Item) {
        if !item.cluster.is_table() {
            return;
        }
        out.separate(10.0);
        let notables = item.jewel.get("clusterJewelNotables").map(Val::strings).unwrap_or_default();
        let keystone = item.jewel.get("clusterJewelKeystone").and_then(Val::as_str).map(str::to_string);
        let names = if notables.is_empty() { keystone.into_iter().collect() } else { notables };
        for passive in names.iter().filter_map(|n| self.cluster_passives.get(n)) {
            out.big(format!("{MAGIC}{}", passive.name));
            for text in &passive.stats {
                out.big(format!("{LABEL}{text}"));
            }
        }
        out.separate(10.0);
    }

    /// The answer to `item_tooltip`; without a calculation only for a tooltip that has no comparison.
    pub fn tooltip_row(&self, data: &ItemData, params: &Value, calc: Option<&dyn Calculation>) -> Result<Value, String> {
        let compared = params["statDifferences"] != false;
        if compared && calc.is_none() {
            return Err("the comparison lines of an item tooltip need the calculation".into());
        }
        let mut own = None;
        let made;
        let (item, stored) = if !params["itemId"].is_null() {
            let id = super::as_number(&params["itemId"]).map(|id| id as i64);
            own = id;
            (id.and_then(|id| self.items.get(&id)).ok_or_else(|| format!("unknown item id {}", super::as_text(&params["itemId"]).unwrap_or_default()))?, false)
        } else if !params["db"].is_null() && !params["name"].is_null() {
            (lists::named(data, params).map_err(|_| format!("unknown database item {}", super::as_text(&params["name"]).unwrap_or_default()))?, true)
        } else if let Some(raw) = params["raw"].as_str() {
            made = Item::from_raw(data, raw);
            made.base.as_ref().ok_or("unrecognised item text")?;
            (&made, true)
        } else {
            return Err("params.itemId, params.db+name, params.raw or params.craft is required".into());
        };
        let slot = super::as_text(&params["slotName"]).and_then(|name| self.slot(&name));
        let mut out = self.tooltip(data, item, slot, stored && params["dbMode"] != false);
        if let Some(calc) = calc.filter(|_| compared) {
            self.add_comparison(data, &mut out, item, own, slot, calc)?;
        } else if item.base.is_some() {
            out.separate(14.0);
            out.add(14.0, format!("{TIP}Tip: Press Ctrl+D in the Items tab to enable the display of stat differences."), None);
        }
        let mut row = out.json();
        row["rarity"] = item.rarity.as_str().into();
        row["itemArt"] = json!({ "game": if data.is_poe2() { "poe2" } else { "poe1" }, "name": item.title.as_ref().unwrap_or(&item.name), "baseName": item.base_name, "rarity": item.rarity });
        Ok(row)
    }
}

fn stored_facts(out: &mut Tooltip, poe2: bool, item: &Item) {
    let shade = "^xFFFF30";
    let names = item.variants.as_deref().unwrap_or(&[]);
    let named = |id: Option<u32>| id.and_then(|id| names.get((id as usize).checked_sub(1)?)).map_or("", String::as_str);
    if item.grouped(poe2) {
        let version = item.versions.as_ref().zip(item.selected_version).and_then(|(all, at)| all.get((at as usize).checked_sub(1)?));
        if let Some(version) = version {
            out.big(format!("{shade}Version: {version}"));
        }
        if poe2 && item.independent_variants() {
            out.big(format!("{shade}Variant: {}", named(item.variant)));
        } else {
            let picked = item.variant_groups.keys().filter_map(|group| Some((*group, *item.group_selections.get(group)?)));
            let picked: Vec<&str> = picked.filter(|(group, id)| item.group_options(*group, false).contains(id)).map(|(_, id)| named(Some(id))).collect();
            if !picked.is_empty() {
                out.big(format!("{shade}Variants: {}", picked.join(", ")));
            }
        }
    } else if names.len() == 1 {
        out.big(format!("{shade}Variant: {}", names[0]));
    } else if !names.is_empty() {
        out.big(format!("{shade}Variant: {} ({} variants)", named(item.variant), names.len()));
    }
    if let Some(league) = &item.league {
        out.big(format!("^xFF5555Exclusive to: {league}"));
    }
    if item.unreleased {
        out.big(format!("{NEGATIVE}Not yet available"));
    }
    if let Some(source) = &item.source {
        out.big(format!("{SOURCE}Source: {}", source_text(source)));
    }
    for path in &item.upgrade_paths {
        out.big(format!("{SOURCE}{}", source_text(path)));
    }
    out.separate(10.0);
}

fn weapon_lines(out: &mut Tooltip, poe2: bool, weapon: &Stats, base: &Val) {
    let value = |key: &str| stat(weapon, key).unwrap_or(0.0);
    let hits = |kind: &str| format!("{}-{}", whole(value(&format!("{kind}Min"))), whole(value(&format!("{kind}Max"))));
    let mut kinds = 0;
    if let Some(dps) = stat(weapon, "PhysicalDPS") {
        out.big(format!("{LABEL}Physical Damage: {MAGIC}{} ({dps:.1} DPS)", hits("Physical")));
        kinds += 1;
    }
    if let Some(dps) = stat(weapon, "ElementalDPS") {
        let elements = [("Fire", "^xB97123"), ("Cold", "^x3F6DB3"), ("Lightning", "^xADAA47")];
        let shown: Vec<_> = elements.iter().filter(|(kind, _)| weapon.contains_key(&format!("{kind}DPS"))).collect();
        let text = shown.iter().map(|(kind, colour)| format!("{colour}{}", hits(kind))).collect::<Vec<_>>().join("^x7F7F7F, ");
        match shown[..] {
            [(kind, _)] if poe2 => out.big(format!("{LABEL}{kind} Damage: {LABEL}{text}")),
            _ if poe2 => out.big(format!("{LABEL}Elemental Damage: {LABEL}{text}")),
            _ => out.big(format!("{LABEL}Elemental Damage: {text}")),
        }
        out.big(format!("{LABEL}Elemental DPS: {MAGIC}{dps:.1}"));
        kinds += 1;
    }
    if let Some(dps) = stat(weapon, "ChaosDPS") {
        out.big(format!("{LABEL}Chaos Damage: ^xD02090{} {MAGIC}({dps:.1} DPS)", hits("Chaos")));
        kinds += 1;
    }
    if kinds > 1 {
        out.big(format!("{LABEL}Total DPS: {MAGIC}{:.1}", value("TotalDPS")));
    }
    let crit = if poe2 { "Critical Hit Chance" } else { "Critical Strike Chance" };
    let shade = |key: &str, of: &str| changed(value(key), base.get(of).as_num());
    out.big(format!("{LABEL}{crit}: {}{:.2}%", shade("CritChance", "CritChanceBase"), value("CritChance")));
    out.big(format!("{LABEL}Attacks per Second: {}{:.2}", shade("AttackRate", "AttackRateBase"), value("AttackRate")));
    if let Some(reload) = stat(weapon, "ReloadTime").filter(|_| poe2) {
        out.big(format!("{LABEL}Reload Time: {}{reload:.2}", shade("ReloadTime", "ReloadTimeBase")));
    }
    let range = value("range");
    if range < 120.0 {
        out.big(format!("{LABEL}Weapon Range: {}{:.1} {LABEL}metres", shade("range", "Range"), range / 10.0));
    }
}

fn charges(out: &mut Tooltip, stats: &Stats, base: &Val) {
    let part = |key: &str| {
        let value = stat(stats, key).unwrap_or(0.0);
        format!("{}{}", changed(value, base.get(key).as_num()), whole(value))
    };
    out.big(format!("{LABEL}Consumes {} {LABEL}of {} {LABEL}Charges on use", part("chargesUsed"), part("chargesMax")));
}

fn flask_lines(out: &mut Tooltip, poe2: bool, flask: &Stats, base: &Val) {
    let lasts = stat(flask, "duration").unwrap_or(0.0);
    let lasting = changed(lasts, base.get("duration").as_num());
    for (key, name) in [("life", "Life"), ("mana", "Mana")] {
        let Some(total) = stat(flask, &format!("{key}Total")) else {
            continue;
        };
        let shade = changed(total, base.get(key).as_num());
        let part = |kind: &str| stat(flask, &format!("{key}{kind}")).unwrap_or(0.0);
        let (gradual, instant) = (part("Gradual"), part("Instant"));
        if gradual != 0.0 {
            out.big(format!("{LABEL}Recovers {shade}{} {LABEL}{name} over {lasting}{lasts:.1}0 {LABEL}Seconds", whole(gradual)));
        }
        if instant != 0.0 {
            out.big(format!("{LABEL}Recovers {shade}{} {LABEL}{name} instantly", whole(instant)));
        }
    }
    if !poe2 && !flask.contains_key("lifeTotal") && !flask.contains_key("manaTotal") {
        out.big(format!("{LABEL}Lasts {lasting}{lasts:.2} {LABEL}Seconds"));
    }
    charges(out, flask, base);
}

fn buff_lines(out: &mut Tooltip, item: &Item) {
    for line in &item.buff_lines {
        match line.extra {
            Some(_) => out.big(format!("{UNSUPPORTED}{}{NOT_COUNTED}", line.line)),
            None => out.big(format!("{MAGIC}{}", line.line)),
        }
    }
}

fn socket_text(item: &Item) -> String {
    let (mut group, mut out) = (0, String::new());
    for (at, socket) in item.sockets.iter().enumerate() {
        if at > 0 {
            out.push_str(if socket.group == group { "^7=" } else { "  " });
            group = socket.group;
        }
        out.push_str(match socket.color {
            'R' => STRENGTH,
            'G' => DEXTERITY,
            'B' => INTELLIGENCE,
            'W' => "^xFFF0F0",
            _ => "^xB0B0B0",
        });
        out.push(socket.color);
    }
    out
}

fn state_lines(out: &mut Tooltip, poe2: bool, item: &Item) {
    let states: Vec<(&str, &str)> = if poe2 {
        let corrupted = if item.double_corrupted { Some("Twice Corrupted") } else { item.corrupted.then_some("Corrupted") };
        [item.mirrored.then_some((MAGIC, "Mirrored")), item.sanctified.then_some((FRACTURED, "Sanctified")), corrupted.map(|c| (NEGATIVE, c))].into_iter().flatten().collect()
    } else {
        [(item.split, "Split"), (item.mirrored, "Mirrored"), (item.corrupted, "Corrupted")].into_iter().filter(|(on, _)| *on).map(|(_, name)| (NEGATIVE, name)).collect()
    };
    if states.is_empty() {
        return;
    }
    if item.explicit_lines.is_empty() {
        out.separate(10.0);
    }
    for (colour, name) in states {
        out.big(format!("{colour}{name}"));
    }
    out.separate(if poe2 { 10.0 } else { 14.0 });
}

fn first_flavour(entries: &Val) -> &Val {
    entries.get(entries.get("first").as_str().unwrap_or(""))
}

fn flavour_poe2<'a>(data: &'a ItemData, item: &Item) -> Option<&'a Val> {
    let limb = item.base.as_ref().is_some_and(|b| b.kind == "Transcendent Limb");
    if !item.is_unique() && !limb {
        return None;
    }
    let title = if limb { "Transcendent Limb" } else { item.title.as_deref()? };
    let entries = data.rest.get("flavour").get(title);
    let found = match (title, item.base_name.as_deref()) {
        ("Grand Spectrum", Some("Ruby")) => entries.get("FourUniqueJewel1"),
        ("Grand Spectrum", Some("Emerald")) => entries.get("FourUniqueJewel2"),
        ("Grand Spectrum", Some("Sapphire")) => entries.get("FourUniqueJewel3"),
        ("Grand Spectrum", _) => return None,
        _ => first_flavour(entries),
    };
    Some(found).filter(|f| f.is_table())
}

fn flavour_poe1<'a>(data: &'a ItemData, item: &'a Item, shown: &Tooltip) -> Option<&'a Val> {
    if let Some(own) = item.base.as_ref().map(|b| b.raw.get("flavourText")).filter(|f| f.is_table()) {
        return Some(own);
    }
    let title = item.title.as_deref().filter(|_| item.is_unique())?;
    let entries = data.rest.get("flavour").get(title.strip_prefix("Foulborn").map_or(title, str::trim_start));
    let found = if title.contains("Grand Spectrum") {
        let texts = shown.lines.iter().filter_map(|l| l.text.as_deref());
        let id = texts.into_iter().find_map(|text| SPECTRUM_POE1.iter().find(|(word, _)| text.contains(word)))?.1;
        entries.get(id)
    } else {
        first_flavour(entries)
    };
    Some(found.get("text")).filter(|f| f.is_table())
}
