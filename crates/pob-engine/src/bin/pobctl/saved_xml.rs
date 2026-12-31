use std::collections::BTreeMap;

use pob_engine::Error;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

/// Results PoB calculates again when it opens a build.
const RESULTS: &[&str] = &["PlayerStat", "MinionStat", "FullDPSSkill", "Buffs", "URL"];

/// A value both PoB and the native engine read the same as a missing attribute.
fn says_nothing(key: &str, value: &str) -> bool {
    match key {
        _ if value == "nil" => true,
        "lastSocketGroupId" => true,
        "itemPbURL" | "strNodes" | "dexNodes" | "intNodes" | "masteryEffects" => value.is_empty(),
        "corruptLevel" | "secondaryAscendClassId" => value == "0",
        "count" | "mainActiveSkill" | "mainActiveSkillCalcs" => value == "1",
        "corrupted" | "includeInFullDPS" | "enableGlobal1" | "enableGlobal2" | "useSecondWeaponSet" | "active" => value == "false",
        "set1" | "set2" | "set3" => value == "true",
        _ => false,
    }
}

/// A saved build as one entry per attribute and text, whatever the order of its attributes and set lists.
pub fn entries(xml: &str) -> Result<BTreeMap<String, String>, Error> {
    let failed = |e: &dyn std::fmt::Display| Error::Other(format!("the saved build is damaged: {e}"));
    let mut reader = Reader::from_str(xml);
    let mut out = BTreeMap::new();
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut path: Vec<String> = Vec::new();
    loop {
        let event = reader.read_event().map_err(|e| failed(&e))?;
        match &event {
            Event::Start(e) | Event::Empty(e) => {
                if RESULTS.contains(&e.name().as_ref()) {
                    if matches!(event, Event::Start(_)) {
                        let end = e.to_end().into_owned();
                        reader.read_to_end(end.name()).map_err(|e| failed(&e))?;
                    }
                    continue;
                }
                let parent = path.last().cloned().unwrap_or_default();
                let key = named(e, &parent);
                let count = seen.entry(key.clone()).or_default();
                *count += 1;
                let own = if *count > 1 || in_order(e.name().as_ref()) { format!("{key}#{count}") } else { key };
                if !matches!(e.name().as_ref(), "Sockets" | "Overrides" | "AttributeOverride") {
                    out.insert(own.clone(), String::new());
                }
                for attr in e.attributes().flatten() {
                    let raw = attr.value.as_ref();
                    let text = quick_xml::escape::unescape(raw).map_or_else(|_| raw.to_string(), |text| text.into_owned());
                    if !says_nothing(attr.key.as_ref(), &text) {
                        out.insert(format!("{own}.{}", attr.key.as_ref()), sorted_list(attr.key.as_ref(), &text));
                    }
                }
                if matches!(event, Event::Start(_)) {
                    path.push(own);
                }
            }
            Event::End(_) => {
                path.pop();
            }
            Event::Text(e) => add(&mut out, &path, &e.xml_content(XmlVersion::Explicit1_0)),
            Event::GeneralRef(e) => {
                let text = quick_xml::escape::unescape(&format!("&{};", e.as_ref())).map_or_else(|_| String::new(), |text| text.into_owned());
                add(&mut out, &path, &text);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    for text in out.values_mut() {
        *text = text.lines().map(str::trim).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n");
    }
    out.values_mut().filter(|text| text.contains(BASE_LINE)).for_each(|text| *text = base_lines_sorted(text));
    Ok(out)
}

const BASE_LINE: &str = "{base:";

/// PoB writes the bases of an item in the order of its hash table.
pub fn base_lines_sorted(text: &str) -> String {
    let mut bases: Vec<&str> = text.lines().filter(|line| line.starts_with(BASE_LINE)).collect();
    bases.sort_unstable();
    let mut bases = bases.into_iter();
    text.lines().filter_map(|line| if line.starts_with(BASE_LINE) { bases.next() } else { Some(line) }).collect::<Vec<_>>().join("\n")
}

fn add(out: &mut BTreeMap<String, String>, path: &[String], text: &str) {
    if let Some(own) = path.last().and_then(|path| out.get_mut(path)) {
        own.push_str(text);
    }
}

fn in_order(name: &str) -> bool {
    matches!(name, "Spec" | "Skill" | "Gem" | "CustomModifierBlock")
}

fn named(e: &BytesStart, parent: &str) -> String {
    let name = e.name().as_ref().to_string();
    let by = match name.as_str() {
        _ if in_order(&name) => None,
        "RuneSlot" => Some("slotName"),
        "Slot" | "Input" | "Placeholder" | "SocketIdURL" | "ImportedBuffs" => Some("name"),
        "Socket" | "Override" | "VariantOverride" | "Note" => Some("nodeId"),
        "StatSetIndex" => Some("grantedEffect"),
        _ => Some("id"),
    };
    let own = by.and_then(|by| e.attributes().flatten().find(|attr| attr.key.as_ref() == by));
    format!("{parent}/{name}{}", own.map(|attr| format!("[{}]", attr.value.as_ref())).unwrap_or_default())
}

fn sorted_list(key: &str, text: &str) -> String {
    let split = match key {
        "nodes" | "strNodes" | "dexNodes" | "intNodes" => ",",
        "masteryEffects" => "},",
        _ => return text.to_string(),
    };
    let mut parts: Vec<&str> = text.split(split).map(|part| part.trim_end_matches('}')).filter(|part| !part.is_empty()).collect();
    parts.sort_unstable();
    parts.join(" ")
}

pub fn differences(what: &str, a: &str, b: &str) -> Result<Vec<String>, Error> {
    Ok(entry_differences(what, &entries(a)?, &entries(b)?))
}

pub fn entry_differences(what: &str, a: &BTreeMap<String, String>, b: &BTreeMap<String, String>) -> Vec<String> {
    let short = |text: Option<&String>| text.map_or("-".to_string(), |text| format!("{:?}", text.chars().take(300).collect::<String>()));
    let differing = a.keys().chain(b.keys().filter(|key| !a.contains_key(*key))).filter(|key| a.get(*key) != b.get(*key));
    differing
        .map(|key| {
            let (x, y) = (a.get(key), b.get(key));
            match (x, y) {
                (Some(x), Some(y)) if x.contains('\n') || y.contains('\n') || x.contains(' ') => {
                    let split = |text: &str| -> Vec<String> { text.split(if text.contains('\n') { '\n' } else { ' ' }).map(str::to_string).collect() };
                    let (x, y) = (split(x), split(y));
                    let only = |x: &[String], y: &[String]| x.iter().filter(|line| !y.contains(line)).take(8).cloned().collect::<Vec<_>>();
                    format!("{what} {key}: {:?} / {:?}", only(&x, &y), only(&y, &x))
                }
                _ => format!("{what} {key}: {} / {}", short(x), short(y)),
            }
        })
        .collect()
}
