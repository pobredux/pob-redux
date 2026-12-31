//! Which conditions, multipliers and modifiers each known line of an item or a passive, and each stat of a skill, is about.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::lua_literal::{LuaLiteral, LuaTable};
use crate::Result;

/// Something a modifier reads or changes. `Config` options are shown for a build that uses what they set.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Use {
    Condition(String),
    EnemyCondition(String),
    MinionCondition(String),
    Multiplier(String),
    EnemyMultiplier(String),
    Stat(String),
    EnemyStat(String),
    Tag(String),
    Modifier(String),
    /// The build only uses these when it has a minion.
    Minion(Box<Use>),
}

/// The side of the fight a modifier works on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Player,
    Minion,
    Enemy,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LineUses {
    uses: Vec<Use>,
    lines: BTreeMap<String, Vec<usize>>,
    /// By skill and then by stat. No skill means every skill, and no stat means the skill itself.
    skills: BTreeMap<String, BTreeMap<String, Vec<usize>>>,
    /// What the souls of each god of the Pantheon give.
    pub gods: BTreeMap<String, Vec<String>>,
}

type Found = BTreeMap<String, BTreeSet<Use>>;

/// A line without its numbers.
fn key_of(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_number = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        let goes_on = in_number && c == '.' && chars.peek().is_some_and(char::is_ascii_digit);
        match c.is_ascii_digit() || goes_on {
            true if in_number => {}
            true => out.push('#'),
            false => out.push(c.to_ascii_lowercase()),
        }
        in_number = c.is_ascii_digit() || goes_on;
    }
    out
}

/// PoB shows the ailment options of a damage type for any modifier whose name has the type in it.
pub fn implied_enemy_conditions(name: &str) -> impl Iterator<Item = &'static str> {
    let name = name.to_ascii_lowercase();
    let has = |letters: [&[u8]; 4]| name.as_bytes().windows(4).any(|own| own.iter().zip(letters).all(|(c, set)| set.contains(c)));
    let fire = has([b"fi", b"ig", b"rn", b"ei"]);
    let cold = has([b"cf", b"or", b"le", b"de"]);
    ["Ignited", "Burning"].into_iter().filter(move |_| fire).chain(["Frozen"].into_iter().filter(move |_| cold))
}

/// Whether a skill gives this kind of effect to the enemy.
pub fn is_on_enemy(effect: &str) -> bool {
    matches!(effect, "Curse" | "Debuff" | "AuraDebuff")
}

fn names(tag: &LuaTable, one: &str, many: &str) -> Vec<String> {
    match tag.table(many) {
        Some(list) => list.list.iter().filter_map(LuaLiteral::as_text).map(str::to_string).collect(),
        None => tag.text(one).map(str::to_string).into_iter().collect(),
    }
}

