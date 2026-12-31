use redux_calc::Refit;
use redux_core::{Game, Gem, Result, SocketGroup};
use redux_data::{GemInfo, SkillDatabase};
use serde_json::{json, Value};

use super::skills::{flag, natural_max};
use super::{failed, number, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("copy_socket_group", |s, p| {
        let index = s.group_place(&p["index"], &Value::Null)?;
        Ok(json!({ "text": s.group_text(&s.skill_set()?.groups[index]) }))
    }),
    ("paste_socket_group", paste_group),
    ("optimise_sockets", optimise_sockets),
    ("set_gem_levels", set_gem_levels),
    ("set_skills_options", set_skills_options),
];

const GEM_TIER_LEVELS: [u32; 20] = [1, 3, 6, 10, 14, 18, 22, 26, 31, 36, 41, 46, 52, 58, 64, 66, 72, 78, 84, 90];

/// One line of a copied group: a name, level/quality, a state and a count.
fn read_gem(line: &str) -> Option<Gem> {
    let digits = line.find(|c: char| c.is_ascii_digit())?;
    let (name, rest) = line.split_at(digits);
    let named = name.ends_with(' ') && name.trim().chars().all(|c| c.is_ascii_alphabetic() || matches!(c, ' ' | '\'' | ':' | '-'));
    let (level, rest) = rest.split_once('/')?;
    let end = rest.find(|c: char| !c.is_ascii_digit())?;
    let (quality, rest) = rest.split_at(end);
    let (state, rest) = rest.trim_start().split_at(rest.trim_start().find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(0));
    let mut parts = rest.split_whitespace();
    let count = parts.next()?.parse::<f64>().ok()?;
    let corrupt = parts.next().and_then(|own| own.strip_prefix('C'));
    (named && !name.trim().is_empty()).then_some(())?;
    Some(Gem {
        name_spec: name.trim().into(),
        level: level.parse().ok()?,
        quality: quality.parse().ok()?,
        enabled: state != "DISABLED",
        count: count as u32,
        corrupted: corrupt.is_some(),
        corrupt_level: corrupt.and_then(|own| own.parse().ok()).unwrap_or(0),
        enable_global: [true; 2],
        ..Default::default()
    })
}

fn after<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|line| Some(line.split_once(key)?.1.trim_end())).filter(|own| !own.is_empty())
}

#[derive(Clone, Copy)]
enum Part {
    Letter(char),
    AnyCase(char),
    /// Lowercase letters: at least so many.
    Lower(usize),
    Anything,
}

fn matches(parts: &[Part], name: &[char], whole: bool) -> bool {
    let Some((part, left)) = parts.split_first() else { return !whole || name.is_empty() };
    match part {
        Part::Letter(own) => name.first() == Some(own) && matches(left, &name[1..], whole),
        Part::AnyCase(own) => name.first().is_some_and(|c| c.eq_ignore_ascii_case(own)) && matches(left, &name[1..], whole),
        Part::Lower(least) => {
            let most = name.iter().take_while(|c| c.is_ascii_lowercase()).count();
            (*least..=most).any(|taken| matches(left, &name[taken..], whole))
        }
        Part::Anything => (0..=name.len()).any(|taken| matches(left, &name[taken..], whole)),
    }
}

