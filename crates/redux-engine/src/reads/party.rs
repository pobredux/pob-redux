//! What the texts of the Party tab give this character.

use redux_core::{Game, Result};
use redux_items::item::number_text;
use serde_json::{json, Map, Value};

use super::nodes::ShownTree;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("get_party", get_party)];

/// The texts by the name that the app gives them, and how the session holds them.
#[derive(Clone, Debug, Default)]
pub struct Party {
    pub texts: Vec<(&'static str, String)>,
    pub is_off: bool,
    pub exports_buffs: bool,
}

const RULE: &str = "---------------------------\n";
const CLUSTER_NODES: u32 = 65_536;
const FLAGS: [&str; 22] = [
    "Attack", "Spell", "Hit", "Dot", "Cast", "Melee", "Area", "Projectile", "Ailment", "MeleeHit", "Weapon", "Axe", "Bow", "Claw", "Dagger", "Mace", "Staff", "Sword", "Wand",
    "Unarmed", "Fishing", "WeaponMelee",
];
const MORE_FLAGS: [&str; 3] = ["WeaponRanged", "Weapon1H", "Weapon2H"];
const POE2_FLAGS: [&str; 7] = ["Thorns", "Crossbow", "Flail", "Spear", "Quarterstaff", "Talisman", "Trap"];
const KEYWORDS: [&str; 30] = [
    "Aura", "Curse", "Warcry", "Movement", "Physical", "Fire", "Cold", "Lightning", "Chaos", "Vaal", "Bow", "Arrow", "Trap", "Mine", "Totem", "Minion", "Attack", "Spell", "Hit",
    "Ailment", "Brand", "Poison", "Bleed", "Ignite", "PhysicalDot", "LightningDot", "ColdDot", "FireDot", "ChaosDot", "MatchAll",
];

#[derive(Clone, Debug)]
struct SharedMod {
    value: Value,
    source: String,
    name: String,
    ty: String,
    flags: String,
    keywords: String,
    tags: Vec<Map<String, Value>>,
}

#[derive(Clone, Debug)]
struct Buff {
    group: String,
    is_vaal: bool,
    name: String,
    effect: Option<f64>,
    is_mark: bool,
    mods: Vec<SharedMod>,
}

#[derive(Default)]
struct Buffs {
    all: Vec<Buff>,
    curse_limit: Option<f64>,
}

fn number_in(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|own| own.is_finite())
}

fn tags_in(text: &str) -> Vec<Map<String, Value>> {
    if text == "-" {
        return Vec::new();
    }
    let own_tag = |tag: &str| {
        let (name, value) = tag.split_once('=')?;
        let is_word = !name.is_empty() && name.bytes().all(|own| own.is_ascii_alphabetic());
        let value = match value {
            "true" => json!(true),
            _ if name == "threshold" => json!(number_in(value)),
            _ => json!(value),
        };
        (is_word && value != "").then(|| (name.to_string(), value))
    };
    text.split(',').filter(|group| !group.is_empty()).map(|group| group.split('/').filter_map(own_tag).collect()).collect()
}

fn mod_in(line: &str) -> Option<SharedMod> {
    let fields: Vec<&str> = line.split('|').collect();
    let field = |at: usize| fields.get(at).copied().unwrap_or_default().to_string();
    let count = if line.ends_with('|') { fields.len() } else { fields.len() + 1 };
    (count >= 4).then(|| SharedMod {
        value: if fields[0] == "true" { json!(true) } else { json!(number_in(fields[0]).unwrap_or(0.0)) },
        source: field(1),
        name: field(2),
        ty: field(3),
        flags: field(4),
        keywords: field(5),
        tags: tags_in(&field(6)),
    })
}

/// The name, the effect and the modifier of a buff that has no aura.
fn other_effect(line: &str) -> Option<(&str, &str, &str)> {
    let mut start = 0;
    for (bar, _) in line.match_indices('|') {
        let before = &line[start..bar];
        let own = before.rfind(|c: char| !c.is_ascii_alphanumeric() && c != ' ' && c != '\'').map_or(before, |at| &before[at + before[at..].chars().next().map_or(1, char::len_utf8)..]);
        start = bar + 1;
        let Some((effect, rest)) = line[start..].split_once('|') else { continue };
        let ends_in_word = own.ends_with(|c: char| c.is_ascii_alphanumeric());
        if ends_in_word && !effect.is_empty() && effect.bytes().all(|c| c.is_ascii_alphanumeric()) && !rest.is_empty() {
            return Some((own, effect, rest));
        }
    }
    None
}

