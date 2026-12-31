use redux_core::Result;
use serde_json::{json, Map, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("list_config_options", list_config_options)];

/// Options whose tooltip PoB works out from the build when it draws it.
const COMPUTED_TOOLTIPS: [&str; 3] = ["conditionFullLife", "conditionLowLife", "impaleExtractionCount"];

const CONDITIONS: [&str; 4] = ["ifSkill", "ifFlag", "ifCond", "ifMod"];

fn shown_list(row: &Map<String, Value>) -> Option<Vec<Value>> {
    let list = row.get("list")?.as_array()?;
    let shown = |entry: &Value| {
        let value = match &entry["val"] {
            Value::Object(_) | Value::Array(_) => json!("table"),
            value => value.clone(),
        };
        json!({ "val": value, "label": entry["label"] })
    };
    Some(list.iter().map(shown).collect())
}

pub(super) fn list_config_options(read: &Read) -> Result<Value> {
    let (mut options, mut section, mut group, mut group_is_skill) = (Vec::new(), Value::Null, Value::Null, false);
    for row in &read.engine.words().config()?.0 {
        let own = |name: &str| row.get(name).cloned().unwrap_or_default();
        if row.contains_key("section") {
            (section, group, group_is_skill) = (own("section"), Value::Null, false);
        } else if row.contains_key("var") {
            // General options follow a skill's own with no heading between them.
            if group_is_skill && !row.contains_key("ifSkill") && ["ifFlag", "ifCond", "ifMult", "ifMod"].iter().any(|name| row.contains_key(*name)) {
                (group, group_is_skill) = (Value::Null, false);
            }
            let default = redux_data::words::default_in(row).filter(|value| !value.is_object() && !value.is_array());
            let mut option = json!({
                "var": own("var"), "label": own("label"), "type": own("type"), "section": section, "group": group,
                "defaultState": default,
            });
            if !own("var").as_str().is_some_and(|var| COMPUTED_TOOLTIPS.contains(&var)) {
                option["tooltip"] = own("tooltip");
            }
            for name in CONDITIONS {
                option[name] = own(name);
            }
            if let Some(list) = shown_list(row) {
                option["list"] = list.into();
            }
            options.push(option);
        } else if row.contains_key("label") {
            (group, group_is_skill) = (own("label"), row.contains_key("ifSkill"));
        }
    }
    Ok(json!({ "options": options }))
}
