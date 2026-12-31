use redux_calc::Refit;
use redux_core::Result;
use redux_items::bench::{answer, Change};
use redux_items::data::ItemData;
use redux_items::item::Item;
use serde_json::{json, Value};

use super::{failed, Method, Session};
use crate::reads::ItemState;

pub(super) const METHODS: &[(&str, Method)] = &[("set_body_rune", set_body_rune), ("stat_differences", stat_differences)];

pub(super) const COMMANDS: [&str; 34] = [
    "item_customize", "set_item_rune", "set_item_props", "set_item_base_choice", "sanctify_item", "set_item_variant", "set_item_shape", "set_item_enchant",
    "set_item_crucible", "set_item_anoint", "corrupt_item", "item_edit", "equip_item_raw", "item_db_equip", "craft_item", "craft_rare", "parse_item",
    "item_db_list", "item_db_raw", "item_raw", "item_prepare_preview", "list_bases", "item_regex_pool", "item_affixes", "item_affix_rolls", "item_runes",
    "item_variants", "item_shape", "item_enchants", "item_crucible", "catalyst_info", "item_modifier_options", "item_anoints", "item_corruptions",
];

const FITS_EVERY_GROUP: [&str; 5] = ["item_edit", "equip_item_raw", "item_db_equip", "craft_item", "craft_rare"];

const DIFFERENCES: &str = "showStatDifferences";

/// The item as a build file holds it.
pub(super) fn saved(item: &Item, data: &ItemData) -> Result<redux_core::Item> {
    let id = item.id.and_then(|id| u32::try_from(id).ok()).ok_or_else(|| failed("the item has no id"))?;
    let own = if data.is_poe2() { &item.rune_lines } else { &item.scourge_lines };
    let crucible = if data.is_poe2() { &[][..] } else { &item.crucible_lines[..] };
    let lines = [&item.enchant_lines[..], own, &item.implicit_lines, &item.explicit_lines, crucible].into_iter().flatten();
    let first = item.buff_lines.len() as u32 + 1;
    let ranges = lines.zip(first..).filter_map(|(line, place)| Some((place, line.range?))).collect();
    let mut out = redux_core::parse_item_text(id, &item.text(data), ranges);
    let choices = std::iter::once(item.variant).chain(item.alt);
    let names = ["variant", "variantAlt", "variantAlt2", "variantAlt3", "variantAlt4", "variantAlt5"];
    out.unread.attrs = names.into_iter().zip(choices).filter_map(|(name, choice)| Some((name.to_string(), choice?.to_string()))).collect();
    Ok(out)
}

impl Session {
    /// Answers an item command, and stores the item it made.
    pub(super) fn item_command(&mut self, method: &str, params: &Value) -> Result<Value> {
        let state = ItemState::of(&self.engine, &self.known())?;
        let data = self.engine.words().items(self.game())?;
        let own = answer(data, &state.bench, method, params).ok_or_else(|| failed(format!("no item command is called {method}")))?.map_err(failed)?;
        let (item, slot) = match own.change {
            Change::None => return Ok(own.value),
            Change::Item(item) => (item, None),
            Change::Equip { item, slot } => (item, Some(slot)),
        };
        let refit = if FITS_EVERY_GROUP.contains(&method) { Refit::Every } else { Refit::InUse };
        self.keep_item(saved(&item, data)?, slot, refit)?;
        let mut value = own.value;
        let warned = match method {
            "equip_item_raw" | "item_db_equip" => Some(true),
            "craft_rare" => Some(false),
            _ => None,
        };
        if let Some(with_level) = warned {
            let after = ItemState::of(&self.engine, &self.known())?.bench.requirement_warnings(&item, with_level);
            if !after.is_empty() {
                value["requirementWarnings"] = after.into();
            }
        }
        Ok(value)
    }

    pub(super) fn keep_item(&mut self, item: redux_core::Item, slot: Option<String>, refit: Refit) -> Result<()> {
        self.edit(|own| {
            let id = item.id;
            if own.build.items.insert(id, item).is_none() {
                own.build.item_order.push(id);
            }
            if let Some(slot) = slot {
                own.put(&slot, id);
            }
            own.drop_misfits();
            own.refit = refit;
            Ok(())
        })
    }
}

fn set_body_rune(session: &mut Session, params: &Value) -> Result<Value> {
    let slot = params["slot"].as_str().unwrap_or_default();
    let rune = params["name"].as_str().unwrap_or("None");
    let shown = session.answer("body_runes")?;
    let own = shown["slots"].as_array().into_iter().flatten().find(|own| own["slot"] == slot);
    let own = own.ok_or_else(|| failed(format!("no body rune socket called {slot}; the sockets need Runic Meridians allocated")))?;
    if !own["options"].as_array().into_iter().flatten().any(|option| option["name"] == rune) {
        return Err(failed("rune does not fit this socket"));
    }
    session.edit(|own| {
        let open = own.build.active_item_set;
        for set in own.build.item_sets.iter_mut().filter(|set| set.id == open) {
            match set.body_runes.iter_mut().find(|(own, _)| own == slot) {
                Some((_, own)) => *own = rune.into(),
                None => set.body_runes.push((slot.into(), rune.into())),
            }
        }
        Ok(())
    })?;
    session.answer("body_runes")
}

fn stat_differences(session: &mut Session, params: &Value) -> Result<Value> {
    let attrs = &mut session.build.unread.entry("Items".into()).or_default().attrs;
    if let Some(show) = params["show"].as_bool() {
        attrs.retain(|(name, _)| name != DIFFERENCES);
        attrs.push((DIFFERENCES.into(), show.to_string()));
    }
    let show = attrs.iter().any(|(name, value)| name == DIFFERENCES && value == "true");
    session.hand_over()?;
    Ok(json!({ "show": show }))
}
