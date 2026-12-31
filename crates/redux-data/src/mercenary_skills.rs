use std::collections::BTreeMap;

use rustc_hash::FxHashMap;

use crate::skills::{GrantedEffectDef, SkillLevelDef, SkillModMapping};

enum Value<'a> {
    Number(f64),
    Text(&'a str),
    True,
    Table(Table<'a>),
}

#[derive(Default)]
struct Table<'a> {
    list: Vec<Value<'a>>,
    fields: Vec<(&'a str, Value<'a>)>,
}

impl<'a> Table<'a> {
    fn get(&self, key: &str) -> Option<&Value<'a>> {
        self.fields.iter().find(|(name, _)| *name == key).map(|(_, value)| value)
    }

    fn number(&self, key: &str) -> Option<f64> {
        match self.get(key)? {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    fn text(&self, key: &str) -> String {
        match self.get(key) {
            Some(Value::Text(text)) => text.replace("\\\"", "\""),
            _ => String::new(),
        }
    }

    fn table(&self, key: &str) -> Option<&Table<'a>> {
        match self.get(key)? {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }

    fn texts(&self, key: &str) -> Vec<String> {
        let list = self.table(key).map_or(&[][..], |table| &table.list);
        list.iter().filter_map(|value| if let Value::Text(text) = value { Some(text.to_string()) } else { None }).collect()
    }

    fn numbers(&self) -> Vec<f64> {
        self.list.iter().filter_map(|value| if let Value::Number(number) = value { Some(*number) } else { None }).collect()
    }
}

fn quoted(src: &str) -> Option<(&str, &str)> {
    let body = src.strip_prefix('"')?;
    let mut escaped = false;
    let end = body.bytes().position(|b| {
        let closes = b == b'"' && !escaped;
        escaped = b == b'\\' && !escaped;
        closes
    })?;
    Some((&body[..end], &body[end + 1..]))
}

fn value(src: &str) -> Option<(Value<'_>, &str)> {
    if let Some((text, rest)) = quoted(src) {
        return Some((Value::Text(text), rest));
    }
    if let Some(body) = src.strip_prefix('{') {
        return table(body).map(|(table, rest)| (Value::Table(table), rest));
    }
    let end = src.find([',', '\n', '}'])?;
    let token = src[..end].trim();
    let parsed = if token == "true" { Value::True } else { Value::Number(token.parse().ok()?) };
    Some((parsed, &src[end..]))
}

fn table(mut src: &str) -> Option<(Table<'_>, &str)> {
    let mut found = Table::default();
    loop {
        src = src.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if let Some(rest) = src.strip_prefix('}') {
            return Some((found, rest));
        }
        if let Some(rest) = src.strip_prefix('[') {
            let (key, rest) = quoted(rest)?;
            let (own, rest) = value(rest.strip_prefix("] = ")?)?;
            found.fields.push((key, own));
            src = rest;
        } else {
            let (own, rest) = value(src)?;
            found.list.push(own);
            src = rest;
        }
    }
}

fn level(row: &Table<'_>) -> SkillLevelDef {
    let cost = row.table("cost");
    SkillLevelDef {
        values: row.numbers(),
        stat_interpolation: row.table("statInterpolation").map(Table::numbers).unwrap_or_default().iter().map(|&n| n as u8).collect(),
        level_requirement: row.number("levelRequirement").unwrap_or(0.0).max(0.0) as u32,
        crit_chance: row.number("critChance"),
        damage_effectiveness: row.number("damageEffectiveness"),
        base_multiplier: row.number("baseMultiplier"),
        attack_speed_multiplier: row.number("attackSpeedMultiplier"),
        attack_time: row.number("attackTime"),
        cooldown: row.number("cooldown"),
        stored_uses: row.number("storedUses"),
        mana_reservation_percent: row.number("manaReservationPercent"),
        mana_cost: cost.and_then(|cost| cost.number("Mana")),
        life_cost: cost.and_then(|cost| cost.number("Life")),
        mana_cost_per_minute: cost.and_then(|cost| cost.number("ManaPerMinute")),
        costs: crate::skills::COSTS.map(|name| cost.and_then(|cost| cost.number(name)).unwrap_or(0.0)),
        has_cost: cost.is_some(),
        ..Default::default()
    }
}

fn effect(id: &str, skill: &Table<'_>) -> GrantedEffectDef {
    let support = skill.get("support").is_some();
    let skill_types = skill.texts("skillTypes");
    let stats = skill.texts("stats");
    let constants = skill.table("constantStats").map_or(&[][..], |table| &table.list);
    let constant_stats = constants
        .iter()
        .filter_map(|pair| match pair {
            Value::Table(pair) => match pair.list.as_slice() {
                [Value::Text(stat), Value::Number(number)] => Some((stat.to_string(), *number)),
                _ => None,
            },
            _ => None,
        })
        .collect();
    let rows = skill.table("levels").map_or(&[][..], |table| &table.list);
    let levels: FxHashMap<u32, SkillLevelDef> = rows
        .iter()
        .zip(1..)
        .filter_map(|(row, number)| if let Value::Table(row) = row { Some((number, level(row))) } else { None })
        .collect();
    let own_flags: Vec<String> = skill
        .table("baseFlags")
        .map(|flags| flags.fields.iter().map(|(flag, _)| flag.to_string()).collect())
        .unwrap_or_default();
    GrantedEffectDef {
        id: id.to_string(),
        name: skill.text("name"),
        support,
        mercenary: true,
        base_skill: skill.get("baseSkillId").map(|_| skill.text("baseSkillId")),
        mercenary_supports: skill.texts("mercenarySupports"),
        cast_time: skill.number("castTime").unwrap_or(1.0),
        skill_types,
        minion_skill_types: skill.texts("minionSkillTypes"),
        add_skill_types: skill.texts("addSkillTypes"),
        weapon_types: skill.table("weaponTypes").map(|own| own.fields.iter().map(|(ty, _)| ty.to_string()).collect()).unwrap_or_default(),
        color: skill.number("color").unwrap_or(0.0) as u8,
        hidden: true,
        totem_id: skill.number("skillTotemId").unwrap_or(0.0) as u32,
        base_effectiveness: skill.number("baseEffectiveness").unwrap_or(1.0),
        incremental_effectiveness: skill.number("incrementalEffectiveness").unwrap_or(0.0),
        stats,
        constant_stats,
        levels,
        base_flags: own_flags,
        first_part_dps_mult: 1.0,
        ..Default::default()
    }
}

fn take_rules_of(eff: &mut GrantedEffectDef, base: &GrantedEffectDef) {
    if eff.base_flags.is_empty() {
        eff.base_flags.clone_from(&base.base_flags);
    }
    eff.local_stat_map.clone_from(&base.local_stat_map);
    eff.minion_list.clone_from(&base.minion_list);
    eff.first_part_area = base.first_part_area;
    eff.first_part_dps_mult = base.first_part_dps_mult;
    eff.parts_area.clone_from(&base.parts_area);
    eff.parts_melee.clone_from(&base.parts_melee);
    eff.parts_projectile.clone_from(&base.parts_projectile);
    eff.parts_spell.clone_from(&base.parts_spell);
    eff.parts_dps_mult.clone_from(&base.parts_dps_mult);
    eff.base_mod_flags.clone_from(&base.base_mod_flags);
    eff.base_mods.clone_from(&base.base_mods);
}

pub(crate) fn read_mercenary_skills(src: &str) -> Vec<GrantedEffectDef> {
    let Some((root, _)) = src.split_once("return {").and_then(|(_, body)| table(body)) else { return Vec::new() };
    let skills = root.fields.iter();
    skills.filter_map(|(id, skill)| if let Value::Table(skill) = skill { Some(effect(id, skill)) } else { None }).collect()
}

/// Mercenary skills follow the rules of the player skill they are based on.
pub(crate) fn with_player_rules(
    mut skills: Vec<GrantedEffectDef>,
    players: &FxHashMap<String, GrantedEffectDef>,
    shared: &FxHashMap<String, Vec<SkillModMapping>>,
) -> Vec<GrantedEffectDef> {
    let sorted: BTreeMap<&String, &GrantedEffectDef> = players.iter().collect();
    let mut borrowed: FxHashMap<&String, &Vec<SkillModMapping>> = FxHashMap::default();
    for (stat, mods) in sorted.values().flat_map(|eff| &eff.local_stat_map) {
        borrowed.entry(stat).or_insert(mods);
    }
    for eff in &mut skills {
        if let Some(base) = eff.base_skill.as_ref().and_then(|id| players.get(id)) {
            take_rules_of(eff, base);
        }
        for stat in eff.stats.iter().chain(eff.constant_stats.iter().map(|(stat, _)| stat)) {
            if let Some(mods) = borrowed.get(stat).filter(|_| !shared.contains_key(stat)) {
                eff.local_stat_map.entry(stat.clone()).or_insert_with(|| (*mods).clone());
            }
        }
    }
    skills
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mercenary_skill_takes_what_it_lacks_from_the_player_skill() {
        let src = r#"
return {
	["ArcMercenary"] = {
		["baseSkillId"] = "Arc",
		["castTime"] = 0.7,
		["constantStats"] = {
			{
				"skill_effect_duration",
				8000,
			},
		},
		["levels"] = {
			{
				0.5,
				4,
				["cost"] = {
					["Mana"] = 5,
				},
				["levelRequirement"] = 12,
				["statInterpolation"] = {
					3,
					1,
				},
			},
		},
		["mercenarySupports"] = {
			"SupportChainMercenary",
		},
		["name"] = "The \"Arc\"",
		["skillTypes"] = {
			"Spell",
		},
		["stats"] = {
			"spell_damage",
			"chains",
		},
	},
}
"#;
        let base = GrantedEffectDef { id: "Arc".into(), base_flags: vec!["spell".into()], ..Default::default() };
        let players = FxHashMap::from_iter([("Arc".to_string(), base)]);
        let found = with_player_rules(read_mercenary_skills(src), &players, &FxHashMap::default());
        let [arc] = found.as_slice() else { panic!("expected one skill") };
        assert_eq!((arc.name.as_str(), arc.cast_time, arc.mercenary), ("The \"Arc\"", 0.7, true));
        assert_eq!(arc.base_flags, ["spell"]);
        assert_eq!(arc.mercenary_supports, ["SupportChainMercenary"]);
        assert_eq!(arc.constant_stats, [("skill_effect_duration".to_string(), 8000.0)]);
        let row = &arc.levels[&1];
        assert_eq!((row.values.as_slice(), row.mana_cost, row.level_requirement), (&[0.5, 4.0][..], Some(5.0), 12));
    }
}
