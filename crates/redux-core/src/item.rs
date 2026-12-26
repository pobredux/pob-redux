use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ItemRarity {
    #[default]
    Normal,
    Magic,
    Rare,
    Unique,
    Relic,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModLineKind {
    Implicit,
    Explicit,
    Enchant,
    Rune,
    Crafted,
    Fractured,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ItemModLine {
    pub raw: String,
    pub text: String,
    pub kind: ModLineKind,
    pub tags: Vec<String>,
    pub range: f64,
    pub bonded: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub rarity: ItemRarity,
    pub name: String,
    pub base_name: String,
    pub raw: String,
    pub item_level: u32,
    pub level_req: u32,
    pub quality: u32,
    pub sockets: String,
    pub runes: Vec<String>,
    pub catalyst: Option<String>,
    pub catalyst_quality: u32,
    pub corrupted: bool,
    pub fractured: bool,
    pub crafted: bool,
    pub influences: Vec<String>,
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    pub spirit: Option<f64>,
    pub phys_min: Option<f64>,
    pub phys_max: Option<f64>,
    pub crit_chance: Option<f64>,
    pub attack_rate: Option<f64>,
    pub implicits: Vec<ItemModLine>,
    pub explicits: Vec<ItemModLine>,
    pub mod_ranges: FxHashMap<u32, f64>,
}

pub fn parse_item_text(id: u32, raw: &str, mod_ranges: FxHashMap<u32, f64>) -> Item {
    let mut item = Item {
        id,
        raw: raw.to_string(),
        mod_ranges: mod_ranges.clone(),
        ..Default::default()
    };

    let lines: Vec<&str> = raw
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if lines.is_empty() {
        return item;
    }

    let mut idx = 0usize;
    if let Some(rest) = lines[idx].strip_prefix("Rarity:") {
        item.rarity = match rest.trim().to_ascii_uppercase().as_str() {
            "NORMAL" => ItemRarity::Normal,
            "MAGIC" => ItemRarity::Magic,
            "RARE" => ItemRarity::Rare,
            "UNIQUE" => ItemRarity::Unique,
            "RELIC" => ItemRarity::Relic,
            _ => ItemRarity::Normal,
        };
        idx += 1;
    }

    let mut title_lines = Vec::new();
    while idx < lines.len() && title_lines.len() < 2 {
        let l = lines[idx];
        if is_metadata_line(l) || l.starts_with('{') || l.starts_with("Implicits:") {
            break;
        }
        title_lines.push(l);
        idx += 1;
    }
    match title_lines.as_slice() {
        [name, base] => {
            item.name = (*name).to_string();
            item.base_name = (*base).to_string();
        }
        [only] => {
            item.name = (*only).to_string();
            item.base_name = (*only).to_string();
        }
        _ => {}
    }

    let mut implicit_count: Option<usize> = None;
    let mut mod_index = 0u32;

    while idx < lines.len() {
        let line = lines[idx];
        idx += 1;

        if implicit_count.is_none() {
            if let Some(v) = line.strip_prefix("Implicits:") {
                implicit_count = Some(v.trim().parse().unwrap_or(0));
                continue;
            }
            if parse_header_field(&mut item, line) {
                continue;
            }
            // Items without an explicit `Implicits:` marker start mod lines directly.
            implicit_count = Some(0);
        }

        if line == "Corrupted" {
            item.corrupted = true;
            continue;
        }
        if line == "Fractured Item" {
            item.fractured = true;
            continue;
        }
        if line.starts_with("Foil Unique") {
            continue;
        }
        if parse_influence(&mut item, line) {
            continue;
        }

        mod_index += 1;
        let is_implicit = item.implicits.len() < implicit_count.unwrap_or(0);
        let override_range = mod_ranges.get(&mod_index).copied();
        let parsed = parse_mod_line(line, is_implicit, override_range);
        if is_implicit {
            item.implicits.push(parsed);
        } else {
            item.explicits.push(parsed);
        }
    }

    item
}

fn is_metadata_line(line: &str) -> bool {
    const PREFIXES: &[&str] = &[
        "Unique ID:",
        "Item Level:",
        "LevelReq:",
        "Quality:",
        "Sockets:",
        "Rune:",
        "Crafted:",
        "Prefix:",
        "Suffix:",
        "Catalyst:",
        "CatalystQuality:",
        "Armour:",
        "Evasion:",
        "Energy Shield:",
        "Spirit:",
        "Physical Damage:",
        "Critical Strike Chance:",
        "Attacks per Second:",
        "Radius:",
        "Limited to:",
        "Cluster Jewel",
        "Intangibility:",
        "Requires Class",
        "Variant:",
        "Selected Variant:",
    ];
    PREFIXES.iter().any(|p| line.starts_with(p))
}

fn parse_header_field(item: &mut Item, line: &str) -> bool {
    if let Some(v) = line.strip_prefix("Item Level:") {
        item.item_level = v.trim().parse().unwrap_or(0);
        return true;
    }
    if let Some(v) = line.strip_prefix("LevelReq:") {
        item.level_req = v.trim().parse().unwrap_or(0);
        return true;
    }
    if let Some(v) = line.strip_prefix("Quality:") {
        item.quality = v.trim().trim_matches(|c| c == '+' || c == '%').parse().unwrap_or(0);
        return true;
    }
    if let Some(v) = line.strip_prefix("Sockets:") {
        item.sockets = v.trim().to_string();
        return true;
    }
    if let Some(v) = line.strip_prefix("Rune:") {
        item.runes.push(v.trim().to_string());
        return true;
    }
    if let Some(v) = line.strip_prefix("Catalyst:") {
        item.catalyst = Some(v.trim().to_string());
        return true;
    }
    if let Some(v) = line.strip_prefix("CatalystQuality:") {
        item.catalyst_quality = v.trim().parse().unwrap_or(0);
        return true;
    }
    if let Some(v) = line.strip_prefix("Crafted:") {
        item.crafted = v.trim().eq_ignore_ascii_case("true");
        return true;
    }
    if let Some(v) = line.strip_prefix("Armour:") {
        item.armour = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("Evasion:") {
        item.evasion = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("Energy Shield:") {
        item.energy_shield = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("Spirit:") {
        item.spirit = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("Physical Damage:") {
        if let Some((a, b)) = v.trim().split_once('-') {
            item.phys_min = parse_first_number(a);
            item.phys_max = parse_first_number(b);
        }
        return true;
    }
    if let Some(v) = line.strip_prefix("Critical Strike Chance:") {
        item.crit_chance = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("Attacks per Second:") {
        item.attack_rate = parse_first_number(v);
        return true;
    }
    if parse_influence(item, line) {
        return true;
    }
    is_metadata_line(line)
}

fn parse_influence(item: &mut Item, line: &str) -> bool {
    const INFLUENCES: &[&str] = &[
        "Shaper Item",
        "Elder Item",
        "Crusader Item",
        "Redeemer Item",
        "Hunter Item",
        "Warlord Item",
        "Searing Exarch Item",
        "Eater of Worlds Item",
        "Synthesised Item",
    ];
    if INFLUENCES.contains(&line) {
        item.influences.push(line.to_string());
        return true;
    }
    false
}

fn parse_first_number(s: &str) -> Option<f64> {
    let token: String = s
        .trim()
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
        .collect();
    token.parse().ok()
}

pub fn parse_mod_line(line: &str, is_implicit: bool, override_range: Option<f64>) -> ItemModLine {
    let mut rest = line.trim();
    let mut tags = Vec::new();
    let mut range = override_range.unwrap_or(0.5);
    let mut is_enchant = false;
    let mut is_rune = false;
    let mut is_crafted = false;
    let mut is_fractured = false;

    while let Some(after_open) = rest.strip_prefix('{') {
        let Some((brace, remainder)) = after_open.split_once('}') else {
            break;
        };
        if let Some(tag_list) = brace.strip_prefix("tags:") {
            tags.extend(
                tag_list
                    .split(',')
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
            );
        } else if let Some(r) = brace.strip_prefix("range:") {
            if override_range.is_none() {
                if let Ok(parsed) = r.trim().parse::<f64>() {
                    range = parsed.clamp(0.0, 1.0);
                }
            }
        } else {
            match brace {
                "enchant" => is_enchant = true,
                "rune" => is_rune = true,
                "crafted" => is_crafted = true,
                "fractured" => is_fractured = true,
                _ => {}
            }
        }
        rest = remainder;
    }

    let (bonded, clean_body) = match rest.strip_prefix("Bonded:") {
        Some(after) => (true, after.trim()),
        None => (false, rest.trim()),
    };

    let kind = if is_rune {
        ModLineKind::Rune
    } else if is_enchant {
        ModLineKind::Enchant
    } else if is_fractured {
        ModLineKind::Fractured
    } else if is_crafted {
        ModLineKind::Crafted
    } else if is_implicit {
        ModLineKind::Implicit
    } else {
        ModLineKind::Explicit
    };

    let text = resolve_mod_ranges(clean_body, range);
    ItemModLine {
        raw: line.to_string(),
        text,
        kind,
        tags,
        range,
        bonded,
    }
}

pub fn resolve_mod_ranges(text: &str, range: f64) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('(') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(')') else {
            out.push('(');
            rest = after_open;
            continue;
        };
        let inner = &after_open[..close];
        if let Some((lo_s, hi_s)) = split_numeric_range(inner) {
            if let (Ok(lo), Ok(hi)) = (lo_s.parse::<f64>(), hi_s.parse::<f64>()) {
                let interp = lo + (hi - lo) * range;
                let has_decimal = lo_s.contains('.') || hi_s.contains('.');
                if has_decimal {
                    let formatted = format!("{interp:.2}");
                    out.push_str(formatted.trim_end_matches('0').trim_end_matches('.'));
                } else {
                    out.push_str(&(interp.round() as i64).to_string());
                }
                rest = &after_open[close + 1..];
                continue;
            }
        }
        out.push('(');
        out.push_str(inner);
        out.push(')');
        rest = &after_open[close + 1..];
    }
    out.push_str(rest);
    out
}

fn split_numeric_range(inner: &str) -> Option<(&str, &str)> {
    let bytes = inner.as_bytes();
    for i in 1..bytes.len() {
        if bytes[i] == b'-' {
            let a = inner[..i].trim();
            let b = inner[i + 1..].trim();
            if !a.is_empty() && !b.is_empty() {
                return Some((a, b));
            }
        }
    }
    None
}

impl Item {
    pub fn all_mod_lines(&self) -> impl Iterator<Item = &ItemModLine> {
        self.implicits.iter().chain(self.explicits.iter())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_item_tags_ranges_and_runes() {
        let raw = "\
Rarity: RARE
Pain Loop
Amethyst Ring
Catalyst: Necrotic
CatalystQuality: 20
Item Level: 81
LevelReq: 60
Implicits: 1
{tags:chaos_resistance}{range:0.5}+(7-13)% to Chaos Resistance
{tags:elemental_damage}{prefix}{range:1}(35-40)% increased Lightning Damage
{tags:resistance}{suffix}{range:0}+(15-16)% to all Elemental Resistances
Corrupted";
        let item = parse_item_text(11, raw, FxHashMap::default());
        assert_eq!(item.rarity, ItemRarity::Rare);
        assert_eq!(item.name, "Pain Loop");
        assert_eq!(item.base_name, "Amethyst Ring");
        assert_eq!(item.catalyst.as_deref(), Some("Necrotic"));
        assert_eq!(item.catalyst_quality, 20);
        assert!(item.corrupted);
        assert_eq!(item.implicits.len(), 1);
        assert_eq!(item.implicits[0].text, "+10% to Chaos Resistance");
        assert_eq!(item.explicits.len(), 2);
        assert_eq!(item.explicits[0].text, "40% increased Lightning Damage");
        assert_eq!(item.explicits[1].text, "+15% to all Elemental Resistances");
    }

    #[test]
    fn parses_poe2_runes_and_bonded_lines() {
        let raw = "\
Rarity: UNIQUE
Forgotten Warden
Primal Markings
Evasion: 872
Energy Shield: 267
Quality: 20
Sockets: S S S
Rune: Hawk Idol
Implicits: 2
{enchant}{rune}12% increased Rarity of Items found
{enchant}{rune}Bonded: +12% to Cold Resistance
{tags:attribute}{range:0.3}+(20-30) to Dexterity";
        let item = parse_item_text(9, raw, FxHashMap::default());
        assert_eq!(item.evasion, Some(872.0));
        assert_eq!(item.energy_shield, Some(267.0));
        assert_eq!(item.runes, vec!["Hawk Idol"]);
        assert!(item.implicits[1].bonded);
        assert_eq!(item.implicits[1].text, "+12% to Cold Resistance");
        assert_eq!(item.explicits[0].text, "+23 to Dexterity");
    }
}