#[derive(PartialEq)]
enum Next {
    CurseLimit,
    Name,
    Effect,
    IsMark,
    Mods,
}

impl Buffs {
    /// Reads the text of one kind, by the rules of PoB's Party tab.
    fn read(kind: &str, text: &str, is_skill: impl Fn(&str) -> bool) -> Self {
        let of_kind = match kind {
            "links" => "Link",
            "warcries" => "Warcry",
            _ => "Unknown",
        };
        let mut found = Self::default();
        let mut next = if kind == "curses" { Next::CurseLimit } else { Next::Name };
        let (mut group, mut name, mut effect, mut is_mark) = (of_kind.to_string(), None::<String>, None, false);
        for line in text.split('\n') {
            if line != "---" && line.contains("---") {
                continue;
            }
            match next {
                Next::CurseLimit if !line.is_empty() => {
                    found.curse_limit = number_in(line);
                    next = Next::Name;
                }
                Next::Name if !line.is_empty() => {
                    (name, effect) = (Some(line.replace("_Debuff", "")), Some(0.0));
                    let has_mods_only = line == "extraAura" || line == "otherEffects";
                    group = if has_mods_only { line.into() } else { "Unknown".into() };
                    next = if has_mods_only { Next::Mods } else { Next::Effect };
                }
                Next::Effect => {
                    effect = number_in(line);
                    next = if kind == "curses" { Next::IsMark } else { Next::Mods };
                }
                Next::IsMark => {
                    is_mark = line == "true";
                    next = Next::Mods;
                }
                _ if line == "---" => next = Next::Name,
                _ => {
                    if !line.contains('|') || line.contains("MinionModifier|LIST") {
                        continue;
                    }
                    let mut line = line;
                    if group == "otherEffects" {
                        let Some((own, share, rest)) = other_effect(line) else { continue };
                        (name, effect, line) = (Some(own.into()), number_in(share), rest);
                    }
                    let Some(own) = name.clone() else { continue };
                    let Some(mut one) = mod_in(line) else { continue };
                    if !["Link", "Warcry", "otherEffects"].contains(&group.as_str()) {
                        let marks = one.tags.iter().filter(|tag| tag.get("type").is_some_and(|own| own == "GlobalEffect"));
                        group = marks.filter_map(|tag| tag.get("effectType")?.as_str()).next_back().map_or(group, str::to_string);
                    }
                    let is_vaal = own.starts_with("Vaal");
                    let held = found.all.iter().position(|buff| buff.group == group && buff.is_vaal == is_vaal && buff.name == own);
                    let at = held.unwrap_or(found.all.len());
                    let empty = || Buff { group: group.clone(), is_vaal, name: own.clone(), effect, is_mark: held.is_none() && is_mark, mods: Vec::new() };
                    match found.all.get(at) {
                        None => found.all.push(empty()),
                        Some(buff) if buff.effect == effect => {}
                        Some(buff) if buff.effect < effect => found.all[at] = empty(),
                        Some(_) => {
                            name = None;
                            continue;
                        }
                    }
                    one.settle(kind, &own, &is_skill);
                    found.all[at].mods.push(one);
                }
            }
        }
        found
    }

    fn of_group<'a>(&'a self, group: &'a str, is_vaal: bool) -> impl Iterator<Item = &'a Buff> {
        self.all.iter().filter(move |own| own.group == group && own.is_vaal == is_vaal)
    }

    fn summary(&self, kind: &str) -> String {
        let line = |own: &Buff| format!("{}: {}%\n", own.name, own.effect.map(number_text).unwrap_or_default());
        let named = |group: &str| {
            let mut lines: Vec<String> = self.all.iter().filter(|own| own.group == group).map(line).collect();
            lines.sort();
            lines.concat()
        };
        let group = match kind {
            "warcries" => "Warcry",
            "links" => "Link",
            "curses" => "Curse",
            _ => return self.aura_summary(line),
        };
        let lines = named(group);
        if lines.is_empty() { lines } else { format!("^7{RULE}{lines}{RULE}") }
    }

