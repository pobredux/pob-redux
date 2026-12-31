use redux_core::build::CustomModBlock;
use redux_core::{ConfigSet, ConfigValue, Result};
use serde_json::{json, Value};

use super::{failed, place, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("set_config", set_config),
    ("set_enemy", set_enemy),
    ("set_custom_mod_block", |s, p| {
        let index = s.block_place(p)?;
        s.block_edit(|blocks| {
            let block = &mut blocks[index];
            if let Some(title) = p["title"].as_str() {
                block.title = title.into();
            }
            if !p["enabled"].is_null() {
                block.enabled = p["enabled"] != false;
            }
            if let Some(text) = p["text"].as_str() {
                block.text = text.into();
            }
        })
    }),
    ("add_custom_mod_block", |s, p| {
        s.block_edit(|blocks| {
            let title = p["title"].as_str().map_or_else(|| format!("Group {}", blocks.len() + 1), str::to_string);
            blocks.push(CustomModBlock { title, enabled: true, text: String::new() });
        })
    }),
    ("delete_custom_mod_block", |s, p| {
        let index = s.block_place(p)?;
        s.block_edit(|blocks| {
            blocks.remove(index);
        })
    }),
];

const OWN_MODS: &str = "customMods";

pub(super) fn as_json(value: &ConfigValue) -> Value {
    match value {
        ConfigValue::Bool(on) => json!(on),
        ConfigValue::Number(n) if n.fract() == 0.0 && n.abs() < 9e15 => json!(*n as i64),
        ConfigValue::Number(n) => json!(n),
        ConfigValue::String(text) => json!(text),
    }
}

/// The blocks of a set. A set without any keeps its modifiers in one block.
fn blocks_of(set: &ConfigSet) -> Vec<CustomModBlock> {
    if !set.custom_mods.is_empty() {
        return set.custom_mods.clone();
    }
    let text = match set.inputs.get(OWN_MODS) {
        Some(ConfigValue::String(text)) => text.clone(),
        _ => String::new(),
    };
    vec![CustomModBlock { title: "Default".into(), enabled: true, text }]
}

impl Session {
    pub(super) fn config_set(&self) -> Result<&ConfigSet> {
        self.build.active_config_set_ref().ok_or_else(|| failed("this build has no config set"))
    }

    pub(super) fn config_set_mut(&mut self) -> Result<&mut ConfigSet> {
        let own = self.config_set()?.id;
        self.build.config_sets.iter_mut().find(|set| set.id == own).ok_or_else(|| failed("this build has no config set"))
    }

    fn block_place(&self, params: &Value) -> Result<usize> {
        place(&params["index"], blocks_of(self.config_set()?).len()).ok_or_else(|| failed("unknown custom mod block index"))
    }

    fn block_edit(&mut self, change: impl FnOnce(&mut Vec<CustomModBlock>)) -> Result<Value> {
        self.edit(|own| {
            let set = own.config_set_mut()?;
            let mut blocks = blocks_of(set);
            change(&mut blocks);
            set.custom_mods = blocks;
            set.inputs.remove(OWN_MODS);
            Ok(())
        })?;
        self.answer("get_custom_mods")
    }
}

/// The value an option takes for what a caller wrote, or why it takes none.
fn checked_value(options: Option<&Vec<Value>>, var: &str, value: Option<ConfigValue>) -> Result<Option<ConfigValue>> {
    let options = options.ok_or_else(|| failed("the native build cannot check config options yet"))?;
    let text = |value: &Value| value.as_str().map_or_else(|| value.to_string(), str::to_string);
    let Some(option) = options.iter().find(|option| option["var"] == var) else {
        let want = var.to_lowercase();
        let near = options.iter().filter(|option| {
            let own = text(&option["var"]).to_lowercase();
            own.contains(&want) || want.contains(&own) || option["label"].as_str().is_some_and(|label| label.to_lowercase().contains(&want))
        });
        let near: Vec<String> = near.take(6).map(|option| text(&option["var"])).collect();
        let close = if near.is_empty() { String::new() } else { format!(" Close: {}.", near.join(", ")) };
        return Err(failed(format!("No config option {var}.{close} list_config_options gives the vars.")));
    };
    let stored = |value: &Value| match value {
        Value::Bool(on) => Some(ConfigValue::Bool(*on)),
        Value::Number(n) => n.as_f64().map(ConfigValue::Number),
        Value::String(text) => Some(ConfigValue::String(text.clone())),
        _ => None,
    };
    let Some(value) = value else { return Ok(stored(&option["defaultState"])) };
    let given = text(&as_json(&value));
    let refuse = |what: &str| Err(failed(format!("{var} takes {what}, not {given}.")));
    match option["type"].as_str().unwrap_or_default() {
        "check" => match given.to_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(Some(ConfigValue::Bool(true))),
            "false" | "0" | "no" | "off" => Ok(Some(ConfigValue::Bool(false))),
            _ => refuse("true or false"),
        },
        "count" | "countAllowZero" | "integer" | "float" => match given.trim().parse::<f64>() {
            Ok(number) => Ok(Some(ConfigValue::Number(number))),
            Err(_) => refuse("a number"),
        },
        "list" => {
            let choices = option["list"].as_array().map_or(&[][..], Vec::as_slice);
            let named = |choice: &&Value| text(&choice["val"]) == given || matches!(&value, ConfigValue::String(own) if text(&choice["label"]).eq_ignore_ascii_case(own));
            match choices.iter().find(named) {
                Some(choice) => Ok(stored(&choice["val"])),
                None => {
                    let allowed: Vec<String> = choices.iter().map(|choice| format!("{} ({})", text(&choice["val"]), text(&choice["label"]))).collect();
                    refuse(&format!("one of {}", allowed.join("; ")))
                }
            }
        }
        _ => Ok(Some(value)),
    }
}