fn uses_of(row: &LuaTable, side: Side, out: &mut BTreeSet<Use>) {
    let name = row.text("name");
    let keep = |out: &mut BTreeSet<Use>, own: Use| out.insert(if side == Side::Minion { Use::Minion(Box::new(own)) } else { own });
    if let Some(name) = name.filter(|_| side != Side::Enemy) {
        keep(out, Use::Modifier(name.to_string()));
    }
    let value = row.table("value");
    let inner = value.and_then(|value| value.table("mod"));
    let is_for_others = || value.is_some_and(|value| value.fields.iter().any(|(name, _)| matches!(name.as_str(), "onlyAllies" | "fromAllies")));
    let on = match name {
        Some("MinionModifier") => Some(Side::Minion),
        Some("EnemyModifier") => Some(Side::Enemy),
        Some("ExtraAura") if side == Side::Player && !is_for_others() => Some(Side::Player),
        _ => None,
    };
    if let Some((inner, on)) = inner.zip(on) {
        uses_of(inner, on, out);
    }
    for tag in row.list.iter().filter_map(LuaLiteral::as_table) {
        let Some(kind) = tag.text("type") else { continue };
        if side != Side::Enemy {
            keep(out, Use::Tag(kind.to_string()));
        }
        let actor = tag.text("actor");
        let vars = || names(tag, "var", "varList");
        match (kind, actor) {
            ("IgnoreCond", _) => break,
            ("Condition", _) => {
                let make = match side {
                    Side::Player => Use::Condition,
                    Side::Minion => Use::MinionCondition,
                    Side::Enemy => Use::EnemyCondition,
                };
                vars().into_iter().for_each(|var| { keep(out, make(var)); });
            }
            ("ActorCondition", _) => {
                let Some(var) = tag.text("var") else { continue };
                let about_enemy = match side {
                    Side::Enemy => !matches!(actor, Some("enemy" | "player")),
                    _ => actor == Some("enemy"),
                };
                keep(out, if about_enemy { Use::EnemyCondition(var.into()) } else { Use::Condition(var.into()) });
            }
            ("Multiplier" | "MultiplierThreshold", None) if side == Side::Player => out.extend(vars().into_iter().map(Use::Multiplier)),
            ("Multiplier" | "MultiplierThreshold", None) if side == Side::Enemy => out.extend(vars().into_iter().map(Use::EnemyMultiplier)),
            ("Multiplier" | "MultiplierThreshold", Some("enemy" | "player")) if side == Side::Enemy => out.extend(vars().into_iter().map(Use::Multiplier)),
            ("Multiplier" | "MultiplierThreshold", Some("enemy")) => vars().into_iter().for_each(|var| { keep(out, Use::EnemyMultiplier(var)); }),
            ("PerStat" | "StatThreshold", None) if side == Side::Player => out.extend(names(tag, "stat", "statList").into_iter().map(Use::Stat)),
            ("PerStat" | "StatThreshold", Some("enemy")) if side != Side::Enemy => names(tag, "stat", "statList").into_iter().for_each(|stat| { keep(out, Use::EnemyStat(stat)); }),
            _ => {}
        }
    }
}

impl LineUses {
    pub fn read_pob(root: &Path) -> Result<Self> {
        let read = |file: &str| crate::words::text_of(&root.join(file));
        let mut skills = BTreeMap::new();
        read_skills(&read("Data/SkillStatMap.lua")?, &mut skills);
        let folder = root.join("Data/Skills");
        let mut files: Vec<_> = std::fs::read_dir(&folder)?.collect::<std::io::Result<Vec<_>>>()?.into_iter().map(|entry| entry.path()).collect();
        files.sort();
        for file in files.iter().filter(|file| file.extension().is_some_and(|kind| kind == "lua")) {
            read_skills(&crate::words::text_of(file)?, &mut skills);
        }
        let mut lines = lines_of(&read("Data/ModCache.lua")?);
        for (line, uses) in lines_of(crate::words::live_lines(root)) {
            lines.entry(line).or_insert(uses);
        }
        let mut out = Self::of(&lines, &skills);
        if root.join("Data/Pantheons.lua").is_file() {
            out.gods = gods_of(&read("Data/Pantheons.lua")?);
        }
        Ok(out)
    }

    fn of(lines: &Found, skills: &BTreeMap<String, Found>) -> Self {
        let uses: Vec<Use> = lines.values().chain(skills.values().flat_map(BTreeMap::values)).flatten().cloned().collect::<BTreeSet<_>>().into_iter().collect();
        let places = |found: &Found| found.iter().map(|(name, own)| (name.clone(), own.iter().filter_map(|own| uses.binary_search(own).ok()).collect())).collect();
        Self { lines: places(lines), skills: skills.iter().map(|(skill, own)| (skill.clone(), places(own))).collect(), uses, gods: BTreeMap::new() }
    }

    fn named<'a>(&'a self, places: &'a [usize]) -> impl Iterator<Item = &'a Use> {
        places.iter().filter_map(|&at| self.uses.get(at))
    }

    /// None for a line that is not known.
    pub fn of_line(&self, line: &str) -> Option<impl Iterator<Item = &Use>> {
        Some(self.named(self.lines.get(&key_of(line))?))
    }