    fn aura_summary(&self, line: impl Fn(&Buff) -> String) -> String {
        let mut out = format!("^7{RULE}");
        let has_aura = |name: &str| self.of_group("Aura", false).any(|own| own.name == name);
        let debuffs = self.of_group("AuraDebuff", false).filter(|own| !has_aura(&own.name)).chain(self.of_group("AuraDebuff", true));
        let mut lines: Vec<String> = self.all.iter().filter(|own| own.group == "Aura").chain(debuffs).map(line).collect();
        lines.sort();
        if !lines.is_empty() {
            out += &lines.concat();
            out += RULE;
        }
        let of_mod = |own: &SharedMod| format!("  {}{}: {}\n", if own.ty == "FLAG" { String::new() } else { format!("{} ", own.ty) }, own.name, own.value.as_f64().map_or_else(|| own.value.to_string(), number_text));
        for group in ["extraAura", "otherEffects"] {
            let mut own = self.all.iter().filter(|own| own.group == group).peekable();
            if own.peek().is_some() {
                out += if group == "extraAura" { "extraAuras:\n" } else { "otherEffects:\n" };
                out.extend(own.flat_map(|own| &own.mods).map(of_mod));
                out += RULE;
            }
        }
        out
    }
}

impl SharedMod {
    /// Names the source as the party does, and turns what a link reads of its caster into what it reads of the party.
    fn settle(&mut self, kind: &str, buff: &str, is_skill: impl Fn(&str) -> bool) {
        if let Some(item) = self.source.find("Item:").and_then(|at| self.source[at + 5..].split_once(':')).filter(|(id, _)| id.bytes().all(|own| own.is_ascii_digit())) {
            self.source = format!("Party - {}", item.1);
        }
        if let Some(skill) = self.source.find("Skill:").map(|at| self.source[at + 6..].to_string()).filter(|own| !is_skill(own)) {
            let mut starts = false;
            let joined: String = buff.chars().filter_map(|own| {
                let first = std::mem::replace(&mut starts, own == ' ');
                (own != ' ').then(|| if first { own.to_ascii_uppercase() } else { own })
            }).collect();
            self.source = if is_skill(&joined) { format!("Skill:{joined}") } else { skill };
        }
        if kind == "links" {
            self.name = self.name.replace("Parent", "PartyMember");
            for tag in &mut self.tags {
                if tag.get("actor").is_some_and(|own| own == "parent") {
                    tag.insert("actor".into(), json!("partyMembers"));
                }
            }
        }
    }
}

struct Teller<'a, 'b> {
    read: &'b Read<'a>,
    tree: ShownTree<'a>,
}

impl Teller<'_, '_> {
    fn source(&self, source: &str) -> Option<String> {
        let item = source.strip_prefix("Item:").and_then(|own| own.split_once(':')).filter(|(id, _)| id.bytes().all(|own| own.is_ascii_digit()));
        if let Some(name) = item.map(|(_, name)| name).or_else(|| source.strip_prefix("Party - ")) {
            return Some(name.into());
        }
        if let Some(id) = source.strip_prefix("Tree:").and_then(|id| id.parse::<u32>().ok()) {
            let name = self.tree.node(id).filter(|_| id < CLUSTER_NODES).map(|own| own.name.clone());
            return Some(name.unwrap_or_else(|| if id >= CLUSTER_NODES { "Cluster jewel passive" } else { "Passive skill" }.into()));
        }
        if let Some(id) = source.strip_prefix("Skill:") {
            return Some(self.read.engine.skills().effects.get(id).map_or(id, |own| own.name.as_str()).into());
        }
        (!source.is_empty()).then(|| source.into())
    }