/// Sets the enemy and the resistance penalty together, so the build calculates once.
fn set_enemy(session: &mut Session, params: &Value) -> Result<Value> {
    let library = redux_data::boss_library::bosses(session.game());
    let (mut tier, mut penalty) = (params["boss"].clone(), params["penalty"].clone());
    let mut stats: Option<Vec<(&str, Option<f64>)>> = (!tier.is_null()).then(|| ENEMY_STATS.iter().map(|(name, _)| (*name, None)).collect());
    if !params["monster"].is_null() {
        let listed = session.answer("list_bosses")?;
        let own = listed["bosses"].as_array().into_iter().flatten().find(|own| own["id"] == params["monster"]);
        let own = own.ok_or_else(|| failed(format!("no boss {}", params["monster"].as_str().unwrap_or_default())))?;
        tier = if own["pinnacle"] == true { "Pinnacle" } else { "Boss" }.into();
        let level = own["level"].as_u64().unwrap_or(1) as u32;
        if penalty.is_null() {
            penalty = library.penalties.iter().rfind(|(from, _)| *from <= level).map_or(Value::Null, |(_, own)| json!(own));
        }
        stats = Some(ENEMY_STATS.iter().map(|(name, field)| (*name, own[*field].as_f64())).collect());
    }
    let options = session.answer("list_config_options")?;
    let choice = |var: &str, wanted: &Value| -> Result<Option<ConfigValue>> {
        let text = |value: &Value| value.as_str().map_or_else(|| value.as_f64().map_or_else(|| value.to_string(), |n| n.to_string()), str::to_string);
        let option = options["options"].as_array().into_iter().flatten().find(|own| own["var"] == var);
        let own = option.and_then(|own| own["list"].as_array()?.iter().find(|own| text(&own["val"]) == text(wanted)));
        let own = own.ok_or_else(|| failed(format!("{var} has no choice {}", text(wanted))))?;
        Ok(match &own["val"] {
            Value::String(text) => Some(ConfigValue::String(text.clone())),
            value => value.as_f64().map(ConfigValue::Number),
        })
    };
    let mut chosen = Vec::new();
    for (var, wanted) in [("enemyIsBoss", tier), ("resistancePenalty", penalty)] {
        if !wanted.is_null() {
            chosen.push((var, choice(var, &wanted)?));
        }
    }
    let stats = stats.into_iter().flatten().map(|(name, value)| (name, value.map(ConfigValue::Number)));
    session.edit(|own| {
        let inputs = &mut own.config_set_mut()?.inputs;
        for (name, value) in stats.chain(chosen) {
            match value {
                Some(value) => inputs.insert(name.into(), value),
                None => inputs.remove(name),
            };
        }
        Ok(())
    })?;
    Ok(session.answer("get_sidebar")?["enemy"].take())
}

/// The options that a boss of the library fills in, and the field of the boss that holds each.
const ENEMY_STATS: [(&str, &str); 7] = [
    ("enemyLevel", "level"),
    ("enemyArmour", "armour"),
    ("enemyEvasion", "evasion"),
    ("enemyFireResist", "fire"),
    ("enemyColdResist", "cold"),
    ("enemyLightningResist", "lightning"),
    ("enemyChaosResist", "chaos"),
];

/// Leaves out the choices that a build has without choosing.
pub(super) fn without_defaults(build: &mut redux_core::Build, words: &redux_data::words::ConfigWords) {
    for set in &mut build.config_sets {
        set.inputs.retain(|name, value| {
            let usual = words.default_of(name).or_else(|| words.first_choice(name));
            usual.is_none_or(|usual| match value {
                ConfigValue::Number(own) => usual.as_f64() != Some(*own),
                _ => *usual != as_json(value),
            })
        });
    }
}

