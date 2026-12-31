use redux_core::{ConfigValue, Result};
use serde_json::{json, Map, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] =
    &[("list_item_sets", list_item_sets), ("list_skill_sets", list_skill_sets), ("get_config", get_config), ("get_custom_mods", get_custom_mods)];

fn list_item_sets(read: &Read) -> Result<Value> {
    let active = read.build.active_item_set;
    let title = |title: &str| if title.is_empty() { "Default".to_string() } else { title.to_string() };
    let sets: Vec<Value> = read.build.item_sets.iter().map(|set| json!({ "id": set.id, "title": title(&set.title), "active": set.id == active })).collect();
    Ok(json!({ "itemSets": sets, "activeItemSet": active }))
}

pub(super) fn list_skill_sets(read: &Read) -> Result<Value> {
    let active = read.build.active_skill_set;
    let sets: Vec<Value> =
        read.build.skill_sets.iter().map(|set| json!({ "id": set.id, "title": set.title.as_deref().unwrap_or("Default"), "active": set.id == active })).collect();
    Ok(json!({ "skillSets": sets, "activeSkillSet": active }))
}

pub(super) fn json_of(value: &ConfigValue) -> Value {
    match value {
        ConfigValue::Bool(own) => json!(own),
        ConfigValue::Number(own) => json!(own),
        ConfigValue::String(own) => json!(own),
    }
}

fn get_config(read: &Read) -> Result<Value> {
    let build = read.build;
    let (mut config, mut placeholder) = (Map::new(), Map::new());
    if let Some(set) = build.active_config_set_ref() {
        config.extend(set.inputs.iter().map(|(name, value)| (name.clone(), json_of(value))));
        for (name, value) in read.engine.words().config()?.defaults() {
            config.entry(name).or_insert_with(|| value.clone());
        }
        placeholder.extend(set.placeholders.iter().map(|(name, value)| (name.clone(), json_of(value))));
    }
    if !placeholder.contains_key("multiplierDarkness") {
        if let Some(darkness) = read.engine.outputs()?.player.get("MaximumDarkness") {
            placeholder.insert("multiplierDarkness".into(), json!(darkness));
        }
    }
    let sets: Vec<Value> = build
        .config_sets
        .iter()
        .map(|set| json!({ "id": set.id, "title": (!set.title.is_empty()).then_some(&set.title), "active": set.id == build.active_config_set }))
        .collect();
    Ok(json!({ "config": config, "placeholder": placeholder, "activeConfigSet": build.active_config_set, "sets": sets }))
}

/// The text of an XML element without the space around it.
pub(super) fn shown_text(text: &str) -> &str {
    text.trim()
}

fn get_custom_mods(read: &Read) -> Result<Value> {
    let set = read.build.active_config_set_ref();
    let own = set.map(|set| set.custom_mods.as_slice()).unwrap_or_default();
    let only = redux_core::CustomModBlock {
        title: "Default".into(),
        enabled: true,
        text: match set.and_then(|set| set.inputs.get("customMods")) {
            Some(ConfigValue::String(text)) => text.clone(),
            _ => String::new(),
        },
    };
    let blocks = if own.is_empty() { std::slice::from_ref(&only) } else { own };
    let rows = blocks.iter().zip(1..).map(|(block, index)| {
        let text = shown_text(&block.text);
        let mut lines: Vec<&str> = text.split('\n').collect();
        lines.pop_if(|last| last.is_empty());
        let lines = lines.into_iter().map(|line| Ok(json!({ "text": line, "status": read.line_status(line)?.name() }))).collect::<Result<Vec<_>>>()?;
        Ok(json!({ "index": index, "title": block.title, "enabled": block.enabled, "text": text, "lines": lines }))
    });
    Ok(json!({ "blocks": rows.collect::<Result<Vec<_>>>()? }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LineStatus {
    Empty,
    Read,
    Partly,
    Unread,
}

impl LineStatus {
    fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Read => "ok",
            Self::Partly => "partial",
            Self::Unread => "none",
        }
    }
}

impl Read<'_> {
    pub(super) fn is_unread(&self, line: &str) -> bool {
        !matches!(self.line_status(line), Ok(LineStatus::Read | LineStatus::Empty))
    }

    /// How much of a modifier line has a meaning for the calculations.
    pub(super) fn line_status(&self, line: &str) -> Result<LineStatus> {
        let line = line.trim();
        let known = self.engine.words().unread_lines()?;
        Ok(if line.is_empty() {
            LineStatus::Empty
        } else if known.partly.contains(line) {
            LineStatus::Partly
        } else if known.unread.contains(line) {
            LineStatus::Unread
        } else if self.engine.words().passive_mods()?.0.contains_key(line) {
            LineStatus::Read
        } else if self.engine.parser().parse_line(line, 0).recognized {
            LineStatus::Read
        } else {
            LineStatus::Unread
        })
    }
}
