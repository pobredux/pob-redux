use std::collections::BTreeMap;

use serde_json::{json, Value};

use super::bases::{level_cap, short_by};
use super::{as_number, as_text, maybe, Bench};
use crate::data::ItemData;
use crate::item::Item;

pub(super) fn database<'a>(data: &'a ItemData, name: &Value) -> &'a BTreeMap<String, Item> {
    match name.as_str() {
        Some("rare") => data.rares(),
        Some("viscera") if !data.is_poe2() => data.viscera(),
        _ => data.uniques(),
    }
}

pub(super) fn named<'a>(data: &'a ItemData, params: &Value) -> Result<&'a Item, String> {
    let name = as_text(&params["name"]).ok_or("params.db and params.name are required")?;
    database(data, &params["db"]).get(&name).ok_or_else(|| format!("unknown database item {name}"))
}

impl Bench {
    pub(super) fn database_rows(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let poe2 = data.is_poe2();
        let query = as_text(&params["query"]).unwrap_or_default().to_ascii_lowercase();
        let (kind, slot) = (as_text(&params["type"]), as_text(&params["slot"]));
        if let Some(slot) = slot.as_deref().filter(|s| self.slot(s).is_none()) {
            return Err(format!("unknown slot {slot}"));
        }
        let cap = level_cap(params);
        let (mut types, mut matched, mut hidden) = (BTreeMap::<&str, usize>::new(), Vec::new(), 0);
        for (name, item) in database(data, &params["db"]) {
            if slot.as_deref().is_some_and(|s| !self.item_fits(data, item, s)) {
                continue;
            }
            if cap.is_some_and(|cap| item.requirements.level.unwrap_or(0.0) > cap) {
                hidden += 1;
                continue;
            }
            let own = item.kind.as_deref().unwrap_or("?");
            *types.entry(own).or_default() += 1;
            let found = |text: &str| text.to_ascii_lowercase().contains(&query);
            if (found(name) || found(item.base_name.as_deref().unwrap_or(""))) && kind.as_deref().is_none_or(|k| k == own) {
                matched.push((name, item, own));
            }
        }
        let offset = as_number(&params["offset"]).unwrap_or(0.0) as usize;
        let limit = as_number(&params["limit"]).unwrap_or(100.0) as usize;
        let rows = matched.iter().skip(offset).take(limit).map(|(name, item, kind)| {
            let needs = &item.requirements;
            let mut out = json!({
                "name": name,
                "rarity": item.rarity,
                "type": kind,
                "baseName": item.base_name,
                "slot": item.primary_slot(poe2),
                "league": item.league,
                "req": item.needs_row(),
                "short_by": short_by(self.attributes, Some([needs.str, needs.dex, needs.int])),
                "implicits": item.active_lines(poe2, &item.implicit_lines),
                "mods": item.active_lines(poe2, &item.explicit_lines),
                "notCounted": item.lines_not_counted(poe2),
                "upgrade": !item.upgrade_paths.is_empty(),
            });
            item.variant_rows(&mut out);
            out
        });
        let rows: Vec<Value> = rows.collect();
        let types: Vec<Value> = types.iter().map(|(kind, count)| json!({ "type": kind, "count": count })).collect();
        Ok(json!({ "items": rows, "total": matched.len(), "offset": offset, "types": types, "levelCap": maybe(cap), "hiddenByLevel": hidden }))
    }
}