/// A skill of a boss decides the type of the enemy's damage, which goes back to an average without one.
pub(super) fn leave_boss(before: &redux_core::Build, build: &mut redux_core::Build, bases: &redux_data::ItemBaseIndex) {
    let of_boss = |build: &redux_core::Build| {
        let skill = build.active_config_set_ref().and_then(|set| set.inputs.get("presetBossSkills"));
        matches!(skill, Some(ConfigValue::String(skill)) if bases.boss_skills.get(skill).is_some())
    };
    if !of_boss(before) || of_boss(build) {
        return;
    }
    let open = build.active_config_set;
    if let Some(set) = build.config_sets.iter_mut().find(|set| set.id == open) {
        set.inputs.insert("enemyDamageType".into(), ConfigValue::String("Average".into()));
    }
}

/// Gives the open options the numbers of the enemy that they describe.
pub(super) fn follow_enemy(build: &mut redux_core::Build, bases: &redux_data::ItemBaseIndex, words: &redux_data::words::ConfigWords) {
    let shown = redux_calc::enemy_placeholders(build, Some(bases));
    let open = build.active_config_set;
    let Some(set) = build.config_sets.iter_mut().find(|set| set.id == open) else { return };
    if let Some(ConfigValue::String(skill)) = set.inputs.get("presetBossSkills") {
        if let Some(kind) = bases.boss_skills.get(skill).and_then(|own| own.text("DamageType")) {
            set.inputs.insert("enemyDamageType".into(), ConfigValue::String(kind.into()));
        }
    }
    for (name, value) in words.default_placeholders() {
        let Some(value) = value.as_f64().filter(|_| !set.placeholders.contains_key(name)) else { continue };
        set.placeholders.insert(name.into(), ConfigValue::Number(value));
    }
    for (name, value) in shown {
        match value {
            Some(value) => set.placeholders.insert(name.into(), ConfigValue::Number(value)),
            None => set.placeholders.remove(name),
        };
    }
}

fn set_config(session: &mut Session, params: &Value) -> Result<Value> {
    let var = params["var"].as_str().ok_or_else(|| failed("params.var is required"))?;
    let value = match &params["value"] {
        Value::Null => None,
        Value::Bool(on) => Some(ConfigValue::Bool(*on)),
        Value::Number(n) => Some(ConfigValue::Number(n.as_f64().unwrap_or_default())),
        Value::String(text) => Some(ConfigValue::String(text.clone())),
        other => return Err(failed(format!("{var} takes a number, a text or true or false, not {other}"))),
    };
    let strict = params["strict"] == true;
    let value = if strict { checked_value(session.answer("list_config_options")?["options"].as_array(), var, value)? } else { value };
    let previous = session.config_set()?.inputs.get(var).map(as_json);
    let stored = value.as_ref().map(as_json);
    session.edit(|own| {
        let god = match &value {
            Some(ConfigValue::String(name)) => name.clone(),
            _ => "None".into(),
        };
        match var {
            "pantheonMajorGod" => own.build.pantheon_major = Some(god),
            "pantheonMinorGod" => own.build.pantheon_minor = Some(god),
            _ => {}
        }
        let inputs = &mut own.config_set_mut()?.inputs;
        match value {
            Some(value) => inputs.insert(var.into(), value),
            None => inputs.remove(var),
        };
        Ok(())
    })?;
    if strict {
        let shown = session.answer("config_visibility")?["visibility"][var] == true;
        return Ok(json!({ "var": var, "value": stored, "previous": previous, "shown": shown }));
    }
    session.answer("get_config")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_takes_only_its_own_kind_of_value() {
        let options = json!([
            { "var": "usePowerCharges", "label": "Do you use Power Charges?", "type": "check", "defaultState": null },
            { "var": "enemyIsBoss", "label": "Is the enemy a Boss?", "type": "list", "defaultState": "Pinnacle", "list": [{ "val": "None", "label": "No" }, { "val": "Boss", "label": "Standard Boss" }] },
            { "var": "enemyLevel", "label": "Enemy Level", "type": "count", "defaultState": null },
        ]);
        let options = options.as_array();
        let text = |own: &str| Some(ConfigValue::String(own.into()));
        let check = |var: &str, value| checked_value(options, var, value).map(|own| own.as_ref().map(as_json)).map_err(|e| e.to_string());
        assert_eq!(check("usePowerCharges", text("false")), Ok(Some(json!(false))));
        assert_eq!(check("enemyIsBoss", text("standard boss")), Ok(Some(json!("Boss"))));
        assert_eq!(check("enemyIsBoss", None), Ok(Some(json!("Pinnacle"))));
        assert_eq!(check("enemyLevel", text("70")), Ok(Some(json!(70))));
        assert!(check("enemyLevel", text("high")).is_err_and(|e| e.contains("takes a number, not high")));
        assert!(check("enemyIsBoss", text("Uber")).is_err_and(|e| e.contains("one of None (No); Boss (Standard Boss)")));
        assert!(check("PowerCharges", text("1")).is_err_and(|e| e.contains("Close: usePowerCharges.")));
    }
}