    fn mod_json(&self, own: &SharedMod) -> Value {
        let poe2 = self.read.game() == Game::Poe2;
        let flags: Vec<&str> = match own.flags.as_str() {
            "SourceMask" => vec!["Area", "Projectile"],
            flag => FLAGS.iter().chain(&MORE_FLAGS).chain(POE2_FLAGS.iter().filter(|_| poe2)).copied().filter(|name| *name == flag).collect(),
        };
        let keywords: Vec<&str> = KEYWORDS.iter().copied().filter(|name| *name == own.keywords).collect();
        let tags: Vec<&Map<String, Value>> = own.tags.iter().filter(|tag| tag.get("type").is_none_or(|own| own != "GlobalEffect")).collect();
        json!({ "name": own.name, "type": own.ty, "value": own.value, "flags": flags, "keywordFlags": keywords, "tags": tags, "source": self.source(&own.source) })
    }

    fn buffs(&self, kind: &str, buffs: &Buffs) -> Vec<Value> {
        let mut out: Vec<(String, Value)> = Vec::new();
        for buff in &buffs.all {
            let mut shares: Vec<(String, Vec<Value>)> = Vec::new();
            for own in &buff.mods {
                let source = self.source(&own.source).filter(|_| buff.group == "extraAura");
                let name = source.unwrap_or_else(|| buff.name.clone());
                let told = self.mod_json(own);
                match shares.iter_mut().find(|(own, _)| *own == name) {
                    Some((_, mods)) => mods.push(told),
                    None => shares.push((name, vec![told])),
                }
            }
            for (name, mods) in shares {
                let row = json!({ "kind": kind, "group": buff.group, "name": name, "effect": buff.effect, "isMark": buff.is_mark, "mods": mods });
                out.push((name, row));
            }
        }
        out.sort_by(|(a, _), (b, _)| a.cmp(b));
        out.into_iter().map(|(_, row)| row).collect()
    }
}

/// The last word of a text, spaces inside it included.
fn last_name(text: &str) -> Option<&str> {
    let start = text.rfind(|c: char| !c.is_ascii_alphanumeric() && c != ' ').map_or(0, |at| at + text[at..].chars().next().map_or(1, char::len_utf8));
    Some(&text[start..]).filter(|own| own.ends_with(|c: char| c.is_ascii_alphanumeric()))
}

fn member_stats(text: &str) -> Vec<Value> {
    let mut stats = std::collections::BTreeMap::<String, f64>::new();
    let is_name = |own: &str| last_name(own) == Some(own);
    for (left, right) in text.lines().filter_map(|line| line.split_once('=')) {
        if let Some((actor, name)) = left.split_once('.').filter(|(actor, name)| is_name(actor) && is_name(name)) {
            stats.extend(number_in(right).map(|own| (format!("{actor}.{name}"), own)));
            continue;
        }
        let (own, rules) = left.split_once('|').unwrap_or((left, ""));
        let Some(own) = last_name(own) else { continue };
        let Some(mut value) = number_in(right) else { continue };
        for rule in rules.split('|') {
            match rule {
                "percent" => value /= 100.0,
                "max" => value = value.max(stats.get(own).copied().unwrap_or(1.0)),
                _ => {}
            }
        }
        stats.insert(own.into(), value);
    }
    stats.into_iter().map(|(name, value)| json!({ "name": name, "value": value })).collect()
}

fn enemy_summary(text: &str) -> String {
    let mut found: Vec<(&str, String)> = Vec::new();
    let mut place = None;
    for line in text.split('\n') {
        if line.contains('|') {
            if let Some((own, at)) = mod_in(line).zip(place) {
                let (_, told): &mut (&str, String) = &mut found[at];
                *told += &format!(" True {}, ", if own.ty == "FLAG" { "" } else { &own.ty });
            }
            continue;
        }
        place = (!line.is_empty()).then(|| found.iter().position(|(own, _)| *own == line).unwrap_or_else(|| {
            found.push((line, String::new()));
            found.len() - 1
        }));
    }
    let lines: String = found.iter().map(|(name, told)| format!("\n{name}:{told}")).collect();
    format!("^7{}{lines}\n{}", RULE.trim_end(), if found.is_empty() { "" } else { RULE })
}

