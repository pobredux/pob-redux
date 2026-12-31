use std::collections::BTreeSet;
use std::sync::Arc;

use crate::data::{Base, ItemData};
use crate::item::Item;
use crate::pattern::{capture, find, gmatch, gsub, is_match};
use crate::val::Val;

const TAG_ORDER: [&str; 4] = ["fractured", "crafted", "desecrated", "mutated"];
const END_LINES: [&str; 5] = ["Corrupted", "Mirrored", "Unidentified", "Sanctified", "Unmodifiable"];

fn template(line: &str) -> String {
    let line = gsub(line, "{[^}]*}", "");
    let line = gsub(&line, "%b()", "0");
    gsub(&line, "[%+%-]?%d+%.?%d*", "#").into_owned()
}

#[derive(Default)]
pub struct Templates {
    rune: BTreeSet<String>,
    enchant: BTreeSet<String>,
    uniques: BTreeSet<String>,
}

impl Templates {
    pub fn new(data: &ItemData) -> Self {
        let rune = data.runes.values().flat_map(|slots| slots.values()).flat_map(|r| &r.lines).map(|l| template(l)).collect();
        let enchant = data.pool("Corruption").into_iter().flat_map(|p| p.values()).flat_map(|a| &a.lines).map(|l| template(l)).collect();
        let title = |raw: &Val| raw.as_str().and_then(|r| r.split(['\r', '\n']).next()).map(|l| l.trim().to_string());
        let uniques = data.rest.get("uniques").entries().flat_map(|(_, list)| list.items()).filter_map(title).collect();
        Templates { rune, enchant, uniques }
    }
}

fn paren_tags(inner: &str, tags: &mut BTreeSet<&'static str>) -> bool {
    for part in inner.split(',').filter(|p| !p.is_empty()).map(str::trim) {
        if let Some(tag) = ["Fractured", "Crafted", "Desecrated", "Mutated"].iter().position(|t| *t == part) {
            tags.insert(TAG_ORDER[tag]);
        } else if !(is_match(part, "^≥%d+$") || part == "Vestigial" || part == "Rare-only") {
            return false;
        }
    }
    true
}

struct Split<'a> {
    text: &'a str,
    tiered: bool,
    tags: BTreeSet<&'static str>,
    noted: bool,
}

fn split_line(line: &str) -> Split<'_> {
    let cut = match line.find('[') {
        Some(at) => Some(find(&line[..at], "[PS]%d+ $").map_or(at, |m| m.start)),
        None => find(line, "%(([^()]*)%)$")
            .filter(|m| paren_tags(m.cap(0), &mut BTreeSet::new()))
            .map(|m| find(line, "[%w%%%)][PS]%d+").map_or(m.start, |t| t.start + 1)),
    };
    let Some(cut) = cut else {
        return Split { text: line, tiered: false, tags: BTreeSet::new(), noted: false };
    };
    let note = &line[cut..];
    let mut tags = BTreeSet::new();
    for inner in gmatch(note, "%(([^()]*)%)") {
        paren_tags(inner.cap(0), &mut tags);
    }
    Split { text: line[..cut].trim_ascii_end(), tiered: is_match(note, "^[PS]%d"), tags, noted: true }
}

fn poe1_requirements(lines: &[&str]) -> Vec<String> {
    let mut out = vec!["Requirements:".to_string()];
    for line in lines {
        let line = gsub(line, "^Requires:? ", "");
        for part in line.split(',').filter(|p| !p.is_empty()).map(str::trim) {
            out.push(match (capture(part, "^Level (%d+)$"), find(part, "^(%d+) (%a+)$")) {
                (Some(level), _) => format!("Level: {level}"),
                (None, Some(m)) => format!("{}: {}", m.cap(1), m.cap(0)),
                _ => part.to_string(),
            });
        }
    }
    out
}