/// Ever broader ways to read a short gem name: "CtF", "CldFr", "CtoF" and "ctof" all stand for Cold to Fire.
fn readings(name: &str) -> [(Vec<Part>, bool); 5] {
    let tight = || name.chars().filter(|c| *c != ' ');
    let exact = std::iter::once(Part::Letter(' ')).chain(name.chars().map(Part::AnyCase)).collect();
    let initials = |c: char| if c.is_ascii_alphabetic() { vec![Part::Letter(' '), Part::Letter(c), Part::Lower(1)] } else { vec![Part::Letter(c)] };
    let shortened = |c: char| if c.is_ascii_lowercase() { vec![Part::Lower(0), Part::Letter(c)] } else { vec![Part::Letter(c)] };
    let within = |c: char| if c.is_ascii_alphabetic() { vec![Part::Anything, Part::Letter(c)] } else { vec![Part::Letter(c)] };
    let any_case = |c: char| if c.is_ascii_alphabetic() { vec![Part::Anything, Part::AnyCase(c)] } else { vec![Part::Letter(c)] };
    [
        (exact, true),
        (name.chars().flat_map(initials).collect(), true),
        (std::iter::once(Part::Letter(' ')).chain(tight().flat_map(shortened)).chain([Part::Lower(1)]).collect(), true),
        (tight().flat_map(within).collect(), false),
        (tight().flat_map(any_case).collect(), false),
    ]
}

/// How many sockets an item of this class can have in PoE1.
fn socket_limit(class: &str) -> Option<usize> {
    match class {
        "Body Armour" | "Bow" | "Staff" => Some(6),
        "Helmet" | "Gloves" | "Boots" | "Fishing Rod" => Some(4),
        "Claw" | "Dagger" | "Sceptre" | "Shield" | "Wand" => Some(3),
        _ if class.starts_with("Two Handed") => Some(6),
        _ if class.starts_with("One Handed") => Some(3),
        _ => None,
    }
}

pub(crate) fn named_gem<'a>(skills: &'a SkillDatabase, game: Game, name: &str, mercenary: bool) -> Result<&'a GemInfo> {
    if let Some(own) = skills.gems_by_id.get(&format!("Mercenary/{name}")).filter(|_| mercenary) {
        return Ok(own);
    }
    let poe2 = game == Game::Poe2;
    let offered = |info: &&'a GemInfo| {
        let effect = skills.effects.get(&info.granted_effect_id);
        effect.is_none_or(|effect| effect.mercenary == mercenary && !(poe2 && (effect.from_item || effect.from_tree)))
    };
    let offered: Vec<(&'a GemInfo, Vec<char>)> = skills.gems_by_id.values().filter(offered).map(|info| (info, format!(" {}", info.name).chars().collect())).collect();
    for (parts, whole) in readings(name) {
        let mut found: Vec<&'a GemInfo> = offered.iter().filter(|(_, own)| matches(&parts, own, whole)).map(|(info, _)| *info).collect();
        found.sort_unstable_by_key(|info| (&info.name, &info.id));
        match found[..] {
            [] => {}
            [own] => return Ok(own),
            [a, b, ..] => return Err(failed(format!("Ambiguous gem name '{name}': matches '{}', '{}'", a.name, b.name))),
        }
    }
    Err(failed(format!("Unrecognised gem name '{name}'")))
}

impl Session {
    /// The gem a typed name stands for.
    pub(super) fn named_gem(&self, name: &str, mercenary: bool) -> Result<&GemInfo> {
        named_gem(self.engine.skills(), self.game(), name, mercenary)
    }

    fn weapon_set_label(&self, group: &SocketGroup) -> String {
        let count = self.weapon_set_count() as usize;
        if group.excluded_weapon_sets == [false; 3] {
            return if count == 3 { "All" } else { "Both" }.into();
        }
        let open = |limit: usize| (0..limit).filter(|&set| !group.excluded_weapon_sets[set]).map(|set| (set + 1).to_string()).collect::<Vec<_>>();
        let sets = Some(open(count.min(3))).filter(|own| !own.is_empty()).unwrap_or_else(|| open(3));
        format!("{} {}", if sets.len() == 1 { "Set" } else { "Sets" }, sets.join(", "))
    }