fn get_party(read: &Read) -> Result<Value> {
    let party = &read.session.party;
    let teller = Teller { read, tree: read.shown_tree()? };
    let text = |kind: &str| party.texts.iter().find(|(own, _)| *own == kind).map_or("", |(_, text)| text.as_str());
    let is_skill = |id: &str| read.engine.skills().effects.contains_key(id);
    let (mut out, mut details, mut curse_limit) = (Map::new(), Map::new(), None);
    for (kind, singular) in [("auras", "aura"), ("curses", "curse"), ("warcries", "warcry"), ("links", "link")] {
        let own = Buffs::read(kind, text(kind), is_skill);
        out.insert(kind.into(), json!({ "text": text(kind), "summary": if text(kind).is_empty() { String::new() } else { own.summary(kind) } }));
        let own = if party.is_off { Buffs::default() } else { own };
        details.insert(kind.into(), teller.buffs(singular, &own).into());
        curse_limit = curse_limit.or(own.curse_limit);
    }
    let enemy = text("enemyMods");
    out.insert("enemyMods".into(), json!({ "text": enemy, "summary": if enemy.is_empty() { String::new() } else { enemy_summary(enemy) } }));
    out.insert("enemyConditions".into(), json!({ "text": text("enemyConditions"), "summary": format!("^7{RULE}") }));
    let member = text("partyMemberStats");
    out.insert("partyMemberStats".into(), json!({ "text": member, "summary": "" }));
    let mut conditions: Vec<&str> = Vec::new();
    for name in text("enemyConditions").lines().filter(|line| !line.is_empty()).map(|line| line.strip_prefix("Condition:").unwrap_or(line)) {
        if !conditions.contains(&name) {
            conditions.push(name);
        }
    }
    details.insert("curseLimit".into(), json!(curse_limit));
    details.insert("memberStats".into(), if party.is_off { Vec::new() } else { member_stats(member) }.into());
    details.insert("memberFlags".into(), member.lines().filter(|line| !line.is_empty() && !line.contains('=')).collect());
    details.insert("enemyConditions".into(), json!(conditions));
    details.insert("enemyMods".into(), enemy.lines().filter(|line| line.contains('|')).filter_map(mod_in).map(|own| teller.mod_json(&own)).collect());
    out.insert("details".into(), details.into());
    out.insert("enableExportBuffs".into(), party.exports_buffs.into());
    out.insert("given".into(), Value::Null);
    Ok(out.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stronger_of_two_auras_with_one_name_stays() {
        let line = "+|Skill:Grace|Evasion|BASE|-|-|type=GlobalEffect/effectType=Aura";
        let text = format!("Grace\n100\n10{line}\n---\nGrace\n150\n20{line}\n---\nGrace\n120\n30{line}\n---");
        let own = Buffs::read("auras", &text, |_| true);
        assert_eq!((own.all.len(), own.all[0].effect, own.all[0].mods.len()), (1, Some(150.0), 1));
        assert_eq!(own.summary("auras"), format!("^7{RULE}Grace: 150%\n{RULE}"));
    }

    #[test]
    fn a_curse_text_starts_with_its_limit() {
        let own = Buffs::read("curses", "--- Curse Limit ---\n2\nPoacher's Mark\n130\ntrue\n-40|Skill:PoachersMark|Evasion|INC|Attack|-|type=GlobalEffect/effectType=Curse\n---", |_| true);
        assert_eq!((own.curse_limit, own.all[0].is_mark, own.all[0].group.as_str()), (Some(2.0), true, "Curse"));
    }

    #[test]
    fn other_effects_hold_their_name_and_share_on_each_line() {
        assert_eq!(other_effect("Rallying Cry|112|5|Skill:X|Damage"), Some(("Rallying Cry", "112", "5|Skill:X|Damage")));
        assert_eq!(other_effect("no bar"), None);
    }

    #[test]
    fn member_stats_can_be_a_share_or_a_floor() {
        let own = member_stats("Life=5000\nMovementSpeedMod|percent|max=130\nMainHand.CritChance=7.5\nFortify");
        assert_eq!(own, [json!({ "name": "Life", "value": 5000.0 }), json!({ "name": "MainHand.CritChance", "value": 7.5 }), json!({ "name": "MovementSpeedMod", "value": 1.3 })]);
    }
}
