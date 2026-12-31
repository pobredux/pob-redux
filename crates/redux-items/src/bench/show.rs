use serde_json::{json, Value};

use super::{as_text, maybe, number, Bench};
use crate::data::ItemData;
use crate::item::{Item, ModLine};

const SHOWN_VARIANTS: usize = 40;

impl Item {
    pub(super) fn active_lines<'a>(&self, poe2: bool, list: &'a [ModLine]) -> Vec<&'a str> {
        list.iter().filter(|l| self.line_active(poe2, l)).map(|l| l.line.as_str()).collect()
    }

    pub(super) fn needs_row(&self) -> Value {
        let needs = &self.requirements;
        json!({ "level": maybe(needs.level), "str": number(needs.str), "dex": number(needs.dex), "int": number(needs.int) })
    }

    pub(super) fn variant_rows(&self, out: &mut Value) {
        out["variants"] = self.choice_count().into();
        out["variantPicks"] = self.pick_count().into();
        out["variantNames"] = self.choice_names(Some(SHOWN_VARIANTS)).into();
        out["selectedVariants"] = self.picked_names().into();
    }
}

pub(super) fn rune_names(item: &Item) -> Vec<&str> {
    (0..item.socket_count).map(|i| item.runes.get(i).map_or("None", String::as_str)).collect()
}

pub(super) fn summary(poe2: bool, item: &Item) -> Value {
    let sockets: Vec<Value> = item.sockets.iter().filter(|_| !poe2).map(|s| json!({ "colour": s.color.to_string(), "group": s.group })).collect();
    let mut out = json!({
        "name": item.name,
        "title": item.title,
        "baseName": item.base_name,
        "sockets": sockets,
        "runes": rune_names(item),
        "type": item.kind,
        "rarity": item.rarity,
        "raw": item.raw,
        "corrupted": item.corrupted,
        "quality": maybe(item.quality),
        "itemLevel": maybe(item.item_level),
        "requirements": item.needs_row(),
    });
    if let Some(id) = item.id {
        out["id"] = id.into();
    }
    item.variant_rows(&mut out);
    out
}

impl Bench {
    /// The slots that the item editor offers for an item.
    pub fn preview_slots(&self, data: &ItemData, item: &Item) -> Value {
        let set = self.facts.used_weapon_set.unwrap_or(self.weapon_set);
        let open = |s: &&super::Slot| !s.inactive && s.weapon_set.map_or(s.shown, |own| own == set);
        let fits = |s: &&super::Slot| super::Fit::item(item).is_some_and(|fit| self.fits(data, fit, &s.name));
        let row = |s: &super::Slot| json!({ "slot": s.name, "label": s.label.as_ref().unwrap_or(&s.name) });
        self.slots.iter().filter(open).filter(fits).map(row).collect()
    }

    pub(super) fn slot_rows(&self) -> Value {
        let row = |slot: &super::Slot| {
            let item = self.items.get(&slot.item);
            json!({
                "slot": slot.name,
                "label": slot.label,
                "itemId": slot.item,
                "itemName": item.map(|i| &i.name),
                "itemRarity": item.map(|i| &i.rarity),
                "nodeId": slot.node_id,
                "weaponSet": slot.weapon_set,
                "group": slot.group,
                "shown": slot.shown,
                "inactive": slot.inactive,
                "active": slot.active,
            })
        };
        json!({
            "slots": self.slots.iter().map(row).collect::<Value>(),
            "activeItemSet": self.item_set,
            "weaponSet": self.weapon_set,
            "weaponSetCount": self.weapon_set_count,
        })
    }

    pub(super) fn item_rows(&self, data: &ItemData) -> Value {
        let poe2 = data.is_poe2();
        let row = |id: &i64| {
            let item = self.items.get(id)?;
            let mut out = summary(poe2, item);
            out["id"] = (*id).into();
            out["primarySlot"] = item.primary_slot(poe2).into();
            out["compatibleSlots"] = self.slots.iter().filter(|s| self.item_fits(data, item, &s.name)).map(|s| s.name.as_str()).collect::<Vec<_>>().into();
            out["equippedSlot"] = self.equipped_slot(*id).map_or(Value::Null, |s| s.name.as_str().into());
            Some(out)
        };
        json!({ "items": self.order.iter().filter_map(row).collect::<Value>() })
    }

    pub(super) fn detail(&self, data: &ItemData, params: &Value) -> Result<Value, String> {
        let wanted = as_text(&params["slot"]);
        let slot = wanted.as_deref().map(|name| self.resolve_slot(name)).transpose()?;
        let Some(item) = slot.as_deref().and_then(|s| self.item_in(s)) else {
            return Err(format!("{} is empty", slot.unwrap_or_else(|| "nil".into())));
        };
        let poe2 = data.is_poe2();
        Ok(json!({
            "slot": slot,
            "name": item.name,
            "baseName": item.base_name,
            "rarity": item.rarity,
            "itemLevel": maybe(item.item_level),
            "corrupted": item.corrupted,
            "enchants": item.active_lines(poe2, &item.enchant_lines),
            "implicits": item.active_lines(poe2, &item.implicit_lines),
            "explicits": item.active_lines(poe2, &item.explicit_lines),
            "runes": item.active_lines(poe2, &item.rune_lines),
            "requirements": item.needs_row(),
            "notCounted": item.lines_not_counted(poe2),
        }))
    }
}

pub(super) fn parsed(poe2: bool, item: &Item) -> Value {
    if item.base.is_none() {
        return json!({ "ok": false, "error": "unrecognised item text" });
    }
    let mut out = summary(poe2, item);
    out["ok"] = true.into();
    out
}