    fn group_text(&self, group: &SocketGroup) -> String {
        let poe2 = self.game() == Game::Poe2;
        let mut lines = Vec::new();
        if !group.label.trim().is_empty() {
            lines.push(format!("Label: {}", group.label));
        }
        if poe2 {
            lines.push(format!("Weapon Set: {}", self.weapon_set_label(group)));
        } else {
            lines.extend(group.slot.as_ref().map(|slot| format!("Slot: {slot}")));
            lines.extend(group.mercenary.then(|| "Mercenary: true".to_string()));
        }
        for gem in group.gems.iter().filter(|gem| !gem.imbued) {
            let name = if group.mercenary { &gem.skill_id } else { &gem.name_spec };
            let state = if gem.enabled { "" } else { "DISABLED" };
            let level = if gem.corrupt_level == 0 { String::new() } else { format!("{:+}", gem.corrupt_level) };
            let corrupt = if poe2 && gem.corrupted { format!(" C{level}") } else { String::new() };
            lines.push(format!("{name} {}/{} {state} {}{corrupt}", gem.level, gem.quality, gem.count));
        }
        lines.into_iter().map(|line| line + "\r\n").collect()
    }
}

fn paste_group(session: &mut Session, params: &Value) -> Result<Value> {
    let text = params["text"].as_str().filter(|text| !text.is_empty()).ok_or_else(|| failed("params.text is required"))?;
    let poe2 = session.game() == Game::Poe2;
    let mut group = SocketGroup { label: after(text, "Label: ").unwrap_or_default().into(), enabled: true, main_active_skill: 1, ..Default::default() };
    group.slot = after(text, "Slot: ").map(Into::into);
    group.mercenary = !poe2 && text.contains("Mercenary: true");
    if let Some(sets) = after(text, "Weapon Set: Set").filter(|_| poe2) {
        group.excluded_weapon_sets = ['1', '2', '3'].map(|set| !sets.contains(set));
    }
    let mut minions: (Vec<String>, Vec<String>) = Default::default();
    for line in text.lines() {
        let (skill, line) = match line.strip_prefix("skillId:").and_then(|own| own.split_once(' ')) {
            Some((skill, line)) => (Some(skill), line),
            None => (None, line),
        };
        let Some(mut gem) = read_gem(line) else { continue };
        let of_minion = [("Spectre", "SummonSpectrePlayer", &mut minions.0), ("Companion", "SummonBeastPlayer", &mut minions.1)].into_iter().find(|(kind, ..)| poe2 && gem.name_spec.contains(kind));
        if let Some((_, skill, library)) = of_minion {
            let minion = gem.name_spec.split_once(": ").map(|(_, minion)| minion.to_string());
            let own = session.engine.skills().minions.values().filter(|own| Some(&own.name) == minion.as_ref()).map(|own| &own.id).min().cloned();
            library.extend(own.clone());
            gem.skill_minion = own;
            if let Some(info) = session.engine.skills().gem_for_effect("", skill).cloned() {
                session.become_gem(&mut gem, &info);
            }
            if minion.is_none() {
                gem.name_spec = if skill == "SummonSpectrePlayer" { "Summon Spectre" } else { "Tamed Companion" }.into();
            }
            session.check_level(&mut gem);
            group.gems.push(gem);
            continue;
        }
        let known = skill.filter(|id| session.engine.skills().effects.get(*id).is_some_and(|effect| effect.name == gem.name_spec));
        if let Some(id) = known {
            gem.skill_id = id.into();
        } else if let Ok(info) = session.named_gem(&gem.name_spec, group.mercenary).cloned() {
            session.become_gem(&mut gem, &info);
        }
        session.check_level(&mut gem);
        group.gems.push(gem);
    }
    let Some(first) = group.gems.first_mut() else { return Err(failed("no valid socket group found in the pasted text")) };
    if poe2 && first.skill_id.is_empty() {
        let open = session.build.active_weapon_set();
        let set = std::iter::once(open).chain(1..=3).find(|&set| !group.excluded_weapon_sets[(set.clamp(1, 3) - 1) as usize]).unwrap_or(open);
        let attacks = session.skill_set()?.groups.iter().filter(|own| own.source.as_deref() == Some("Default Attack") && !own.excluded_weapon_sets[(set.clamp(1, 3) - 1) as usize]);
        let same: Vec<&Gem> = attacks.filter_map(|own| own.gems.first()).filter(|gem| gem.name_spec == first.name_spec).collect();
        if let [own] = same[..] {
            first.skill_id.clone_from(&own.skill_id);
        }
    }
    session.skill_edit(|own| {
        own.groups_mut()?.push(group);
        for (library, new) in [(&mut own.build.spectres, minions.0), (&mut own.build.beasts, minions.1)] {
            library.extend(new.into_iter().filter(|id| !library.contains(id)).collect::<Vec<_>>());
        }
        redux_calc::number_groups(&mut own.build);
        own.refit = own.skill_set()?.groups.last().map_or(Refit::InUse, |group| Refit::Group(group.id));
        Ok(())
    })
}

