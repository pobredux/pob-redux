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
    pub variants: Vec<u32>,
    pub variant_groups: Vec<u32>,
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
    pub selected_variants: Vec<u32>,
    pub selected_group_variants: Vec<(u32, u32)>,
    pub armour_percentile: Option<f64>,
    pub evasion_percentile: Option<f64>,
    pub es_percentile: Option<f64>,
    pub corrupted: bool,
    #[serde(default)]
    pub limit: Option<u32>,
    #[serde(default)]
    pub radius: Option<String>,
    pub fractured: bool,
    pub crafted: bool,
    pub influences: Vec<String>,
    pub armour: Option<f64>,
    pub evasion: Option<f64>,
    pub energy_shield: Option<f64>,
    pub ward: Option<f64>,
    pub spirit: Option<f64>,
    pub block: Option<f64>,
    pub phys_min: Option<f64>,
    pub phys_max: Option<f64>,
    pub crit_chance: Option<f64>,
    pub attack_rate: Option<f64>,
    pub implicits: Vec<ItemModLine>,
    pub explicits: Vec<ItemModLine>,
    pub mod_ranges: FxHashMap<u32, f64>,
    #[serde(default)]
    pub unread: crate::Unread,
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

    let implicits_pos = lines.iter().position(|l| l.starts_with("Implicits:"));

    let mut title_lines = Vec::new();
    let title_limit = implicits_pos.unwrap_or(lines.len());
    while idx < title_limit && title_lines.len() < 2 {
        let l = lines[idx];
        if l.starts_with('{') || is_known_header_line(l) {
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

    let implicit_count = if let Some(pos) = implicits_pos {
        for &hline in &lines[idx..pos] {
            parse_header_field(&mut item, hline);
        }
        idx = pos + 1;
        lines[pos]
            .strip_prefix("Implicits:")
            .and_then(|v| v.trim().parse::<usize>().ok())
            .unwrap_or(0)
    } else {
        while idx < lines.len() {
            let l = lines[idx];
            if l.starts_with('{') || !parse_header_field(&mut item, l) {
                break;
            }
            idx += 1;
        }
        0
    };

    let mut mod_index = 0u32;
    let mut seen_implicits = 0usize;

    while idx < lines.len() {
        let line = lines[idx];
        idx += 1;

        if line == "Corrupted" || line == "Twice Corrupted" {
            item.corrupted = true;
            continue;
        }
        if parse_jewel_field(&mut item, line) {
            continue;
        }
        if line == "Fractured Item" {
            item.fractured = true;
            continue;
        }
        if line == "Mirrored" || line == "Split" || line == "Unidentified" || line.starts_with("Foil Unique") {
            continue;
        }
        if parse_influence(&mut item, line) {
            continue;
        }

        let mut line_owned = line.to_string();
        while idx < lines.len() {
            let next = lines[idx];
            let stray = next.starts_with("also be ") && !line_owned.ends_with(" can");
            if continues_previous_line(next) && !stray {
                line_owned.push(' ');
                line_owned.push_str(next);
                idx += 1;
            } else {
                break;
            }
        }

        mod_index += 1;
        let is_implicit = seen_implicits < implicit_count;
        if is_implicit {
            seen_implicits += 1;
        }
        let override_range = mod_ranges.get(&mod_index).copied();
        let parsed = parse_mod_line(&line_owned, is_implicit, override_range);
        if !item.selected_group_variants.is_empty() && !parsed.variants.is_empty() {
            let chosen = |(group, variant): &(u32, u32)| {
                parsed.variant_groups.contains(group) && parsed.variants.contains(variant)
            };
            if !item.selected_group_variants.iter().any(chosen) {
                continue;
            }
        } else if !parsed.variants.is_empty() && !item.selected_variants.is_empty() {
            let active = parsed
                .variants
                .iter()
                .any(|v| item.selected_variants.contains(v));
            if !active {
                continue;
            }
        }
        if is_implicit {
            item.implicits.push(parsed);
        } else {
            item.explicits.push(parsed);
        }
    }

    item
}

fn is_known_header_line(line: &str) -> bool {
    if let Some((key, _)) = line.split_once(':') {
        let k = key.trim();
        // PoB header keys are short identifier-like labels before `Implicits:`.
        if !k.is_empty()
            && k.len() <= 32
            && k.chars().all(|c| c.is_ascii_alphanumeric() || c == ' ')
            && !matches!(k, "Grants Skill" | "Allocates" | "Bonded")
        {
            return true;
        }
    }
    matches!(
        line,
        "Shaper Item"
            | "Elder Item"
            | "Crusader Item"
            | "Redeemer Item"
            | "Hunter Item"
            | "Warlord Item"
            | "Searing Exarch Item"
            | "Eater of Worlds Item"
            | "Synthesised Item"
    )
}

fn parse_jewel_field(item: &mut Item, line: &str) -> bool {
    if let Some(radius) = line.strip_prefix("Radius: ") {
        item.radius = Some(radius.trim().to_string());
        return true;
    }
    if let Some(limit) = line.strip_prefix("Limited to: ") {
        item.limit = limit.split_whitespace().next().and_then(|n| n.parse().ok());
        return true;
    }
    false
}

fn parse_header_field(item: &mut Item, line: &str) -> bool {
    if parse_jewel_field(item, line) {
        return true;
    }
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
        item.catalyst_quality = 20;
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
    if let Some((group, variant)) = line.strip_prefix("Selected Variant Group:").and_then(|v| v.split_once('=')) {
        if let (Ok(group), Ok(variant)) = (group.trim().parse(), variant.trim().parse()) {
            item.selected_group_variants.push((group, variant));
        }
        return true;
    }
    if let Some(v) = line
        .strip_prefix("Selected Variant:")
        .or_else(|| line.strip_prefix("Selected Alt Variant:"))
        .or_else(|| line.strip_prefix("Selected Alt Variant Two:"))
        .or_else(|| line.strip_prefix("Selected Alt Variant Three:"))
        .or_else(|| line.strip_prefix("Selected Alt Variant Four:"))
    {
        if let Ok(n) = v.trim().parse::<u32>() {
            item.selected_variants.push(n);
        }
        return true;
    }
    if let Some(v) = line.strip_prefix("ArmourBasePercentile:") {
        item.armour_percentile = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("EvasionBasePercentile:") {
        item.evasion_percentile = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("EnergyShieldBasePercentile:") {
        item.es_percentile = parse_first_number(v);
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
    if let Some(v) = line
        .strip_prefix("Runic Ward:")
        .or_else(|| line.strip_prefix("Ward:"))
    {
        item.ward = parse_first_number(v);
        return true;
    }
    if let Some(v) = line.strip_prefix("Spirit:") {
        item.spirit = parse_first_number(v);
        return true;
    }
    if let Some(v) = line
        .strip_prefix("Chance to Block:")
        .or_else(|| line.strip_prefix("Block Chance:"))
    {
        item.block = parse_first_number(v);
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
    is_known_header_line(line)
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
    let mut variants = Vec::new();
    let mut variant_groups = Vec::new();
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
        } else if let Some(var_list) = brace.strip_prefix("variant:") {
            variants.extend(var_list.split(',').filter_map(|v| v.trim().parse::<u32>().ok()));
        } else if let Some(groups) = brace.strip_prefix("group:") {
            variant_groups.extend(groups.split(',').filter_map(|v| v.trim().parse::<u32>().ok()));
        } else if let Some(r) = brace.strip_prefix("range:") {
            if let Ok(parsed) = r.trim().parse::<f64>() {
                range = parsed.clamp(0.0, 1.0);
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
        variants,
        variant_groups,
        range,
        bonded,
    }
}

pub fn resolve_mod_ranges(text: &str, range: f64) -> String {
    resolve_ranges(text, range, |value, has_decimal| {
        if has_decimal {
            format!("{value:.2}").trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            (value.round() as i64).to_string()
        }
    })
}

fn resolve_ranges(text: &str, range: f64, shown: impl Fn(f64, bool) -> String) -> String {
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
                out.push_str(&shown(interp, lo_s.contains('.') || hi_s.contains('.')));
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

impl ItemModLine {
    pub fn unrounded_roll(&self) -> Option<String> {
        let mut body = self.raw.trim();
        while let Some((_, rest)) = body.strip_prefix('{').and_then(|tag| tag.split_once('}')) {
            body = rest;
        }
        let body = body.strip_prefix("Bonded:").unwrap_or(body).trim();
        let rolled = resolve_ranges(body, self.range, |value, _| value.to_string());
        (rolled != body).then_some(rolled)
    }
}

impl Item {
    pub fn all_mod_lines(&self) -> impl Iterator<Item = &ItemModLine> {
        self.implicits.iter().chain(self.explicits.iter())
    }
}

fn continues_previous_line(line: &str) -> bool {
    let own_line = line.starts_with("nearby Enemies ")
        || line.starts_with("nearby Enemy Monsters ")
        || line.starts_with("nearby Allies ")
        || (line.contains('_') && !line.contains(' '));
    line.starts_with(|c: char| c.is_ascii_lowercase()) && !own_line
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
ArmourBasePercentile: 0.75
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
        assert_eq!(item.armour_percentile, Some(0.75));
        assert_eq!(item.catalyst.as_deref(), Some("Necrotic"));
        assert_eq!(item.implicits.len(), 1);
        assert_eq!(item.implicits[0].text, "+10% to Chaos Resistance");
        assert_eq!(item.explicits.len(), 2);
        assert_eq!(item.explicits[0].text, "40% increased Lightning Damage");
    }

    #[test]
    fn filters_unselected_item_variants_and_handles_unknown_headers() {
        let raw = "\
Rarity: UNIQUE
Test Unique
Leather Belt
Allow Duplicate Variants: true
League: Settlers
Selected Variant: 2
Implicits: 0
{variant:1}+50 to maximum Life
{variant:2}+90 to maximum Life
+20 to Strength";
        let item = parse_item_text(1, raw, FxHashMap::default());
        assert_eq!(item.explicits.len(), 2);
        assert_eq!(item.explicits[0].text, "+90 to maximum Life");
        assert_eq!(item.explicits[1].text, "+20 to Strength");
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
        assert_eq!(item.explicits[0].text, "+23 to Dexterity");
    }
}