fn game_text(data: &ItemData, raw: &str, socket_count: Option<usize>) -> Option<(String, Option<usize>)> {
    if raw.contains("Rarity:") || raw.contains("--------") || !is_match(raw, "\nItem Level: %d") {
        return None;
    }
    let lines: Vec<&str> = raw.split(['\r', '\n']).map(str::trim_ascii).filter(|l| !l.is_empty()).collect();
    let named = |name: Option<&&str>| name.and_then(|n| data.base_named(n)).cloned();
    let mut name_lines = 2;
    let mut base: Option<Arc<Base>> = named(lines.get(1)).filter(|b| b.raw.get("name").as_str() != Some(b.kind.as_str()));
    if base.is_none() {
        name_lines = 1;
        base = named(lines.first());
    }
    let magic = base.is_none();
    let base = base.or_else(|| data.base_within(lines.first()?).and_then(|(name, _)| data.base_named(name)).cloned())?;
    let mut first = name_lines;
    if lines.get(first).is_some_and(|l| *l == base.kind || !l.bytes().any(|b| b == b':' || b.is_ascii_digit())) {
        first += 1;
    }
    let body = lines.get(first..)?;
    let head = body.iter().take_while(|l| !l.contains('[') && !l.contains('≥'));
    let last = first + head.enumerate().filter(|(_, l)| is_match(l, "^Item Level: %d+$") || is_match(l, "^Requires:? ")).last()?.0;
    let (mut props, mut needs, mut levels) = (Vec::new(), Vec::new(), Vec::new());
    for line in &lines[first..=last] {
        let list = if line.starts_with("Item Level: ") {
            &mut levels
        } else if line.starts_with("Requires") {
            &mut needs
        } else {
            &mut props
        };
        list.push(*line);
    }
    let mut finish = lines.len();
    let mut ends = Vec::new();
    while finish > last + 1 {
        let line = lines[finish - 1];
        let ending = END_LINES.contains(&line);
        if !ending && !line.starts_with('~') && !line.starts_with("Note:") {
            break;
        }
        if ending {
            ends.insert(0, line.to_string());
        }
        finish -= 1;
    }
    let implicits: Vec<String> = base.implicit_lines().map(template).collect();
    let templates = data.trade_templates();
    let (mut enchant, mut rune, mut granted, mut implicit, mut explicit) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut before, mut in_explicit, mut next, mut tiered, mut annotated, mut rune_count) = (true, false, 0, false, false, 0);
    for line in &lines[last + 1..finish] {
        let split = split_line(line);
        let shape = template(split.text);
        tiered |= split.tiered;
        annotated |= split.noted;
        let text = split.text;
        let skill = capture(text, "^Grants Skill:? (.+)$").filter(|_| !in_explicit);
        if let Some(skill) = skill {
            granted.push(format!("Grants Skill: {skill}"));
        } else if before && text.starts_with("Bonded: ") {
            rune.push(format!("{text} (rune)"));
        } else if !in_explicit && !split.tiered && implicits.get(next) == Some(&shape) {
            before = false;
            next += 1;
            implicit.push(format!("{text} (implicit)"));
        } else if before && !split.noted && templates.rune.contains(&shape) {
            rune_count += 1;
            rune.push(format!("{text} (rune)"));
        } else if before && !split.tiered && templates.enchant.contains(&shape) {
            enchant.push(format!("{text} (enchant)"));
        } else {
            before = false;
            in_explicit = true;
            let tags: String = TAG_ORDER.iter().filter(|t| split.tags.contains(*t)).map(|t| format!(" ({t})")).collect();
            explicit.push(format!("{text}{tags}"));
        }
    }
    let rarity = if magic {
        "Magic"
    } else if name_lines == 1 {
        "Normal"
    } else if templates.uniques.contains(lines[0]) || !tiered && annotated {
        "Unique"
    } else {
        "Rare"
    };
    let limit = || base.raw.get("socketLimit").as_num().map(|n| n as usize);
    let sockets = (rune_count > 0).then(|| socket_count.or_else(limit).unwrap_or(rune_count));
    let own = |list: Vec<&str>| list.into_iter().map(str::to_string).collect::<Vec<_>>();
    let needs = if data.is_poe2() { own(needs) } else { poe1_requirements(&needs) };
    let socket_line = sockets.map(|n| format!("Sockets: {}", vec!["S"; n].join(" "))).into_iter().collect();
    let mut out = vec![format!("Rarity: {rarity}")];
    out.extend(own(lines[..name_lines].to_vec()));
    for list in [own(props), needs, socket_line, own(levels), enchant, rune, granted, implicit, explicit, ends] {
        if !list.is_empty() {
            out.push("--------".into());
            out.extend(list);
        }
    }
    Some((out.join("\n"), sockets))
}

impl Item {
    pub fn from_text(data: &ItemData, raw: &str) -> Self {
        let Some((mut text, sockets)) = game_text(data, raw, None) else {
            return Self::from_raw(data, raw);
        };
        if let Some(sockets) = sockets {
            let placed = Self::from_raw(data, &text).runes.iter().filter(|r| *r != "None").count();
            if placed > 0 && placed < sockets {
                if let Some((again, _)) = game_text(data, raw, Some(placed)) {
                    text = again;
                }
            }
        }
        Self::from_raw(data, &text)
    }
}
