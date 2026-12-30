use redux_core::{Build, Game, Item, ItemModLine, ModLineKind};
use redux_data::ItemBaseIndex;
use redux_mods::ModParser;
use std::borrow::Cow;

struct Magnitude {
    kind: Option<ModLineKind>,
    tags: Vec<String>,
    any_of: &'static [&'static str],
    change: f64,
    doubled: bool,
}

pub(crate) fn with_scaled_items<'a>(
    build: &'a Build,
    parser: &ModParser,
    bases: Option<&ItemBaseIndex>,
) -> Cow<'a, Build> {
    let mut scaled = Cow::Borrowed(build);
    for (id, item) in &build.items {
        let rebuilt = bases.and_then(|bases| crate::socketed_augments::rebuild(item, bases, parser));
        if let Some(rebuilt) = &rebuilt {
            scaled.to_mut().items.insert(*id, rebuilt.clone());
        }
        let item = rebuilt.as_ref().unwrap_or(item);
        let rolled: Vec<(usize, String)> = item
            .all_mod_lines()
            .enumerate()
            .filter_map(|(index, line)| match line.corrupted_roll {
                Some(roll) => Some((index, parser.line_scaler.scale_rolled(&uncorrupted(line), roll, 1.0))),
                None => Some((index, parser.line_scaler.round_roll(&line.unrounded_roll()?)?)),
            })
            .collect();
        let differs = |(index, text): &(usize, String)| {
            item.all_mod_lines().nth(*index).is_some_and(|line| line.text != *text)
        };
        let rounded = rolled.iter().any(differs).then(|| {
            set_lines(scaled.to_mut().items.get_mut(id), rolled);
            scaled.items[id].clone()
        });
        let item = rounded.as_ref().unwrap_or(item);
        let lines = scaled_lines(build.game, item, parser);
        if !lines.is_empty() {
            set_lines(scaled.to_mut().items.get_mut(id), lines);
        }
    }
    scaled
}

fn uncorrupted(line: &ItemModLine) -> String {
    line.unrounded_roll().unwrap_or_else(|| line.plain().to_string())
}

fn set_lines(item: Option<&mut Item>, lines: Vec<(usize, String)>) {
    let Some(item) = item else {
        return;
    };
    let implicits = item.implicits.len();
    for (index, text) in lines {
        let line = match index.checked_sub(implicits) {
            Some(explicit) => &mut item.explicits[explicit],
            None => &mut item.implicits[index],
        };
        line.text = text;
    }
}

fn scaled_lines(game: Game, item: &Item, parser: &ModParser) -> Vec<(usize, String)> {
    let shows_rolls = item.all_mod_lines().any(|line| line.raw.contains("{range:") || has_roll_range(&line.raw));
    let magnitudes: Vec<Magnitude> = match item.crafted || shows_rolls {
        true => item.all_mod_lines().filter_map(|line| magnitude(&line.text)).collect(),
        false => Vec::new(),
    };
    if magnitudes.is_empty() && item.catalyst.is_none() {
        return Vec::new();
    }
    item.all_mod_lines()
        .enumerate()
        .filter_map(|(index, line)| {
            if line.text.ends_with(" Unscalable Value") {
                return None;
            }
            let section = match line.kind {
                ModLineKind::Rune => ModLineKind::Rune,
                _ if index >= item.implicits.len() => ModLineKind::Explicit,
                ModLineKind::Enchant | ModLineKind::Crafted => ModLineKind::Enchant,
                _ => ModLineKind::Implicit,
            };
            let mut scale = catalyst_scale(item, line);
            for magnitude in magnitudes.iter().filter(|m| m.applies_to(game, section, line)) {
                if magnitude.doubled {
                    scale *= 2.0;
                } else {
                    scale += magnitude.change / 100.0;
                }
            }
            (scale != 1.0).then(|| {
                let scaled = match line.corrupted_roll {
                    Some(roll) => parser.line_scaler.scale_rolled(&uncorrupted(line), roll, scale),
                    None => parser.line_scaler.scale(&line.text, scale),
                };
                (index, scaled)
            })
        })
        .collect()
}

impl Magnitude {
    fn applies_to(&self, game: Game, section: ModLineKind, line: &ItemModLine) -> bool {
        let text = line.text.to_ascii_lowercase();
        let grants_skill = text.starts_with("grants skill:") || text.starts_with("grants level ");
        let special = if game == Game::Poe1 { "unveiled" } else { "desecrated" };
        let has = |tag: &str| {
            line.tags.iter().any(|t| t == tag)
                || ([special, "prefix", "suffix"].contains(&tag) && has_marker(line, tag))
        };
        section != ModLineKind::Rune
            && self.kind.is_none_or(|kind| kind == section)
            && !grants_skill
            && self.tags.iter().all(|tag| has(tag))
            && (self.any_of.is_empty() || self.any_of.iter().any(|tag| has(tag)))
    }
}