fn optimise_sockets(session: &mut Session, params: &Value) -> Result<Value> {
    if session.game() == Game::Poe2 {
        return Err(failed("PoE2 items have no gem sockets"));
    }
    let index = session.group_place(&params["index"], &params["skill"])?;
    let groups = &session.skill_set()?.groups;
    let slot = groups[index].slot.clone();
    let held = slot.as_deref().map_or(0, |slot| session.held(slot));
    let item = session.build.items.get(&held);
    let limit = item.and_then(|item| socket_limit(&session.engine.bases().for_item(item)?.item_class));
    let (Some(item), Some(limit)) = (item, limit) else { return Err(failed("this group's item cannot have sockets")) };
    let abyssal = item.sockets.matches('A').count();
    let mut free = limit.saturating_sub(abyssal);
    let mut linked: Vec<String> = Vec::new();
    for group in groups.iter().filter(|group| group.slot == slot) {
        let colours = group.gems.iter().filter(|gem| !gem.imbued).filter_map(|gem| session.effect_of(gem)).take(free);
        let colours: Vec<&str> = colours.map(|effect| ["R", "G", "B"].get(usize::from(effect.color).wrapping_sub(1)).copied().unwrap_or("W")).collect();
        free -= colours.len();
        if !colours.is_empty() {
            linked.push(colours.join("-"));
        }
    }
    linked.extend(std::iter::repeat_n("A".to_string(), abyssal));
    let sockets = linked.join(" ");
    let mut lines: Vec<String> = item.raw.lines().map(str::to_string).collect();
    let is_sockets = |line: &String| line.trim_start().starts_with("Sockets:");
    let place = lines.iter().position(is_sockets).or_else(|| lines.iter().position(|line| line.trim_start().starts_with("LevelReq:")));
    lines.retain(|line| !is_sockets(line));
    if !sockets.is_empty() {
        let place = place.or_else(|| lines.iter().position(|line| line.trim_start().starts_with("Implicits:"))).unwrap_or(lines.len()).min(lines.len());
        lines.insert(place, format!("Sockets: {sockets}"));
    }
    session.skill_edit(|own| {
        if let Some(item) = own.build.items.get_mut(&held) {
            item.raw = lines.join("\n");
            item.sockets = sockets;
        }
        Ok(())
    })
}