    /// What a skill is about when it has some stats.
    pub fn of_skill<'a>(&'a self, skill: &str, stats: impl Iterator<Item = &'a String> + 'a) -> impl Iterator<Item = &'a Use> {
        let (own, shared) = (self.skills.get(skill), self.skills.get(""));
        let of_itself = own.and_then(|own| own.get(""));
        let of_stats = stats.filter_map(move |stat| own.and_then(|own| own.get(stat)).or_else(|| shared?.get(stat)));
        of_itself.into_iter().chain(of_stats).flat_map(|places| self.named(places))
    }
}

fn gods_of(source: &str) -> BTreeMap<String, Vec<String>> {
    let tables = |own: &LuaTable, name: &str| own.table(name).map_or(Vec::new(), |own| own.list.iter().filter_map(LuaLiteral::as_table).cloned().collect());
    let gods = LuaLiteral::table_after(source, "return").unwrap_or_default().fields;
    let lines = |god: &LuaTable| tables(god, "souls").iter().flat_map(|soul| tables(soul, "mods")).filter_map(|own| own.text("line").map(str::to_string)).collect();
    gods.iter().filter_map(|(name, god)| Some((name.clone(), lines(god.as_table()?)))).collect()
}

/// The table that a call such as `mod("Damage", "INC", nil, 0, 0, { ... })` makes.
fn made_by(call: &str) -> Option<LuaTable> {
    let (function, given) = call.split_once('(')?;
    let given = LuaLiteral::parse(&format!("{{{}}}", given.trim_end().strip_suffix(')')?))?;
    let given = given.as_table()?;
    let name = given.list.first()?.as_text()?;
    let mut out = LuaTable { list: given.list.iter().filter(|own| own.as_table().is_some_and(|own| own.text("type").is_some())).cloned().collect(), fields: Vec::new() };
    if matches!(function.trim(), "mod" | "flag") {
        out.fields.push(("name".into(), LuaLiteral::Text(name.into())));
    } else if function.trim() != "skill" {
        return None;
    }
    let inner = given.list.iter().filter_map(LuaLiteral::as_table).find_map(|value| match value.get("mod")? {
        LuaLiteral::Code(call) => made_by(call),
        _ => None,
    });
    if let Some(inner) = inner {
        out.fields.push(("value".into(), LuaLiteral::Table(LuaTable { list: Vec::new(), fields: vec![("mod".into(), LuaLiteral::Table(inner))] })));
    }
    Some(out)
}

fn read_skills(source: &str, found: &mut BTreeMap<String, Found>) {
    let mut skill = String::new();
    let mut lines = source.lines().map(str::trim_end);
    while let Some(line) = lines.next() {
        let trimmed = line.trim_start();
        if let Some(id) = trimmed.strip_prefix("skills[\"").and_then(|rest| rest.split_once("\"]")) {
            skill = id.0.to_string();
            continue;
        }
        let stat = trimmed.strip_prefix("[\"").and_then(|rest| Some(rest.split_once("\"] = {")?.0));
        let Some(stat) = stat.or((trimmed == "baseMods = {").then_some("")) else { continue };
        let indent = &line[..line.len() - trimmed.len()];
        let mut body = trimmed.split_once("= {").map_or(String::new(), |(_, rest)| format!("{{{rest}"));
        if !trimmed.ends_with("},") && !trimmed.ends_with('}') {
            for line in lines.by_ref() {
                body.push('\n');
                body.push_str(line);
                if line.strip_prefix(indent).is_some_and(|rest| rest.starts_with('}')) {
                    break;
                }
            }
        }
        let Some(LuaLiteral::Table(body)) = LuaLiteral::parse(&body) else { continue };
        let uses = found.entry(skill.clone()).or_default().entry(stat.to_string()).or_default();
        // A stat can give several groups of modifiers, each with a value of its own.
        let grouped = body.list.iter().filter_map(LuaLiteral::as_table).flat_map(|group| &group.list);
        for call in body.list.iter().chain(grouped) {
            if let LuaLiteral::Code(call) = call {
                if let Some(row) = made_by(call) {
                    let effects = row.list.iter().filter_map(LuaLiteral::as_table).filter_map(|tag| tag.text("effectType"));
                    let side = if effects.into_iter().any(is_on_enemy) { Side::Enemy } else { Side::Player };
                    uses_of(&row, side, uses);
                }
            }
        }
    }
}

