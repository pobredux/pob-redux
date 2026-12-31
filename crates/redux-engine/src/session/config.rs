use redux_core::build::CustomModBlock;
use redux_core::{ConfigSet, ConfigValue, Result};
use serde_json::{json, Map, Value};

use super::sets::listed;
use super::{failed, place, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("get_config", |s, _| Ok(s.config())),
    ("set_config", set_config),
    ("get_custom_mods", |s, _| Ok(s.custom_mods())),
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

fn as_json(value: &ConfigValue) -> Value {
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
    fn config_set(&self) -> Result<&ConfigSet> {
        self.build.active_config_set_ref().ok_or_else(|| failed("this build has no config set"))
    }

    fn config_set_mut(&mut self) -> Result<&mut ConfigSet> {
        let own = self.config_set()?.id;
        self.build.config_sets.iter_mut().find(|set| set.id == own).ok_or_else(|| failed("this build has no config set"))
    }

    fn config(&self) -> Value {
        let values = |values: &rustc_hash::FxHashMap<String, ConfigValue>| values.iter().map(|(name, value)| (name.clone(), as_json(value))).collect::<Map<_, _>>();
        let set = self.build.active_config_set_ref();
        let parser = self.engine.parser();
        let mut config: Map<String, Value> = parser.config_default_on.iter().map(|name| (name.clone(), json!(true))).collect();
        config.extend(set.map(|set| values(&set.inputs)).unwrap_or_default());
        let mut placeholder: Map<String, Value> = parser.config_default_values.iter().map(|(name, value)| (name.clone(), json!(value))).collect();
        placeholder.extend(set.map(|set| values(&set.placeholders)).unwrap_or_default());
        if !placeholder.contains_key("multiplierDarkness") {
            let player = self.engine.numbers().map(|numbers| numbers.player).unwrap_or_default();
            if let Some((_, most)) = player.iter().find(|(name, _)| *name == "MaximumDarkness") {
                placeholder.insert("multiplierDarkness".into(), json!(most));
            }
        }
        let title = |set: &ConfigSet| Some(set.title.clone()).filter(|title| !title.is_empty());
        let (mut sets, active) = listed(self.build.config_sets.iter().map(|set| (set.id, Some(set.title.as_str()))), self.build.active_config_set);
        for (view, set) in sets.as_array_mut().into_iter().flatten().zip(&self.build.config_sets) {
            view["title"] = json!(title(set));
        }
        json!({ "config": config, "placeholder": placeholder, "activeConfigSet": active, "sets": sets })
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
        Ok(self.custom_mods())
    }

    fn custom_mods(&self) -> Value {
        let status = |line: &str| match line.trim() {
            "" => "empty",
            text if self.engine.parser().parse_line(text, 0).recognized => "ok",
            _ => "none",
        };
        let blocks = self.config_set().map(blocks_of).unwrap_or_default();
        let view = |(index, block): (usize, &CustomModBlock)| {
            let mut lines: Vec<Value> = block.text.split('\n').map(|line| json!({ "text": line, "status": status(line) })).collect();
            if block.text.is_empty() || block.text.ends_with('\n') {
                lines.pop();
            }
            json!({ "index": index + 1, "title": block.title, "enabled": block.enabled, "text": block.text, "lines": lines })
        };
        json!({ "blocks": blocks.iter().enumerate().map(view).collect::<Vec<_>>() })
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
    let value = if strict { checked_value(session.answer("list_config_options")["options"].as_array(), var, value)? } else { value };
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
        let shown = session.answer("config_visibility")["visibility"][var] == true;
        return Ok(json!({ "var": var, "value": stored, "previous": previous, "shown": shown }));
    }
    Ok(session.config())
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