/// Sets gems to levels the character can use. PoE1 only lowers them.
fn set_gem_levels(session: &mut Session, params: &Value) -> Result<Value> {
    let level = number(&params["level"]).map_or(session.build.level, |own| own.max(0.0) as u32);
    let poe2 = session.game() == Game::Poe2;
    let cap = GEM_TIER_LEVELS.iter().filter(|&&needed| needed <= level).count().max(1) as u32;
    let raise = flag(&params["raise"]) == Some(true);
    let mut changed = Vec::new();
    let mut groups = session.skill_set()?.groups.clone();
    for (at, group) in groups.iter_mut().enumerate() {
        let generated = group.source.is_some();
        for (_, gem) in group.gems.iter_mut().enumerate().filter(|(index, gem)| !gem.imbued && !gem.gem_id.is_empty() && !(generated && *index == 0)) {
            let Some((info, effect)) = session.info_of(gem).zip(session.effect_of(gem)).filter(|(_, effect)| !poe2 || !effect.support) else { continue };
            let fits = |own: &u32| effect.levels.get(own).is_none_or(|row| row.level_requirement <= level);
            let want = if poe2 {
                let most = cap.min(natural_max(info, Some(effect)));
                if raise { most } else { gem.level.min(most) }
            } else if fits(&gem.level) {
                gem.level
            } else {
                (1..=gem.level).rev().find(|own| effect.levels.contains_key(own) && fits(own)).unwrap_or(1)
            };
            if want != gem.level {
                let name = match info.name.as_str() {
                    "Spectre: {0}" => "Summon Spectre",
                    "Companion: {0}" => "Tamed Companion",
                    own => own,
                };
                changed.push(json!({ "group": at + 1, "gem": name, "from": gem.level, "to": want }));
                gem.level = want;
            }
        }
    }
    session.edit(|own| {
        *own.groups_mut()? = groups;
        Ok(())
    })?;
    Ok(json!({ "level": level, "gemLevelCap": poe2.then_some(cap), "changed": changed }))
}

fn set_skills_options(session: &mut Session, params: &Value) -> Result<Value> {
    let mut wanted: Vec<(&str, String)> = Vec::new();
    for name in ["defaultGemLevel", "sortGemsByDPSField", "showSupportGemTypes"] {
        wanted.extend(params[name].as_str().map(|own| (name, own.to_string())));
    }
    if !params["defaultGemQuality"].is_null() {
        wanted.push(("defaultGemQuality", number(&params["defaultGemQuality"]).unwrap_or(0.0).clamp(0.0, 23.0).to_string()));
    }
    for name in ["sortGemsByDPS", "showLegacyGems"] {
        wanted.extend((!params[name].is_null()).then(|| (name, (params[name] == true).to_string())));
    }
    session.note(|build| {
        let attrs = &mut build.unread.entry("Skills".into()).or_default().attrs;
        for (name, value) in wanted {
            match attrs.iter_mut().find(|(own, _)| own == name) {
                Some((_, own)) => *own = value,
                None => attrs.push((name.into(), value)),
            }
        }
    })?;
    session.answer("get_skills_options")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reads(short: &str, name: &str) -> Option<usize> {
        let name: Vec<char> = format!(" {name}").chars().collect();
        readings(short).iter().position(|(parts, whole)| matches(parts, &name, *whole))
    }

    #[test]
    fn a_short_name_stands_for_a_gem() {
        assert_eq!(reads("cold to fire", "Cold to Fire"), Some(0));
        assert_eq!(reads("CtF", "Cold to Fire"), Some(1));
        assert_eq!(reads("Frbl", "Fireball"), Some(2));
        assert_eq!(reads("CtoF", "Cold to Fire"), Some(3));
        assert_eq!(reads("ctof", "Cold to Fire"), Some(4));
        assert_eq!(reads("xyz", "Cold to Fire"), None);
    }

    #[test]
    fn a_copied_line_becomes_a_gem() {
        let gem = read_gem("Cast on Critical 18/20 DISABLED 1 C+1").unwrap_or_default();
        assert_eq!((gem.name_spec.as_str(), gem.level, gem.quality, gem.enabled, gem.count, gem.corrupt_level), ("Cast on Critical", 18, 20, false, 1, 1));
        let gem = read_gem("Spark 20/0  1").unwrap_or_default();
        assert_eq!((gem.name_spec.as_str(), gem.enabled, gem.corrupted), ("Spark", true, false));
        assert!(read_gem("Label: Mine").is_none());
    }
}