fn magnitude(text: &str) -> Option<Magnitude> {
    let lower = text.to_ascii_lowercase();
    if let Some(words) = lower.strip_suffix(" modifier magnitudes are doubled") {
        return Some(Magnitude { doubled: true, ..magnitude_of(words, 100.0) });
    }
    let (percent, rest) = lower.split_once("% ")?;
    let percent: f64 = percent.parse().ok()?;
    let (direction, rest) = rest.split_once(' ')?;
    let change = match direction {
        "increased" => percent,
        "reduced" => -percent,
        _ => return None,
    };
    match rest {
        "effect of prefixes" => Some(magnitude_of("prefix", change)),
        "effect of suffixes" => Some(magnitude_of("suffix", change)),
        _ => Some(magnitude_of(rest.strip_suffix("modifier magnitudes")?, change)),
    }
}

fn magnitude_of(words: &str, change: f64) -> Magnitude {
    if words.trim() == "explicit physical and chaos damage" {
        return Magnitude {
            kind: Some(ModLineKind::Explicit),
            tags: vec!["damage".to_string()],
            any_of: &["physical", "chaos"],
            change,
            doubled: false,
        };
    }
    let mut kind = None;
    let mut tags = Vec::new();
    for word in words.split_whitespace() {
        match word {
            "implicit" => kind = Some(ModLineKind::Implicit),
            "explicit" => kind = Some(ModLineKind::Explicit),
            "enchant" | "enchantment" => kind = Some(ModLineKind::Enchant),
            "defence" => tags.push("defences".to_string()),
            _ => tags.push(word.to_string()),
        }
    }
    Magnitude { kind, tags, any_of: &[], change, doubled: false }
}

fn has_roll_range(text: &str) -> bool {
    text.split('(').skip(1).any(|part| {
        part.split_once(')')
            .and_then(|(range, _)| range.get(1..)?.split_once('-').map(|(low, high)| (format!("{}{low}", &range[..1]), high)))
            .is_some_and(|(low, high)| low.parse::<f64>().is_ok() && high.parse::<f64>().is_ok())
    })
}

fn has_marker(line: &ItemModLine, marker: &str) -> bool {
    line.raw.contains(&format!("{{{marker}}}"))
}

fn catalyst_scale(item: &Item, line: &ItemModLine) -> f64 {
    if line.tags.is_empty() {
        return 1.0;
    }
    let boosted: &[&str] = match item.catalyst.as_deref().unwrap_or_default() {
        "Abrasive" | "Reaver" => &["attack"],
        "Accelerating" | "Skittering" => &["speed"],
        "Dextral" => &["suffix"],
        "Fertile" => &["life", "mana", "resource"],
        "Imbued" | "Sibilant" => &["caster"],
        "Intrinsic" => &["jewellery_attribute", "attribute"],
        "Noxious" => &["physical_damage", "chaos_damage"],
        "Prismatic" => &["jewellery_resistance", "resistance"],
        "Sinistral" => &["prefix"],
        "Tempering" => &["jewellery_defense", "defences", "armour", "evasion", "energyshield"],
        "Turbulent" => &["jewellery_elemental", "elemental_damage"],
        "Unstable" => &["critical"],
        "Flesh" => &["life"],
        "Neural" => &["mana"],
        "Carapace" => &["defences", "armour", "evasion", "energy_shield"],
        "Uul-Netol's" => &["physical"],
        "Xoph's" => &["fire"],
        "Tul's" => &["cold"],
        "Esh's" => &["lightning"],
        "Chayula's" => &["chaos"],
        "Adaptive" => &["attribute"],
        "Necrotic" => &["minion"],
        _ => return 1.0,
    };
    let affix = ["prefix", "suffix"].into_iter().filter(|kind| has_marker(line, kind));
    if line.tags.iter().map(String::as_str).chain(affix).any(|tag| boosted.contains(&tag)) {
        f64::from(100 + item.catalyst_quality) / 100.0
    } else {
        1.0
    }
}

#[cfg(test)]
mod tests {
    use super::magnitude;
    use redux_core::ModLineKind;

    #[test]
    fn reads_magnitude_lines() {
        let m = magnitude("25% increased Explicit Defence Modifier magnitudes").unwrap();
        assert_eq!((m.kind, m.tags, m.change), (Some(ModLineKind::Explicit), vec!["defences".to_string()], 25.0));
        let m = magnitude("20% reduced Suffix Modifier magnitudes").unwrap();
        assert_eq!((m.kind, m.tags, m.change), (None, vec!["suffix".to_string()], -20.0));
        assert!(magnitude("Implicit Modifier magnitudes are doubled").unwrap().doubled);
        assert!(magnitude("20% increased Fire Damage").is_none());
    }
}