fn lines_of(source: &str) -> Found {
    let mut found = Found::new();
    for row in source.lines().filter_map(|row| row.strip_prefix("c[\"").or(row.strip_prefix("j[\""))) {
        let Some((line, entry)) = row.split_once("\"]=").filter(|(_, entry)| entry.trim_end().ends_with(",nil}")) else { continue };
        let line = line.replace("\\\"", "\"").replace("\\n", "\n").replace("\\\\", "\\");
        let Some(entry) = LuaLiteral::parse(entry) else { continue };
        let mods = entry.as_table().and_then(|entry| entry.list.first()).and_then(LuaLiteral::as_table);
        let uses = found.entry(key_of(&line)).or_default();
        for row in mods.into_iter().flat_map(|mods| &mods.list).filter_map(LuaLiteral::as_table) {
            uses_of(row, Side::Player, uses);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_known_with_any_number() {
        let source = r#"c["10% increased Damage while Leeching"]={{[1]={[1]={type="Condition",var="Leeching"},flags=0,keywordFlags=0,name="Damage",type="INC",value=10}},nil}
c["Minions deal 5% increased Damage"]={{[1]={flags=0,keywordFlags=0,name="MinionModifier",type="LIST",value={mod={[1]={type="Condition",var="FullLife"},flags=0,keywordFlags=0,name="Damage",type="INC",value=5}}}},nil}
c["half"]={{[1]={flags=0,keywordFlags=0,name="Damage",type="INC",value=5}}," rest "}"#;
        let known = LineUses::of(&lines_of(source), &BTreeMap::new());
        let own: Vec<_> = known.of_line("12.5% increased damage while leeching").unwrap().cloned().collect();
        assert_eq!(own, [Use::Condition("Leeching".into()), Use::Tag("Condition".into()), Use::Modifier("Damage".into())]);
        assert!(known.of_line("Minions deal 7% increased Damage").unwrap().any(|own| *own == Use::Minion(Box::new(Use::MinionCondition("FullLife".into())))));
        assert!(known.of_line("half").is_none());
    }

    #[test]
    fn a_skill_is_about_its_own_stats_first() {
        let mut skills = BTreeMap::new();
        read_skills("[\"a\"] = {\n\tmod(\"Damage\", \"INC\", nil, 0, 0, { type = \"Condition\", var = \"Moving\" }),\n},\n[\"b\"] = {\n\tflag(\"X\"),\n},", &mut skills);
        read_skills("skills[\"Own\"] = {\n\tstatMap = {\n\t\t[\"b\"] = {\n\t\t\tmod(\"MinionModifier\", \"LIST\", { mod = mod(\"Life\", \"INC\", nil) }),\n\t\t},\n\t},\n}", &mut skills);
        let known = LineUses::of(&Found::new(), &skills);
        let stats = ["a".to_string(), "b".to_string()];
        let own: Vec<_> = known.of_skill("Own", stats.iter()).cloned().collect();
        assert!(own.contains(&Use::Condition("Moving".into())) && own.contains(&Use::Minion(Box::new(Use::Modifier("Life".into())))));
        assert!(!own.contains(&Use::Modifier("X".into())));
        assert!(known.of_skill("Other", stats.iter()).any(|own| *own == Use::Modifier("X".into())));
    }

    #[test]
    fn a_damage_type_in_a_name_implies_its_ailments() {
        assert_eq!(implied_enemy_conditions("FireDamage").collect::<Vec<_>>(), ["Ignited", "Burning"]);
        assert_eq!(implied_enemy_conditions("EnemyFreezeChance").collect::<Vec<_>>(), ["Frozen"]);
        assert_eq!(implied_enemy_conditions("Life").count(), 0);
    }
}
