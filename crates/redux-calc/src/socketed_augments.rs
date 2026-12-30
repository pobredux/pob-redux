use redux_core::{Item, ItemModLine, ModLineKind};
use redux_data::{AugmentKind, ItemBaseIndex};
use redux_mods::ModParser;

const ARMOUR_CLASSES: [&str; 9] = [
    "body armour",
    "helmet",
    "gloves",
    "boots",
    "tower shield",
    "crest shield",
    "targe",
    "buckler",
    "focus",
];

#[derive(Default)]
struct AugmentEffect {
    any: f64,
    rune: f64,
    soul_core: f64,
}

pub(crate) const IDOL_UNLOCK: &str = "idols socketed in this item gain the benefits of their bonded";
pub(crate) const OPEN_TO_IDOL_UNLOCK: &str = "open_to_idol_unlock";

struct AugmentLine {
    order: u32,
    kind: AugmentKind,
    text: String,
    bonded: Option<Bonded>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Bonded {
    Locked,
    OpenToIdolUnlock,
}

// PoB ignores the saved augment lines of an item whose augments it knows and builds them from its data.
pub(crate) fn rebuild(item: &Item, bases: &ItemBaseIndex, parser: &ModParser) -> Option<Item> {
    let saved = item.all_mod_lines().any(|l| l.kind == ModLineKind::Rune);
    if bases.runes.is_empty() || (!saved && item.runes.is_empty()) {
        return None;
    }
    let effect = AugmentEffect::of(item);
    let mut rebuilt = item.clone();
    if item.runes.is_empty() {
        let total = effect.any + effect.rune + effect.soul_core;
        let extra: Vec<ItemModLine> = item
            .all_mod_lines()
            .filter(|l| l.kind == ModLineKind::Rune)
            .filter_map(|l| scaled(parser, &l.text, l.bonded.then_some(Bonded::Locked), total))
            .collect();
        rebuilt.implicits.extend(extra);
        return (total != 0.0).then_some(rebuilt);
    }
    if item.runes.iter().any(|r| r != "None" && bases.runes.get(r).is_none()) {
        return None;
    }
    let lines = augment_lines(item, bases)?;
    rebuilt.implicits.retain(|l| l.kind != ModLineKind::Rune);
    rebuilt.explicits.retain(|l| l.kind != ModLineKind::Rune);
    for line in &lines {
        let scale = effect.any
            + match line.kind {
                AugmentKind::Rune => effect.rune,
                AugmentKind::SoulCore => effect.soul_core,
                AugmentKind::Idol | AugmentKind::Other => 0.0,
            };
        rebuilt.implicits.push(rune_line(line.text.clone(), line.bonded));
        rebuilt.implicits.extend(scaled(parser, &line.text, line.bonded, scale));
    }
    Some(rebuilt)
}

impl AugmentEffect {
    fn of(item: &Item) -> Self {
        let mut effect = Self::default();
        for line in item.all_mod_lines() {
            let lower = line.text.to_ascii_lowercase();
            let Some((percent, target)) = lower.split_once("% increased effect of socketed ") else {
                continue;
            };
            let Ok(percent) = percent.parse::<f64>() else {
                continue;
            };
            match target {
                "augment items" => effect.any += percent / 100.0,
                "runes" => effect.rune += percent / 100.0,
                "soul cores" => effect.soul_core += percent / 100.0,
                _ => {}
            }
        }
        effect
    }
}

fn augment_lines(item: &Item, bases: &ItemBaseIndex) -> Option<Vec<AugmentLine>> {
    let base = bases.for_item(item)?;
    let class = base.item_class.to_ascii_lowercase();
    let is_shield = base.tags.iter().any(|t| t == "shield");
    let mut broad = match class.as_str() {
        "wand" | "staff" | "sceptre" => Some("caster"),
        _ if base.attack_rate.is_some() => Some("weapon"),
        _ if ARMOUR_CLASSES.contains(&class.as_str()) => Some("armour"),
        _ => None,
    };
    let mut specific = class;
    let mut soul_core_slots: Vec<String> = Vec::new();
    for line in item.all_mod_lines() {
        let lower = line.text.to_ascii_lowercase();
        let named = |prefix: &str| {
            let rest = lower.strip_prefix(prefix)?;
            let name = rest.strip_prefix("a ").unwrap_or(rest);
            Some(if name == "shield" { "tower shield" } else { name }.to_string())
        };
        if let Some(slot) = named("this item gains bonuses from socketed items as though it was ") {
            broad = Some("armour");
            specific = slot;
        } else if let Some(slot) = named("this item gains bonuses from socketed soul cores as though it was also ") {
            if !(slot == "tower shield" && is_shield) {
                soul_core_slots.push(slot);
            }
        }
    }
    let sockets = item.sockets.chars().filter(char::is_ascii_alphabetic).count();
    let mut lines: Vec<AugmentLine> = Vec::new();
    for mods in item.runes.iter().take(sockets).filter_map(|name| bases.runes.get(name)) {
        let own = mods.iter().filter(|m| Some(m.slot.as_str()) == broad || m.slot == specific);
        let borrowed = mods.iter().filter(|m| {
            m.kind == AugmentKind::SoulCore
                && soul_core_slots.contains(&m.slot)
                && Some(m.slot.as_str()) != broad
                && m.slot != specific
        });
        for m in own.chain(borrowed) {
            let unlocks_other_idols = m.lines.iter().any(|(_, text)| text.to_ascii_lowercase().contains(IDOL_UNLOCK));
            let state = match m.kind {
                AugmentKind::Idol if !unlocks_other_idols => Bonded::OpenToIdolUnlock,
                _ => Bonded::Locked,
            };
            for (bonded, (order, text)) in
                m.lines.iter().map(|l| (None, l)).chain(m.bonded.iter().map(|l| (Some(state), l)))
            {
                match lines.iter_mut().find(|l| l.order == *order && l.kind == m.kind && l.bonded == bonded) {
                    Some(line) => line.text = add_numbers(&line.text, text),
                    None => lines.push(AugmentLine { order: *order, kind: m.kind, text: text.clone(), bonded }),
                }
            }
        }
    }
    Some(lines)
}

fn add_numbers(text: &str, other: &str) -> String {
    let is_number = |c: char| c.is_ascii_digit() || c == '.';
    let mut added = other
        .split(|c: char| !is_number(c))
        .filter_map(|n| n.trim_end_matches('.').parse::<f64>().ok());
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find(|c: char| c.is_ascii_digit()) {
        out.push_str(&rest[..start]);
        let number = &rest[start..];
        let end = number.find(|c| !is_number(c)).unwrap_or(number.len());
        let digits = number[..end].trim_end_matches('.');
        let value: f64 = digits.parse().unwrap_or(0.0);
        out.push_str(&(((value + added.next().unwrap_or(0.0)) * 1000.0).round() / 1000.0).to_string());
        rest = &number[digits.len()..];
    }
    out.push_str(rest);
    out
}

fn scaled(parser: &ModParser, text: &str, bonded: Option<Bonded>, scale: f64) -> Option<ItemModLine> {
    if scale == 0.0 || !text.contains(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let line = parser.line_scaler.scale(text, scale);
    let scales = line != text || scale == 1.0 || parser.line_scaler.scale(text, 0.0) != text;
    scales.then(|| rune_line(line, bonded))
}

fn rune_line(text: String, bonded: Option<Bonded>) -> ItemModLine {
    ItemModLine {
        raw: text.clone(),
        text,
        kind: ModLineKind::Rune,
        tags: if bonded == Some(Bonded::OpenToIdolUnlock) { vec![OPEN_TO_IDOL_UNLOCK.to_string()] } else { Vec::new() },
        variants: Vec::new(),
        variant_groups: Vec::new(),
        versions: Vec::new(),
        base_variants: Vec::new(),
        corrupted_roll: None,
        range: 0.5,
        bonded: bonded.is_some(),
    }
}

#[cfg(test)]
mod tests {
    use super::add_numbers;

    #[test]
    fn stacks_equal_augment_lines() {
        assert_eq!(add_numbers("+1.5% to Critical Hit Chance", "+0.25% to Critical Hit Chance"), "+1.75% to Critical Hit Chance");
        assert_eq!(add_numbers("Adds 5 to 9 Fire Damage", "Adds 1 to 2 Fire Damage"), "Adds 6 to 11 Fire Damage");
    }
}
